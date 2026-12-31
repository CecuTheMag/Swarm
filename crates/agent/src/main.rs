//! `swarm-agent`: Swarm's native agent (spec 0022).

use agent::{
    Agent, Identity, PUBLIC_URL,
    activity::Activity,
    check_url,
    gpu::Gpu,
    heal, machine_state_dir, probe,
    rules::{self, Readings, Rules, When},
    service,
    sessions::{NOBODY, Sessions, Use},
    state_dir,
    status::{self, Setup, Status},
    telemetry::{CpuMeter, Minute, Telemetry},
    update,
};
use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;
use worker_core::Progress;

#[derive(Parser)]
#[command(
    name = "swarm-agent",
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
    /// Run as a service of this user that starts with the computer (systemd, launchd or
    /// Task Scheduler), with these options; a second install replaces the first.
    Install(RunArgs),
    /// Stop and remove the service, and everything the agent keeps on this computer.
    Uninstall {
        /// What `install --machine` installed; needs an administrator.
        #[arg(long)]
        machine: bool,
        /// Keep the device's key and settings: a newer version comes next.
        #[arg(long, requires = "machine", hide = true)]
        keep_state: bool,
    },
    /// Try the connection to the network, and say what stands in the way (spec 0051).
    Check {
        /// The agent that `install --machine` installed; needs an administrator.
        #[arg(long)]
        machine: bool,
        #[arg(long, conflicts_with = "machine", default_value = PUBLIC_URL)]
        url: String,
        #[arg(long, conflicts_with = "machine")]
        join: Option<String>,
    },
    /// What the whole-computer Windows installer runs (spec 0051): `install --machine` with
    /// the code it was given or the one in its file's name.
    #[command(hide = true)]
    FromInstaller {
        #[arg(long)]
        database: String,
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        join: String,
        /// More options of `install`, separated by spaces.
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        options: String,
    },
    /// Show what this machine would compute with: cores, GPU, idle time, battery.
    Info,
    /// Ask the coordinator whether a newer signed version is out (spec 0022). An
    /// installed agent takes it by itself; this only says what there is.
    Update {
        /// The coordinator's worker endpoint.
        #[arg(long, default_value = PUBLIC_URL)]
        url: String,
        /// Trust only the CA certificates in this PEM file.
        #[arg(long)]
        ca: Option<PathBuf>,
    },
}

#[derive(clap::Args)]
struct RunArgs {
    /// The coordinator's worker endpoint; wss:// only, except to this machine.
    #[arg(long, default_value = PUBLIC_URL)]
    url: String,
    /// Join this network (the code from its join link) instead of the public one.
    #[arg(long)]
    join: Option<String>,
    /// Windows, as an administrator: install for the whole computer, whoever uses it and
    /// when nobody has signed in, under the account Local Service (spec 0051).
    #[arg(long)]
    machine: bool,
    /// Share of the time to compute, in percent. The network's own cap lowers it.
    #[arg(long, default_value_t = 75, value_parser = clap::value_parser!(u32).range(1..=100))]
    power: u32,
    /// Units computed at once; one per core by default.
    #[arg(long)]
    threads: Option<u32>,
    /// `idle`: compute only when nobody has used the keyboard or mouse for
    /// --idle-minutes; `always`: whenever the computer is on.
    #[arg(long, default_value = "idle", value_parser = ["idle", "always"])]
    when: String,
    #[arg(long, default_value_t = 5)]
    idle_minutes: u64,
    /// On battery, hold below this charge, in percent.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(0..=100))]
    battery_min: u32,
    /// The status page's port on 127.0.0.1; 0 turns it off.
    #[arg(long, default_value_t = status::DEFAULT_PORT)]
    status_port: u16,
    /// Compute on the CPU only, even if there is a GPU.
    #[arg(long)]
    cpu_only: bool,
    /// Do not run reviewed community programs on the public network.
    #[arg(long)]
    no_community: bool,
    /// Do not check Python code (spec 0025). The agent otherwise fetches CPython for
    /// WebAssembly once and runs others' tests in its sandbox: no files, network or
    /// clock of this computer reach the code.
    #[arg(long)]
    no_python: bool,
    /// Write code with this language model (spec 0025): the first GGUF file of a model
    /// in the catalog, checked against its hashes once. Needs llama-server.
    #[arg(long, conflicts_with = "no_python")]
    model: Option<PathBuf>,
    /// Draw pictures (spec 0028) with the image model of templates/img/catalog.json whose
    /// files are in this folder; they are checked by hash once, and the pinned
    /// stable-diffusion.cpp server is fetched for this computer.
    #[arg(long)]
    image_model: Option<PathBuf>,
    /// llama-server to run the model with (default: the llama.cpp build pinned for this
    /// computer, fetched once; where there is none, the one beside this program, else the
    /// one on the PATH).
    #[arg(long, requires = "model")]
    llama_server: Option<PathBuf>,
    /// One more argument for llama-server, e.g. `--llama-arg=--n-cpu-moe --llama-arg=30`
    /// for a graphics card with little memory. Repeatable.
    #[arg(long, requires = "model", allow_hyphen_values = true)]
    llama_arg: Vec<String>,
    /// Tokens of context in each of llama-server's two slots. Agent harnesses that send
    /// their chats through Рояк want more: Hermes Agent at least 65536 (spec 0027).
    #[arg(long, requires = "model", default_value_t = agent::writer::CONTEXT_PER_SLOT, value_parser = clap::value_parser!(i64).range(2048..=262144))]
    context: i64,
    /// Trust only the CA certificates in this PEM file (a private network's coordinator,
    /// spec 0023).
    #[arg(long)]
    ca: Option<PathBuf>,
    /// Send the network hourly counts of how much this computer was free (spec 0022):
    /// minutes on, idle, in use, computing, on battery. Only with --join; off by
    /// default, for the network's administrator to turn on.
    #[arg(long, requires = "join")]
    telemetry: bool,
    /// With install: no tray icon (it starts at log-in otherwise, when `swarm-tray` sits
    /// next to this program and the status page is on).
    #[arg(long)]
    no_tray: bool,
    /// Compute on a metered connection too (a phone's hotspot, mobile data), for a
    /// network the system flags as metered by mistake.
    #[arg(long)]
    ignore_metered: bool,
    /// Compute while a program keeps the screen on, too: for a computer whose screen is
    /// kept awake on purpose all the time (GNOME's Caffeine, macOS's Amphetamine).
    #[arg(long)]
    ignore_screen: bool,
    /// Do not update this agent (it takes signed updates from the coordinator otherwise,
    /// when it runs as the installed copy).
    #[arg(long)]
    no_updates: bool,
    /// Do not heal this agent by itself (spec 0034): no checks, no actions, no reports.
    #[arg(long)]
    no_heal: bool,
    /// Seconds between self-healing's checks (tests only).
    #[arg(long, default_value_t = 60, hide = true)]
    heal_every: u64,
    /// Free space, in MiB, below which the disk counts as a fault (tests only).
    #[arg(long, hide = true)]
    heal_min_free_mib: Option<u64>,
    /// Seconds between update checks (tests only).
    #[arg(long, default_value_t = update::EVERY.as_secs(), hide = true)]
    update_every: u64,
    /// Seconds between telemetry samples (tests only).
    #[arg(long, default_value_t = 60, hide = true)]
    telemetry_every: u64,
}

