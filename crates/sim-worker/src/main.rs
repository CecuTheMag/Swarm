//! Runs one or more simulated workers against a coordinator.

use anyhow::Context;
use clap::Parser;
use protocol::heal::Check;
use serde_json::json;
use sim_worker::{Cheat, Options, Stats, percentile, run};
use std::{
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(about = "Headless simulated Рояк workers")]
struct Args {
    /// Coordinator worker endpoint (ws:// or wss://).
    #[arg(long, default_value = "ws://localhost:7700/ws/worker")]
    url: String,
    /// Number of concurrent simulated workers.
    #[arg(short, long, default_value_t = 1)]
    workers: u32,
    /// Each worker disconnects after this many units.
    #[arg(long)]
    max_units: Option<u32>,
    /// Exit when the queue is empty instead of polling forever.
    #[arg(long)]
    exit_when_idle: bool,
    /// Fault injection: share of results each worker makes up (0..=1).
    #[arg(long, default_value_t = 0.0)]
    cheat_rate: f64,
    /// Made-up results differ (`random`) or all cheaters return the same (`constant`).
    #[arg(long, default_value = "random")]
    cheat_mode: String,
    /// Units each worker keeps requested at once, as the browser does.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=96))]
    in_flight: u32,
    /// Units each worker computes at once, as a native agent does on several cores; the
    /// coordinator then allows more in flight (up to half as many again).
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=96))]
    parallel: u32,
    /// Each worker proves its identity with a key of its own, as agents and browsers do
    /// (spec 0023, L4).
    #[arg(long)]
    keyed: bool,
    /// Run `pytest` units (spec 0025) with CPython for WASI from this folder
    /// (scripts/fetch-python-wasi.sh).
    #[cfg(feature = "sandbox")]
    #[arg(long)]
    python_wasi: Option<std::path::PathBuf>,
    /// Disconnect every worker after this many seconds.
    #[arg(long)]
    duration: Option<f64>,
    /// Come back when the connection is lost, as browsers and agents do: after 1 s, then up to
    /// 15 s, at random moments so that all do not come at once
    #[arg(long)]
    reconnect: bool,
    /// Spread worker connections evenly over this many seconds.
    #[arg(long, default_value_t = 0.0)]
    ramp: f64,
    /// Connect to this IP instead of resolving the URL's host (TLS still uses the host
    /// name). On a tailnet machine this forces traffic through the public relay.
    #[arg(long)]
    connect_to: Option<IpAddr>,
    /// Extra milliseconds each unit takes, as if on a slower device.
    #[arg(long, default_value_t = 0)]
    delay_ms: u64,
    /// Print a JSON summary when done.
    #[arg(long)]
    report: bool,
    /// Join this network (the code from its join link) instead of the public one.
    #[arg(long)]
    join: Option<String>,
    /// Run only Рояк's templates and the network's own programs, no community programs.
    #[arg(long)]
    no_community: bool,
    /// Work budget of one program unit, roughly in instructions.
    #[arg(long, default_value_t = sim_worker::DEFAULT_FUEL)]
    fuel: u64,
    /// Report a GPU whose largest buffer has this many bytes, so language-model units
    /// come to these workers (spec 0017); they answer with a stand-in, not a model.
    #[arg(long)]
    gpu_buffer: Option<u64>,
    /// Refuse language-model units, as a device whose answer to the model's known question
    /// was wrong.
    #[arg(long)]
    ai_unfit: bool,
    /// Hold this catalog model (spec 0025, 0027): write units get an empty solution and
    /// chat requests an echo, a stand-in for the model, to try harnesses without a GPU.
    #[arg(long)]
    model: Option<String>,
    /// Hold this image model of templates/img/catalog.json (spec 0028): pictures are
    /// sketches drawn from each prompt and seed, a stand-in for the model.
    #[arg(long)]
    image_model: Option<String>,
    /// Trust only the CA certificates in this PEM file, for a coordinator with a
    /// certificate from `coordinator tls-init` (spec 0023).
    #[arg(long)]
    ca: Option<std::path::PathBuf>,
    /// Self-healing (spec 0034), for demonstrations and tests: once connected, each worker
    /// reports a fault of this check (gpu, model, python, disk, connection) healed by the
    /// agent's fixed rule.
    #[arg(long, value_parser = ["gpu", "model", "python", "disk", "connection"])]
    fault: Option<String>,
    /// With --fault: first ask the network's models about it, as an agent does when no
    /// rule recognises a fault, and report their advice.
    #[arg(long, requires = "fault")]
    fault_ask: bool,
}

