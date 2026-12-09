//! `swarm-agent`: Swarm's native agent (spec 0022).

use agent::{Agent, PUBLIC_URL, check_url, client_id, gpu::Gpu, state_dir};
use anyhow::Context;
use clap::{Parser, Subcommand};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    about = "Swarm's native agent: lends this computer to a Swarm network",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Join a network and compute until stopped (Ctrl-C or SIGTERM), reconnecting after
    /// a lost connection.
    Run(RunArgs),
    /// Show what this machine would compute with: cores, GPU, and whether the GPU
    /// passed its check.
    Info,
}

#[derive(clap::Args)]
struct RunArgs {
    /// The coordinator's worker endpoint; wss:// only, except to this machine.
    #[arg(long, default_value = PUBLIC_URL)]
    url: String,
    /// Join this network (the code from its join link) instead of the public one.
    #[arg(long)]
    join: Option<String>,
    /// Share of the time to compute, in percent (25, 50, 75 or 100 as on the worker
    /// page; any value 1–100). The network's own cap lowers it further.
    #[arg(long, default_value_t = 75, value_parser = clap::value_parser!(u32).range(1..=100))]
    power: u32,
    /// Units computed at once; one per core by default.
    #[arg(long)]
    threads: Option<u32>,
    /// Compute on the CPU only, even if there is a GPU.
    #[arg(long)]
    cpu_only: bool,
    /// Do not run reviewed community programs on the public network.
    #[arg(long)]
    no_community: bool,
    /// Trust only the CA certificates in this PEM file (a private network's coordinator,
    /// spec 0023).
    #[arg(long)]
    ca: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match Cli::parse().command {
        Command::Info => info(),
        Command::Run(args) => run(args).await,
    }
}

fn cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

fn open_gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(gpu) => {
            tracing::info!(
                gpu = %gpu.info.name,
                vendor = %gpu.info.vendor,
                backend = %gpu.info.backend,
                templates = ?gpu.templates(),
                "GPU passed its checks; these templates run there"
            );
            Some(gpu)
        }
        Err(e) => {
            tracing::info!("computing on the CPU only: {e:#}");
            None
        }
    }
}

fn info() -> anyhow::Result<()> {
    println!("swarm-agent {}", env!("CARGO_PKG_VERSION"));
    println!("cores: {}", cores());
    match Gpu::new() {
        Ok(gpu) => println!(
            "GPU: {} ({}, {}), computes {}",
            gpu.info.name,
            gpu.info.vendor,
            gpu.info.backend,
            gpu.templates().join(", ")
        ),
        Err(e) => println!("GPU: none usable ({e:#}); the CPU computes everything"),
    }
    println!("state: {}", state_dir()?.display());
    Ok(())
}

/// Waits between reconnections: doubles from 1 s up to a minute, and starts over after
/// a connection that lasted a minute.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

async fn run(args: RunArgs) -> anyhow::Result<()> {
    check_url(&args.url)?;
    let ca_pem = args
        .ca
        .as_ref()
        .map(|p| std::fs::read(p).with_context(|| format!("reading {}", p.display())))
        .transpose()?;
    let state = state_dir()?;
    let id = client_id(&state).with_context(|| format!("keeping state in {}", state.display()))?;
    let gpu = if args.cpu_only { None } else { open_gpu() };
    let engine = Arc::new(Agent::new(gpu));

    let mut opts = worker_core::Options::new(
        args.url.clone(),
        concat!("swarm-agent-", env!("CARGO_PKG_VERSION")),
        engine.device_info(),
    );
    // A connection holds at most MAX_LEASES_PER_WORKER units, so that many slots at
    // most, with the rest of the allowance fetched ahead so no slot idles for a round
    // trip.
    let limit = protocol::MAX_LEASES_PER_WORKER;
    let parallel = args.threads.unwrap_or_else(cores).clamp(1, limit);
    opts.client_id = Some(id);
    opts.join_code = args.join;
    opts.parallel = parallel;
    opts.in_flight = (parallel + 2).min(limit);
    opts.power = Some(args.power);
    opts.community = !args.no_community;
    opts.ca_pem = ca_pem;
    tracing::info!(url = %args.url, %id, threads = parallel, power = args.power, "starting");

    let mut wait = FIRST_WAIT;
    loop {
        let started = Instant::now();
        let session = worker_core::run(opts.clone(), engine.clone());
        let ended = tokio::select! {
            r = session => r,
            () = stop_signal() => {
                tracing::info!("stopping");
                return Ok(());
            }
        };
        match ended {
            Ok(stats) => tracing::info!(
                completed = stats.completed,
                accepted = stats.accepted,
                "connection ended"
            ),
            Err(e) => tracing::warn!("connection lost: {e:#}"),
        }
        if started.elapsed() >= LONGEST_WAIT {
            wait = FIRST_WAIT;
        }
        tracing::info!("reconnecting in {} s", wait.as_secs());
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = stop_signal() => return Ok(()),
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// Ctrl-C, or SIGTERM from a service manager (systemd, launchd).
async fn stop_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