impl RunArgs {
    /// These options as `run` takes them, for the service's command line. The CA file
    /// is given by its absolute path, as the service does not start where install ran.
    fn argv(&self) -> anyhow::Result<Vec<String>> {
        let mut a = vec!["--url".into(), self.url.clone()];
        if let Some(join) = &self.join {
            a.extend(["--join".into(), join.clone()]);
        }
        a.extend(["--power".into(), self.power.to_string()]);
        if let Some(t) = self.threads {
            a.extend(["--threads".into(), t.to_string()]);
        }
        a.extend([
            "--when".into(),
            self.when.clone(),
            "--idle-minutes".into(),
            self.idle_minutes.to_string(),
            "--battery-min".into(),
            self.battery_min.to_string(),
            "--status-port".into(),
            self.status_port.to_string(),
        ]);
        if self.machine {
            a.push("--machine".into());
        }
        if self.cpu_only {
            a.push("--cpu-only".into());
        }
        if self.no_community {
            a.push("--no-community".into());
        }
        if self.no_python {
            a.push("--no-python".into());
        }
        let absolute = |p: &PathBuf| -> anyhow::Result<String> {
            Ok(p.canonicalize()
                .with_context(|| format!("finding {}", p.display()))?
                .display()
                .to_string())
        };
        if let Some(model) = &self.model {
            a.extend(["--model".into(), absolute(model)?]);
        }
        if let Some(server) = &self.llama_server {
            a.extend(["--llama-server".into(), absolute(server)?]);
        }
        for arg in &self.llama_arg {
            a.push(format!("--llama-arg={arg}"));
        }
        if self.model.is_some() && self.context != agent::writer::CONTEXT_PER_SLOT {
            a.extend(["--context".into(), self.context.to_string()]);
        }
        if self.telemetry {
            a.push("--telemetry".into());
        }
        if self.no_updates {
            a.push("--no-updates".into());
        }
        if self.no_heal {
            a.push("--no-heal".into());
        }
        if self.ignore_metered {
            a.push("--ignore-metered".into());
        }
        if self.ignore_screen {
            a.push("--ignore-screen".into());
        }
        if self.update_every != update::EVERY.as_secs() {
            a.extend(["--update-every".into(), self.update_every.to_string()]);
        }
        if let Some(ca) = &self.ca {
            let ca = ca
                .canonicalize()
                .with_context(|| format!("finding {}", ca.display()))?;
            a.extend(["--ca".into(), ca.display().to_string()]);
        }
        Ok(a)
    }

    /// Where an agent with these options keeps its state.
    fn state(&self) -> anyhow::Result<PathBuf> {
        if self.machine {
            machine_state_dir()
        } else {
            state_dir()
        }
    }