/// One simulated fault: reported once the coordinator takes self-healing's messages.
async fn simulate_fault(
    desk: std::sync::Arc<worker_core::heal::HealDesk>,
    check: Check,
    ask: bool,
) {
    use protocol::heal::{Action, By, Incident, Report};
    for _ in 0..600 {
        if desk.is_open() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let symptom = match check {
        Check::Gpu => "3 GPU failures in 10 minutes: wgpu: Device lost".to_owned(),
        Check::Model => "llama-server ended (exit status: 1) while loading the model".into(),
        Check::Python => "SHA-256 of the runtime is not the pinned one".into(),
        Check::Disk => "640 MiB free where the agent keeps its state".into(),
        _ => "no connection for 3 minutes: connection refused".into(),
    };
    let started = Instant::now();
    let mut incident = Incident {
        id: uuid::Uuid::new_v4(),
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
        check,
        symptom: symptom.clone(),
        actions: vec![check.allowed()[0]],
        by: By::Rule,
        cause: None,
        explanation: None,
        healed: true,
        seconds: 0,
    };
    if ask {
        let report = Report {
            check,
            symptom,
            tried: vec![],
            log: String::new(),
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            version: env!("CARGO_PKG_VERSION").into(),
            gpu: None,
        };
        match desk.diagnose(report, Duration::from_secs(150)).await {
            Ok(a) => {
                incident.by = By::Peer;
                incident.actions = vec![a.action];
                incident.cause = Some(a.cause);
                incident.explanation = Some(a.explanation);
                incident.healed = a.action != Action::None;
            }
            Err(e) => {
                tracing::warn!("no advice: {e}");
                incident.healed = false;
            }
        }
    }
    incident.seconds = started.elapsed().as_secs() as u32 + 2;
    tracing::info!(check = check.as_str(), by = ?incident.by, "simulated fault reported");
    desk.record(incident);
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let args = Args::parse();

    let cheat = match (args.cheat_rate, args.cheat_mode.as_str()) {
        (rate, _) if rate <= 0.0 => Cheat::Honest,
        (rate, "random") => Cheat::Random { rate },
        (rate, "constant") => Cheat::Constant { rate },
        (_, other) => anyhow::bail!("unknown cheat mode {other:?}"),
    };
    let connect_to = args.connect_to.map(|ip| address(&args.url, ip));
    let started = Instant::now();
    let opts = Options {
        url: args.url,
        max_units: args.max_units,
        exit_when_idle: args.exit_when_idle,
        client_id: None,
        join_code: args.join,
        cheat,
        in_flight: args.in_flight,
        parallel: args.parallel,
        device_key: None,
        connect_to,
        deadline: args.duration.map(|s| started + Duration::from_secs_f64(s)),
        delay: Duration::from_millis(args.delay_ms),
        community: !args.no_community,
        fuel: args.fuel,
        gpu_buffer: args.gpu_buffer,
        ai_unfit: args.ai_unfit,
        writer: args.model.map(|id| (id, writes_nothing())),
        ca_pem: args
            .ca
            .map(|path| std::fs::read(&path).with_context(|| format!("reading {}", path.display())))
            .transpose()?,
        #[cfg(feature = "sandbox")]
        python: args
            .python_wasi
            .as_deref()
            .map(|dir| sim_worker::load_python(dir).map(std::sync::Arc::new))
            .transpose()?,
        chat: None,
        image_model: args.image_model,
        heal: None,
    };
    let fault = args
        .fault
        .as_deref()
        .and_then(|f| Check::ALL.into_iter().find(|c| c.as_str() == f));
    let fault_ask = args.fault_ask;
    let handles: Vec<_> = (0..args.workers)
        .map(|i| {
            let mut opts = opts.clone();
            let keyed = args.keyed;
            let reconnect = args.reconnect;
            let delay = Duration::from_secs_f64(args.ramp * f64::from(i) / f64::from(args.workers));
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                if keyed {
                    opts.device_key =
                        Some(std::sync::Arc::new(worker_core::DeviceKey::generate()?.0));
                }
                if let Some(check) = fault {
                    let desk = std::sync::Arc::new(worker_core::heal::HealDesk::default());
                    opts.heal = Some(desk.clone());
                    tokio::spawn(simulate_fault(desk, check, fault_ask));
                }
                keep_running(opts, reconnect).await
            })
        })
        .collect();

    let mut total = Stats::default();
    let mut failed = 0u32;
    for h in handles {
        match h.await? {
            Ok(s) => total.merge(s),
            Err(e) => {
                failed += 1;
                tracing::error!("worker failed: {e:#}");
            }
        }
    }
    let wall = started.elapsed().as_secs_f64();
    tracing::info!(
        completed = total.completed,
        accepted = total.accepted,
        "done"
    );

    if args.report {
        let summary = summary(args.workers, args.in_flight, failed, wall, total);
        println!("{summary}");
    }
    Ok(())
}

/// Stands in for a model: gives an empty solution to every task.
fn writes_nothing() -> sim_worker::Writer {
    sim_worker::Writer(std::sync::Arc::new(|_| {
        protocol::templates::code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        }
    }))
}

/// The coordinator's port at `ip`: the URL's own, or its scheme's.
fn address(url: &str, ip: std::net::IpAddr) -> SocketAddr {
    let default = if url.starts_with("wss://") { 443 } else { 80 };
    let port = url
        .split('/')
        .nth(2)
        .and_then(|authority| authority.rsplit_once(':'))
        .and_then(|(_, p)| p.parse().ok())
        .unwrap_or(default);
    SocketAddr::new(ip, port)
}

/// One worker until it is done; with `reconnect`, a lost connection is made again.
async fn keep_running(opts: Options, reconnect: bool) -> anyhow::Result<Stats> {
    let mut wait = 1.0;
    loop {
        let since = Instant::now();
        let error = match run(opts.clone()).await {
            Err(e) if reconnect => e,
            ended => return ended,
        };
        if since.elapsed() > Duration::from_secs(60) {
            wait = 1.0;
        }
        tracing::debug!("connection lost, coming back: {error:#}");
        tokio::time::sleep(Duration::from_secs_f64(wait * (0.5 + fastrand::f64()))).await;
        wait = f64::min(wait * 2.0, 15.0);
    }
}

fn summary(
    workers: u32,
    in_flight: u32,
    failed: u32,
    wall: f64,
    total: Stats,
) -> serde_json::Value {
    let mut rtt = total.round_trips_ms;
    rtt.sort_unstable();
    json!({
        "workers": workers,
        "failed": failed,
        "in_flight": in_flight,
        "completed": total.completed,
        "accepted": total.accepted,
        "wall_s": round(wall, 1),
        "accepted_per_s": round(f64::from(total.accepted) / wall, 2),
        "mb_sent": round(total.bytes_sent as f64 / 1e6, 2),
        "mb_received": round(total.bytes_received as f64 / 1e6, 2),
        "mb_sent_per_s": round(total.bytes_sent as f64 / 1e6 / wall, 3),
        "round_trip_ms": {
            "p50": percentile(&rtt, 0.5),
            "p95": percentile(&rtt, 0.95),
            "p99": percentile(&rtt, 0.99),
            "max": rtt.last().copied().unwrap_or(0),
        },
    })
}

fn round(x: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (x * f).round() / f
}