    fn rules(&self) -> Rules {
        Rules {
            when: match self.when.as_str() {
                "always" => When::Always,
                _ => When::Idle(Duration::from_secs(self.idle_minutes * 60)),
            },
            battery_min: self.battery_min as f32 / 100.0,
            ignore_metered: self.ignore_metered,
            ignore_screen: self.ignore_screen,
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match Cli::parse().command {
        Command::Info => info(),
        Command::Run(args) => run(args).await,
        Command::Install(args) => install(args),
        Command::Check { machine, url, join } => check_connection(machine, url, join).await,
        Command::FromInstaller {
            database,
            join,
            options,
        } => install(from_installer(&database, &join, &options)?),
        Command::Update { url, ca } => {
            check_url(&url)?;
            let Some(key) = update::key() else {
                println!("This build has no update key: it does not update itself.");
                return Ok(());
            };
            let ca = ca.map(std::fs::read).transpose()?;
            let current = env!("CARGO_PKG_VERSION");
            match update::Updater::new(&url, ca.as_deref(), key)?
                .check(current)
                .await?
            {
                update::Found::UpToDate { latest } => {
                    println!("Up to date: {current} (the newest signed is {latest}).")
                }
                update::Found::NotHere { latest } => {
                    println!("{latest} is out, but not for {}.", update::PLATFORM)
                }
                update::Found::Available { version, .. } => println!(
                    "{version} is out (this is {current}); an installed agent takes it by itself, \
                     a package's from its package manager."
                ),
            }
            Ok(())
        }
        Command::Uninstall {
            machine: true,
            keep_state: true,
        } => service::stop_machine(),
        Command::Uninstall { machine, .. } => {
            let state = if machine {
                machine_state_dir()?
            } else {
                state_dir()?
            };
            service::uninstall(&state)?;
            println!("Removed the service and {}.", state.display());
            Ok(())
        }
    }
}

/// `install`, for this user or the whole computer.
fn install(args: RunArgs) -> anyhow::Result<()> {
    check_url(&args.url)?;
    let state = args.state()?;
    if args.machine {
        // Without the tray nobody says that the computer is in use.
        if args.status_port == 0 || args.no_tray {
            bail!("--machine needs the status page and the tray icon");
        }
        service::install_machine(&state, &args.argv()?, args.status_port)?;
    } else {
        let tray = (args.status_port != 0 && !args.no_tray).then_some(args.status_port);
        service::install(&state, &args.argv()?, tray)?;
    }
    // Installing again with --power changes it (docs/agent.md); stopped by
    // install, the service has not read the old value yet.
    match std::fs::remove_file(status::power_file(&state)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e)?,
        _ => {}
    }
    if args.status_port != 0 {
        println!("Status: http://127.0.0.1:{}/", args.status_port);
    }
    Ok(())
}

/// `check`: says that this computer is there, as the agent itself would, or why it cannot.
async fn check_connection(
    machine: bool,
    mut url: String,
    mut join: Option<String>,
) -> anyhow::Result<()> {
    let mut ca = None;
    let state = if machine {
        let state = machine_state_dir()?;
        let options = std::fs::read(state.join(service::OPTIONS_FILE)).with_context(|| {
            format!(
                "not installed for the whole computer, or not opened as an administrator ({})",
                state.display()
            )
        })?;
        let options: Vec<String> = serde_json::from_slice(&options)?;
        let run = ["swarm-agent", "run"].into_iter().map(String::from);
        if let Command::Run(args) = Cli::try_parse_from(run.chain(options))?.command {
            (url, join, ca) = (args.url, args.join, args.ca);
        }
        state
    } else {
        state_dir()?
    };
    check_url(&url)?;
    let identity = Identity::load_or_create(&state)?;
    let device = protocol::DeviceInfo {
        backend: protocol::Backend::Native,
        vendor: "cpu".into(),
        architecture: std::env::consts::ARCH.into(),
        max_buffer_size: None,
        capabilities: vec![protocol::templates::tt::SHIFTS.to_owned()],
    };
    let version = concat!("swarm-agent-", env!("CARGO_PKG_VERSION"));
    let mut opts = worker_core::Options::new(url.clone(), version, device);
    opts.client_id = identity.earlier_id;
    opts.device_key = Some(identity.key.clone());
    opts.join_code = join;
    opts.resting = true;
    opts.ca_pem = ca.map(std::fs::read).transpose()?;
    let engine = Arc::new(worker_core::Reference::default());
    let host = url.split('/').nth(2).unwrap_or(&url).to_owned();
    match worker_core::run(opts, engine).await {
        Ok(_) => {
            println!("Връзката с {host} работи и мрежата приема този компютър.");
            println!("The connection to {host} works and the network accepts this computer.");
            Ok(())
        }
        Err(e) => {
            let error = format!("{e:#}");
            for line in agent::check::advice(agent::check::trouble(&error), &host) {
                println!("{line}");
            }
            println!("({error})");
            std::process::exit(1);
        }
    }
}

/// Says every few minutes that this computer is there while somebody uses it (spec 0051),
/// so that its network's page does not take it for a broken one. Ends never.
async fn say_present(mut opts: worker_core::Options, engine: Arc<Agent>) {
    opts.resting = true;
    loop {
        let wait = match worker_core::run(opts.clone(), engine.clone()).await {
            Ok(_) => u64::from(protocol::CHECK_IN_EVERY_S),
            Err(e) => {
                tracing::warn!("could not say that this computer is here: {e:#}");
                LONGEST_WAIT.as_secs()
            }
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

/// The options `install --machine` takes from the Windows installer.
fn from_installer(database: &str, join: &str, options: &str) -> anyhow::Result<RunArgs> {
    let code = protocol::installer_code(database, join)
        .context("no network code: neither given (JOIN=…) nor in the installer's name")?;
    let args = ["swarm-agent", "install", "--machine", "--join", code]
        .into_iter()
        .chain(options.split_whitespace());
    match Cli::try_parse_from(args)?.command {
        Command::Install(args) => Ok(args),
        _ => bail!("not options of install: {options}"),
    }
}

/// The vector instructions llama.cpp's CPU kernels use, where the processor has them.
fn cpu_features() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        let has = [
            ("avx", std::is_x86_feature_detected!("avx")),
            ("avx2", std::is_x86_feature_detected!("avx2")),
            ("fma", std::is_x86_feature_detected!("fma")),
            ("avx512f", std::is_x86_feature_detected!("avx512f")),
        ];
        let on: Vec<&str> = has.iter().filter(|(_, on)| *on).map(|(n, _)| *n).collect();
        if on.is_empty() {
            "none of avx, avx2, fma".into()
        } else {
            on.join(" ")
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        "neon".into()
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        "unknown".into()
    }
}

fn cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

/// A GPU the agent may use: not a renderer in software, which would only take CPU time
/// from the CPU kernels (Windows offers its Basic Render Driver when the graphics card's
/// driver is missing or the session has no display). `SWARM_SOFTWARE_GPU=1` allows one,
/// for tests on machines without a graphics card.
fn usable(gpu: anyhow::Result<Gpu>) -> anyhow::Result<Gpu> {
    let gpu = gpu?;
    if !gpu_allowed(
        gpu.info.software,
        std::env::var("SWARM_SOFTWARE_GPU").ok().as_deref(),
    ) {
        anyhow::bail!("only a renderer in software, {}", gpu.info.name);
    }
    Ok(gpu)
}

/// A graphics card always; a renderer in software only with `SWARM_SOFTWARE_GPU=1`.
fn gpu_allowed(software: bool, software_gpu: Option<&str>) -> bool {
    !software || software_gpu == Some("1")
}

fn open_gpu() -> Option<Gpu> {
    match usable(Gpu::new()) {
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
    // What a split model (spec 0017, stage 2) may count on: scripts/split-spike/plan.py
    // reads these lines.
    if let Ok(mut system) = sysinfo::System::new() {
        system.refresh_memory();
        let gib = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
        println!(
            "memory: {:.1} GiB total, {:.1} GiB available",
            gib(system.total_memory()),
            gib(system.available_memory())
        );
    }
    println!("cpu features: {}", cpu_features());
    match usable(Gpu::new()) {
        Ok(gpu) => println!(
            "GPU: {} ({}, {}), computes {}",
            gpu.info.name,
            gpu.info.vendor,
            gpu.info.backend,
            gpu.templates().join(", ")
        ),
        Err(e) => println!("GPU: none usable ({e:#}); the CPU computes everything"),
    }
    match probe::idle_time() {
        Some(idle) => println!("idle for: {} s", idle.as_secs()),
        None => println!("idle for: cannot tell on this computer"),
    }
    match probe::power() {
        Some(p) => println!(
            "battery: {:.0} %{}",
            p.charge * 100.0,
            if p.on_battery { ", discharging" } else { "" }
        ),
        None => println!("battery: none"),
    }
    let yes_no = |v: Option<bool>| match v {
        Some(true) => "yes",
        Some(false) => "no",
        None => "cannot tell on this computer",
    };
    println!(
        "screen kept on by a program: {}",
        yes_no(probe::screen_in_use())
    );
    println!("metered connection: {}", yes_no(probe::metered()));
    println!("state: {}", state_dir()?.display());
    Ok(())
}

/// Waits between reconnections: doubles from 1 s up to a minute, and starts over after
/// a connection that lasted a minute.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// How often the rules look at the machine: the agent stops within this (plus the
/// piece of a unit in progress) of the user's first input.
const RULES_EVERY: Duration = Duration::from_secs(2);
/// The battery changes slowly.
const POWER_EVERY: Duration = Duration::from_secs(30);

async fn run(args: RunArgs) -> anyhow::Result<()> {
    check_url(&args.url)?;
    let ca_pem = args
        .ca
        .as_ref()
        .map(|p| std::fs::read(p).with_context(|| format!("reading {}", p.display())))
        .transpose()?;
    let state = args.state()?;
    std::fs::create_dir_all(&state).with_context(|| format!("creating {}", state.display()))?;
    let ledger = Arc::new(heal::Ledger::open(&state));
    start_or_roll_back(&args, &state, &ledger);
    let signals = Arc::new(heal::Signals::default());
    let identity = Identity::load_or_create(&state)
        .with_context(|| format!("keeping state in {}", state.display()))?;
    let id = identity.id();
    let gpu = if args.cpu_only { None } else { open_gpu() };
    let (gpu_name, gpu_templates) = gpu.as_ref().map_or((None, vec![]), |g| {
        (Some(g.info.name.clone()), g.templates())
    });
    let engine = Arc::new(Agent::new(gpu));
    let abilities = Abilities {
        state: state.clone(),
        url: args.url.clone(),
        ca_pem: ca_pem.clone(),
        engine: engine.clone(),
        ready: Arc::new(tokio::sync::Notify::new()),
    };
    abilities.prepare(&args, &signals);
    let _stop_model = StopModel(engine.clone());

    // One slot per core. The coordinator lets a connection hold half as many units
    // again (protocol::lease_limit), fetched ahead so no slot idles for a round trip;
    // an older coordinator allows MAX_LEASES_PER_WORKER, and slots beyond them wait.
    let parallel = args
        .threads
        .unwrap_or_else(cores)
        .clamp(1, protocol::MAX_LEASES_CEILING);
    let progress = Arc::new(Progress::default());
    let sessions = args.machine.then(|| Arc::new(Sessions::default()));
    let page = setup(&args, parallel, gpu_name.clone(), gpu_templates);
    let status = show_status(&args, &state, page, &progress, &ledger, sessions.clone());

    let mut opts = connection(&args, &identity, &engine, parallel);
    opts.power = Some(status.power.clone());
    opts.progress = Some(progress.clone());
    opts.ca_pem = ca_pem;
    if args.telemetry {
        measure_idleness(&args, &state, &mut opts, &progress, sessions);
    }
    let updated = Arc::new(tokio::sync::Notify::new());
    match update::key() {
        _ if args.no_updates => tracing::info!("updates off (--no-updates)"),
        None => tracing::debug!("this build has no update key: no updates"),
        Some(key) => {
            let updater = update::Updater::new(&args.url, opts.ca_pem.as_deref(), key)?;
            let every = Duration::from_secs(args.update_every.max(1));
            tokio::spawn(keep_updated(
                updater,
                state.clone(),
                status.clone(),
                every,
                updated.clone(),
            ));
        }
    }
    let (hold_tx, held) = watch::channel(true);
    opts.stop = Some(held.clone());
    tokio::spawn(watch_rules(args.rules(), status.clone(), hold_tx));
    if args.no_heal {
        tracing::info!("self-healing off (--no-heal)");
    } else {
        let desk = Arc::new(worker_core::heal::HealDesk::default());
        opts.heal = Some(desk.clone());
        let mut healer = heal::Healer::new(
            engine.clone(),
            state,
            signals.clone(),
            progress,
            Some(desk),
            ledger,
            held.clone(),
            (!args.no_python).then(|| (args.url.clone(), opts.ca_pem.clone())),
            gpu_name,
        );
        if let Some(mib) = args.heal_min_free_mib {
            healer.min_free = mib << 20;
        }
        tokio::spawn(healer.run(Duration::from_secs(args.heal_every.max(1))));
    }
    tracing::info!(url = %args.url, %id, threads = parallel, power = args.power, "starting");
    let link = Link {
        engine,
        held,
        able: abilities.ready,
        updated,
        signals,
        say_present: args.machine,
    };
    link.keep(opts).await
}

/// llama-server stops with the agent.
struct StopModel(Arc<Agent>);

impl Drop for StopModel {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// A new version that keeps failing to start goes back to the one before (spec 0034);
/// one that starts is noted as such after a while.
fn start_or_roll_back(args: &RunArgs, state: &Path, ledger: &heal::Ledger) {
    let version = env!("CARGO_PKG_VERSION");
    let (boots, boot) = heal::boots(state, version);
    let installed = service::installed_binary(state).canonicalize().ok();
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok());
    if !args.no_heal
        && me.is_some()
        && me == installed
        && heal::should_roll_back(&boots, version)
        && let Some(exe) = &me
    {
        match heal::roll_back(state, exe, version) {
            Ok(()) => {
                tracing::warn!(%version, "this version failed to start {} times; back to the previous one", heal::FAILED_STARTS);
                ledger.add(heal::rollback_incident(version));
                std::process::exit(update::EXIT_UPDATED);
            }
            Err(e) => tracing::warn!("cannot roll back: {e}"),
        }
    }
    tokio::spawn(heal::keep_alive_noted(state.to_owned(), boot));
}

/// What this computer learns to do in the background after the agent starts: the
/// connection then starts again (`ready`), to say so in `hello`.
#[derive(Clone)]
struct Abilities {
    state: PathBuf,
    url: String,
    ca_pem: Option<Vec<u8>>,
    engine: Arc<Agent>,
    ready: Arc<tokio::sync::Notify>,
}

impl Abilities {
    fn prepare(&self, args: &RunArgs, signals: &Arc<heal::Signals>) {
        if !args.no_python {
            tokio::spawn(self.clone().python(signals.clone()));
        }
        if let Some(path) = args.model.clone() {
            tokio::spawn(self.clone().code(
                path,
                args.llama_server.clone(),
                args.llama_arg.clone(),
                args.context,
            ));
        }
        if let Some(dir) = args.image_model.clone() {
            tokio::spawn(self.clone().pictures(dir));
        }
    }

    /// The Python sandbox.
    async fn python(self, signals: Arc<heal::Signals>) {
        let python = self.engine.python.clone();
        if let Err(e) =
            agent::python::prepare(self.state, self.url, self.ca_pem, python.clone()).await
        {
            *signals
                .python_error
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(e);
        }
        if python.get().is_some() {
            // Only a running connection restarts; the next one says it anyway.
            self.ready.notify_waiters();
        }
    }

    /// The model's files are checked (a minute or two the first time); with the sandbox
    /// ready, the agent then offers to write code.
    async fn code(self, path: PathBuf, given: Option<PathBuf>, extra: Vec<String>, context: i64) {
        let Self {
            state,
            url,
            ca_pem,
            engine,
            ready,
        } = self;
        // `--llama-server` if given; else the pinned build for this computer, fetched
        // once (spec 0025, phase 5); else one beside the agent or on the PATH.
        let program = match given {
            Some(program) => program,
            None => match agent::llama::prepare(&state, &url, ca_pem.as_deref()).await {
                Ok(Some(program)) => {
                    tracing::info!(program = %program.display(), "the pinned llama-server is ready");
                    program
                }
                Ok(None) => default_llama_server(),
                Err(e) => {
                    tracing::warn!("not writing code: no llama-server: {e:#}");
                    return;
                }
            },
        };
        let log = state.join("llama-server.log");
        let checked = {
            let state = state.clone();
            tokio::task::spawn_blocking(move || agent::model::verify(&state, &path)).await
        };
        match checked {
            Ok(Ok(model)) => {
                tracing::info!(model = %model.model.id, "the model's files check out; it writes code");
                let _ = engine.writer.set(Arc::new(
                    agent::writer::Writer::new(model, program, extra, log).with_context(context),
                ));
                ready.notify_waiters();
            }
            Ok(Err(e)) => tracing::warn!("not writing code: {e:#}"),
            Err(e) => tracing::warn!("not writing code: {e}"),
        }
    }

    /// Pictures (spec 0028): the image model's files checked, sd-server fetched.
    async fn pictures(self, dir: PathBuf) {
        let Self {
            state,
            url,
            ca_pem,
            engine,
            ready,
        } = self;
        let checked = {
            let state = state.clone();
            tokio::task::spawn_blocking(move || agent::painter::verify(&state, &dir)).await
        };
        let (model, files) = match checked {
            Ok(Ok(found)) => found,
            Ok(Err(e)) => return tracing::warn!("not drawing pictures: {e:#}"),
            Err(e) => return tracing::warn!("not drawing pictures: {e}"),
        };
        let program = match agent::painter::prepare_runtime(&state, &url, ca_pem.as_deref()).await {
            Ok(Some(p)) => p,
            Ok(None) => {
                return tracing::warn!(
                    "not drawing pictures: stable-diffusion.cpp has no pinned build for this computer"
                );
            }
            Err(e) => return tracing::warn!("not drawing pictures: no sd-server: {e:#}"),
        };
        match agent::painter::Painter::new(model, program, files, state.join("sd-server.log")) {
            Ok(p) => {
                tracing::info!(model = %model.id, "the image model's files check out; it draws pictures");
                let _ = engine.painter.set(Arc::new(p));
                ready.notify_waiters();
            }
            Err(e) => tracing::warn!("not drawing pictures: {e:#}"),
        }
    }
}

/// What the status page says the agent was started with.
fn setup(
    args: &RunArgs,
    parallel: u32,
    gpu: Option<String>,
    gpu_templates: Vec<&'static str>,
) -> Setup {
    Setup {
        version: env!("CARGO_PKG_VERSION"),
        url: args.url.clone(),
        // People at a shared computer need not know the code that lets one join.
        network: args
            .join
            .clone()
            .map(|code| if args.machine { "···".into() } else { code }),
        power: args.power,
        threads: parallel,
        gpu,
        gpu_templates,
        telemetry: args.telemetry,
        // A model file gone missing must not stop the agent: then the app sees none.
        args: if args.machine {
            Vec::new()
        } else {
            args.argv().unwrap_or_default()
        },
        started_at: unix_now(),
        machine: status::Machine::probe(cores()),
        model: args
            .model
            .as_ref()
            .and_then(|m| m.file_name())
            .map(|n| n.to_string_lossy().into_owned()),
        when: match args.rules().when {
            When::Always => "винаги".into(),
            When::Idle(d) => {
                format!("след {} мин без работа на компютъра", d.as_secs() / 60)
            }
        },
    }
}

/// Starts the status page, and the log of activity that it shows.
fn show_status(
    args: &RunArgs,
    state: &Path,
    setup: Setup,
    progress: &Arc<Progress>,
    ledger: &Arc<heal::Ledger>,
    sessions: Option<Arc<Sessions>>,
) -> Arc<Status> {
    let activity = Arc::new(Activity::open(state));
    let mut page = Status::new(setup, progress.clone(), state)
        .with_activity(activity.clone())
        .with_heal(ledger.clone());
    if let Some(s) = sessions {
        page = page.with_sessions(s);
    }
    let status = Arc::new(page);
    tokio::spawn(keep_activity(activity, progress.clone()));
    if args.status_port != 0 {
        let (status, port) = (status.clone(), args.status_port);
        tokio::spawn(async move {
            if let Err(e) = status::serve(status, port).await {
                tracing::warn!("no status page: {e:#}");
            }
        });
    }
    status
}

/// How this agent connects; what the status page, the rules and self-healing share with
/// the connection comes on top.
fn connection(
    args: &RunArgs,
    identity: &Identity,
    engine: &Agent,
    parallel: u32,
) -> worker_core::Options {
    let mut opts = worker_core::Options::new(
        args.url.clone(),
        concat!("swarm-agent-", env!("CARGO_PKG_VERSION")),
        engine.device_info(),
    );
    opts.client_id = identity.earlier_id;
    opts.device_key = Some(identity.key.clone());
    // Only a school's or team's own network learns the computer's name.
    if args.machine && args.join.is_some() {
        opts.device_name = std::env::var("COMPUTERNAME").ok();
    }
    opts.join_code = args.join.clone();
    opts.parallel = parallel;
    opts.in_flight = (parallel + parallel.div_ceil(2).max(2)).min(protocol::lease_limit(
        protocol::MAX_LEASES_PER_WORKER,
        Some(parallel),
    ));
    opts.community = !args.no_community;
    opts
}

/// Counts the hours this computer stands idle, for the network that asked (`--telemetry`).
fn measure_idleness(
    args: &RunArgs,
    state: &Path,
    opts: &mut worker_core::Options,
    progress: &Arc<Progress>,
    sessions: Option<Arc<Sessions>>,
) {
    let idle_after = args.idle_minutes.min(u64::from(u16::MAX)) as u16;
    let telemetry = Arc::new(Telemetry::open(state, idle_after));
    opts.telemetry = Some(telemetry.clone());
    // Tests that sample every few seconds want to see the hours sooner, too.
    if args.telemetry_every < 60 {
        opts.telemetry_every = Duration::from_secs(args.telemetry_every * 5);
    }
    tokio::spawn(sample(
        telemetry,
        progress.clone(),
        sessions,
        Duration::from_secs(args.idle_minutes * 60),
        Duration::from_secs(args.telemetry_every.max(1)),
    ));
    tracing::info!("idle telemetry on: hourly counts go to the network");
}

/// The connection to the network, kept up for as long as the agent runs.
struct Link {
    engine: Arc<Agent>,
    /// True while the rules hold the agent back.
    held: watch::Receiver<bool>,
    /// The computer can do something new.
    able: Arc<tokio::sync::Notify>,
    /// A new version is installed.
    updated: Arc<tokio::sync::Notify>,
    signals: Arc<heal::Signals>,
    /// Says that the computer is there also while it is held back (spec 0051).
    say_present: bool,
}

impl Link {
    async fn keep(self, mut opts: worker_core::Options) -> anyhow::Result<()> {
        let Self {
            engine,
            held,
            able,
            updated,
            signals,
            say_present: present,
        } = &self;
        let mut wait = FIRST_WAIT;
        loop {
            // Until the rules allow computing.
            let mut allowed = held.clone();
            opts.device = engine.device_info();
            tokio::select! {
                biased;
                r = allowed.wait_for(|held| !*held) => { r?; }
                () = say_present(opts.clone(), engine.clone()), if *present => {}
                () = stop_signal() => return Ok(()),
                () = updated.notified() => restart_updated(engine),
            }
            let started = Instant::now();
            opts.device = engine.device_info();
            let session = worker_core::run(opts.clone(), engine.clone());
            let ended = tokio::select! {
                r = session => r,
                () = async {
                    tokio::select! {
                        () = able.notified() => {}
                        () = signals.able_again.notified() => {}
                    }
                } => {
                    tracing::info!("reconnecting to offer what this computer can now do");
                    wait = FIRST_WAIT;
                    continue;
                }
                () = stop_signal() => {
                    tracing::info!("stopping");
                    return Ok(());
                }
                () = updated.notified() => restart_updated(engine),
            };
            if *held.borrow() {
                // Left because of a rule; it comes back as soon as the rule allows.
                wait = FIRST_WAIT;
                *signals
                    .offline_since
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                continue;
            }
            self.note_lost(started, &ended);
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
                () = signals.reconnect.notified() => {
                    tracing::info!("reconnecting now (self-healing)");
                    wait = FIRST_WAIT;
                    continue;
                }
                () = stop_signal() => return Ok(()),
                () = updated.notified() => restart_updated(engine),
            }
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    /// For self-healing: offline since this connection ended, unless it was already
    /// offline before it (a connection that never came up).
    fn note_lost(&self, started: Instant, ended: &anyhow::Result<worker_core::Stats>) {
        let mut since = self
            .signals
            .offline_since
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if since.is_none() || started.elapsed() >= LONGEST_WAIT {
            *since = Some(Instant::now());
        }
        *self
            .signals
            .connection_error
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = ended.as_ref().err().map(|e| format!("{e:#}"));
    }
}

/// Checks for signed updates now and then (spec 0022, step 7). Run as the installed
/// copy, it installs one and tells the loop to restart; installed by a package, it only
/// shows that one waits, for the package manager.
async fn keep_updated(
    updater: update::Updater,
    state: PathBuf,
    status: Arc<Status>,
    every: Duration,
    updated: Arc<tokio::sync::Notify>,
) {
    let current = env!("CARGO_PKG_VERSION");
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok());
    let installed = service::installed_binary(&state).canonicalize().ok();
    let ours = me.is_some() && me == installed;
    // Not all of a lab at once: a spread of a few minutes after start, shorter in tests.
    let spread = every.min(Duration::from_secs(600)).as_millis() as u64;
    let first = Duration::from_millis(60_000.min(spread / 10) + spread_ms(spread));
    tokio::time::sleep(first).await;
    loop {
        match updater.check(current).await {
            Ok(update::Found::Available { version, .. })
                if heal::skipped_version(&state).as_deref() == Some(version.as_str()) =>
            {
                tracing::debug!(%version, "not taking a version that failed to start here");
            }
            Ok(update::Found::Available { version, files }) if ours => {
                tracing::info!(%version, "a signed update is out; installing it");
                let dir = installed
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| state.join("bin"));
                match updater.stage(&files, &version, &dir).await {
                    Ok(staged) => match update::install(&staged) {
                        Ok(()) => {
                            tracing::info!(%version, "updated; restarting");
                            updated.notify_one();
                            return;
                        }
                        Err(e) => tracing::error!("installing the update failed: {e:#}"),
                    },
                    Err(e) => tracing::warn!("the update was refused: {e:#}"),
                }
            }
            Ok(update::Found::Available { version, .. }) => {
                tracing::info!(%version, "a signed update is out, for the package manager");
                if let Ok(mut u) = status.update.lock() {
                    *u = Some(version);
                }
            }
            Ok(update::Found::UpToDate { .. } | update::Found::NotHere { .. }) => {
                if let Ok(mut u) = status.update.lock() {
                    *u = None;
                }
            }
            Err(e) => tracing::warn!("update check: {e:#}"),
        }
        tokio::time::sleep(every).await;
    }
}

/// Some milliseconds below `below`, different on each computer and start.
fn spread_ms(below: u64) -> u64 {
    let seed = uuid::Uuid::new_v4().as_u128() as u64;
    if below == 0 { 0 } else { seed % below }
}

/// Exits so that the service manager starts the new version.
/// llama-server beside this program, else the one on the PATH: for a computer llama.cpp
/// makes no build for.
fn default_llama_server() -> PathBuf {
    let name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(name)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn restart_updated(engine: &Agent) -> ! {
    engine.shutdown();
    tracing::info!("exiting for the update (code {})", update::EXIT_UPDATED);
    std::process::exit(update::EXIT_UPDATED)
}

/// Since somebody last used this computer, and whether a program keeps the screen on:
/// read in the agent's own session, or as the sessions of a shared computer say.
async fn person(sessions: Option<Arc<Sessions>>) -> (Option<Duration>, Option<bool>) {
    tokio::task::spawn_blocking(move || match sessions {
        None => (probe::idle_time(), probe::screen_in_use()),
        Some(s) => {
            let now = probe::people().map_or(Use::UNKNOWN, |p| s.in_use(&p, Instant::now()));
            (Some(now.idle), Some(now.screen_busy))
        }
    })
    .await
    .unwrap_or((None, None))
}

/// Reads the machine every [`RULES_EVERY`] and tells the loop whether to hold back.
async fn watch_rules(rules: Rules, status: Arc<Status>, hold_tx: watch::Sender<bool>) {
    let mut power = None;
    let mut metered = None;
    let mut power_read: Option<Instant> = None;
    let mut warned = false;
    let mut last = None;
    loop {
        let (idle, screen_in_use) = person(status.sessions.clone()).await;
        // Whoever paused a shared computer has signed out.
        if status.sessions.is_some() && status.paused_here() && idle == Some(NOBODY) {
            let _ = status.set_paused_here(false);
        }
        if power_read.is_none_or(|at| at.elapsed() >= POWER_EVERY) {
            power = tokio::task::spawn_blocking(probe::power)
                .await
                .ok()
                .flatten();
            metered = tokio::task::spawn_blocking(probe::metered)
                .await
                .ok()
                .flatten();
            power_read = Some(Instant::now());
        }
        if idle.is_none() && matches!(rules.when, When::Idle(_)) && !warned {
            tracing::warn!(
                "cannot tell whether someone uses this computer; computing at low priority \
                 regardless (--when always says so on purpose)"
            );
            warned = true;
        }
        let hold = rules::hold(
            &rules,
            &Readings {
                idle,
                power,
                paused_here: status.paused_here(),
                metered,
                screen_in_use,
            },
        );
        if hold != last {
            match hold {
                Some(h) => tracing::info!(?h, "holding back"),
                None => tracing::info!("computing"),
            }
            last = hold;
        }
        if let Ok(mut h) = status.hold.lock() {
            *h = hold;
        }
        hold_tx.send_if_modified(|held| std::mem::replace(held, hold.is_some()) != hold.is_some());
        tokio::time::sleep(RULES_EVERY).await;
    }
}

/// Adds what the worker finished to the activity ledger every few seconds.
async fn keep_activity(activity: Arc<Activity>, progress: Arc<Progress>) {
    let mut every = tokio::time::interval(Duration::from_secs(5));
    loop {
        every.tick().await;
        if let Err(e) = activity.absorb(&progress, unix_now()) {
            tracing::warn!("keeping the activity: {e}");
        }
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Notes the computer's minute every `every` (a minute) for the idle telemetry.
async fn sample(
    telemetry: Arc<Telemetry>,
    progress: Arc<Progress>,
    sessions: Option<Arc<Sessions>>,
    idle_after: Duration,
    every: Duration,
) {
    let mut meter = CpuMeter::new();
    if meter.is_none() {
        tracing::warn!("cannot read the processor's load; no minute will count as idle");
    }
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await;
    loop {
        tick.tick().await;
        let (idle, _) = person(sessions.clone()).await;
        let power = tokio::task::spawn_blocking(probe::power)
            .await
            .ok()
            .flatten();
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        telemetry.record(Minute {
            at,
            in_use: idle.map(|i| i < idle_after),
            others_cpu: meter.as_mut().and_then(CpuMeter::others),
            computing: progress
                .connected
                .load(std::sync::atomic::Ordering::Relaxed)
                && progress
                    .computing
                    .load(std::sync::atomic::Ordering::Relaxed)
                    > 0,
            on_battery: power.is_some_and(|p| p.on_battery),
        });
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_installer_joins_with_the_code_in_its_name() {
        let a = super::from_installer(r"C:\Downloads\Royak-7kq2m9xwpa.msi", "", "").unwrap();
        assert!(a.machine);
        assert_eq!(a.join.as_deref(), Some("7kq2m9xwpa"));
        let a = super::from_installer("setup.msi", "7kq2m9xwpa", "--telemetry --idle-minutes 10")
            .unwrap();
        assert!(a.telemetry);
        assert_eq!(a.idle_minutes, 10);
        assert!(super::from_installer("setup.msi", "", "").is_err());
        assert!(super::from_installer("Royak-7kq2m9xwpa.msi", "", "--nonsense").is_err());
    }

    #[test]
    fn a_software_renderer_is_no_gpu() {
        assert!(super::gpu_allowed(false, None));
        assert!(!super::gpu_allowed(true, None));
        assert!(!super::gpu_allowed(true, Some("0")));
        assert!(super::gpu_allowed(true, Some("1")));
    }
}
