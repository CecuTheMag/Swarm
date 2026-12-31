//! The worker side of Swarm's protocol (spec 0022): the connection to a coordinator, the
//! loop that requests, computes and returns units, the files units refer to, and the
//! reference kernels. `sim-worker` puts fault injection on top for tests and load; the
//! native agent puts real devices on top (several cores, the GPU, a service).
//!
//! What computes a unit is an [`Engine`]: the loop hands it each unit with its inputs and
//! sends back whatever it answers.

pub mod heal;
pub mod network;

use anyhow::{Context, bail};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    CoordinatorMessage, DeviceControl, DeviceInfo, HourTelemetry, MAX_LEASES_PER_WORKER,
    MAX_TELEMETRY_HOURS, PROTOCOL_VERSION, TemplateRef, WorkerMessage,
    templates::{nn, pi, program, pt, sw, tt},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    future::pending,
    net::SocketAddr,
    ops::ControlFlow,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, task::JoinSet, time::sleep_until};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    connect_async_tls_with_config, tungstenite::Message,
};
use uuid::Uuid;

/// One unit as the loop hands it to an [`Engine`].
#[derive(Debug, Clone)]
pub struct Unit {
    pub template: TemplateRef,
    pub params: Value,
    /// What the unit needs besides its params, already checked against its hash: a
    /// program's module or a school (see [`needs_input`]). None for the rest.
    pub input: Option<Arc<Vec<u8>>>,
    /// Set once the session ends (stopped, disconnected): nobody wants the answer any
    /// more, so an engine that can stop part-way should.
    pub stopped: Arc<AtomicBool>,
    /// Where an engine sends pieces of its answer while it writes them (spec 0033); None
    /// when the coordinator does not take them.
    pub partials: Option<Partials>,
}

/// Pieces of one unit's answer, on their way to the coordinator (spec 0033).
#[derive(Debug, Clone)]
pub struct Partials {
    lease_id: Uuid,
    tx: tokio::sync::mpsc::UnboundedSender<(Uuid, Value)>,
}

impl Partials {
    /// Sends an OpenAI `delta` (`{"content": "…"}`); a session that ended drops it.
    pub fn send(&self, delta: Value) {
        let _ = self.tx.send((self.lease_id, delta));
    }
}

impl Unit {
    pub fn new(template: TemplateRef, params: Value, input: Option<Arc<Vec<u8>>>) -> Self {
        Self {
            template,
            params,
            input,
            stopped: Arc::default(),
            partials: None,
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

/// Where a worker's idle telemetry comes from (spec 0022): the native agent's sampler.
pub trait TelemetrySource: std::fmt::Debug + Send + Sync + 'static {
    /// The hours the coordinator has not stored yet, the one in progress included.
    fn pending(&self) -> Vec<HourTelemetry>;
    /// The coordinator stored the hours up to the one starting at `through`.
    fn stored(&self, through: i64);
}

/// How often pending telemetry goes to the coordinator by default, besides right after
/// connecting.
pub const TELEMETRY_EVERY: Duration = Duration::from_secs(10 * 60);

/// What a worker is doing, for a status page to show while [`run`] works.
#[derive(Debug, Default)]
pub struct Progress {
    /// Connected to the coordinator and greeted.
    pub connected: AtomicBool,
    /// What the network calls this computer: its number there (spec 0071), and the name
    /// somebody gave it.
    pub called: Mutex<(Option<u32>, Option<String>)>,
    /// Units assigned and not yet answered.
    pub computing: AtomicU32,
    /// Results the coordinator acknowledged, and of those it accepted, since the
    /// process started.
    pub completed: AtomicU64,
    pub accepted: AtomicU64,
    /// The network's power cap, in percent.
    pub network_power: AtomicU32,
    /// What the network's owner decided about this device (spec 0010).
    pub control: Mutex<Option<DeviceControl>>,
    /// Milliseconds spent computing units the coordinator acknowledged, since the
    /// process started: with `completed`, what an activity ledger adds up.
    pub compute_ms: AtomicU64,
    /// The last [`RECENT_UNITS`] acknowledged units, oldest first.
    pub recent: Mutex<VecDeque<Finished>>,
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// How many acknowledged units [`Progress::recent`] keeps.
pub const RECENT_UNITS: usize = 50;

/// A unit the coordinator acknowledged, for a status page.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finished {
    /// The template's id (`pi`, `code`, …).
    pub template: String,
    /// When the coordinator acknowledged it, Unix milliseconds.
    pub at_ms: i64,
    /// How long it computed here.
    pub compute_ms: u64,
    pub accepted: bool,
}

impl Progress {
    /// Counts an acknowledged unit and keeps it among the recent ones.
    pub fn finished(&self, unit: Finished) {
        self.completed.fetch_add(1, Ordering::Relaxed);
        self.accepted
            .fetch_add(u64::from(unit.accepted), Ordering::Relaxed);
        self.compute_ms
            .fetch_add(unit.compute_ms, Ordering::Relaxed);
        if let Ok(mut recent) = self.recent.lock() {
            if recent.len() == RECENT_UNITS {
                recent.pop_front();
            }
            recent.push_back(unit);
        }
    }
}

/// What an [`Engine`] answers for a unit.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done(Value),
    /// `unfit`: this device cannot compute units like this one at all (spec 0017), so
    /// the coordinator stops sending them.
    Failed {
        reason: String,
        unfit: bool,
    },
}

impl Outcome {
    pub fn failed(reason: impl std::fmt::Display) -> Self {
        Self::Failed {
            reason: reason.to_string(),
            unfit: false,
        }
    }
}

impl From<anyhow::Result<Value>> for Outcome {
    fn from(r: anyhow::Result<Value>) -> Self {
        match r {
            Ok(v) => Self::Done(v),
            Err(e) => Self::failed(format!("{e:#}")),
        }
    }
}

/// Computes units. Called on a blocking thread, one call per unit; up to
/// [`Options::parallel`] calls run at once.
pub trait Engine: Send + Sync + 'static {
    fn compute(&self, unit: Unit) -> Outcome;
}

/// The reference kernels on the CPU, as `sim-worker` has always computed units.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reference {
    /// Work budget of one program unit (see [`DEFAULT_FUEL`]).
    pub fuel: u64,
}

impl Engine for Reference {
    fn compute(&self, unit: Unit) -> Outcome {
        compute_unit(&unit, self.fuel).into()
    }
}

/// The reference computation of `unit`: programs and timetables with their input, the
/// rest from their params. Language models are not among them (spec 0017).
pub fn compute_unit(unit: &Unit, fuel: u64) -> anyhow::Result<Value> {
    match (unit.template.id.as_str(), &unit.input) {
        (tt::ID, Some(school)) => compute_timetable(school, &unit.params),
        (sw::ID, Some(database)) => compute_alignment(database, &unit.params),
        (program::ID, Some(module)) => compute_program(module, &unit.params, fuel),
        (tt::ID | sw::ID | program::ID, None) => {
            bail!("{} unit without its input", unit.template.id)
        }
        (id, _) => compute(id, unit.template.version, &unit.params),
    }
}

/// About two minutes of work for the interpreter.
pub const DEFAULT_FUEL: u64 = 20_000_000_000;

#[derive(Debug, Clone)]
pub struct Options {
    /// Coordinator worker endpoint, e.g. `wss://swarm.example/ws/worker`.
    pub url: String,
    /// Reported in `Hello`, e.g. `swarm-agent-0.1.0`.
    pub client_version: String,
    pub device: DeviceInfo,
    /// Disconnect after this many completed units.
    pub max_units: Option<u32>,
    /// Disconnect once the queue is empty instead of polling.
    pub exit_when_idle: bool,
    /// The client id to report; `None` makes a new one per run.
    pub client_id: Option<Uuid>,
    /// Join this network (its join code) instead of the public one (spec 0010).
    pub join_code: Option<String>,
    /// This computer's name, told to the network joined (spec 0051).
    pub device_name: Option<String>,
    /// Only say that this computer is there, and leave (spec 0051).
    pub resting: bool,
    /// Units kept requested at once; the browser keeps 2–8 in flight.
    pub in_flight: u32,
    /// Units computed at once (one per core for the agent). 1 computes them one after
    /// the other, as one simulated device.
    pub parallel: u32,
    /// The share of time to compute, in percent (spec 0007): after a unit that took `t`,
    /// its slot rests `t × (100 − p) / p`. The network's `max_power` lowers it further.
    /// None computes without rest and ignores the network's cap (simulated devices).
    /// Shared so the owner can change it while the worker runs (the agent's tray).
    pub power: Option<Arc<AtomicU32>>,
    /// Open the TCP connection here instead of resolving the URL's host. TLS still
    /// uses the host name.
    pub connect_to: Option<SocketAddr>,
    /// Disconnect at this instant.
    pub deadline: Option<Instant>,
    /// Extra time each unit takes, as if on a slower device. Load tests use it to act as
    /// many devices without needing their processors.
    pub delay: Duration,
    /// Whether to run reviewed community programs on the public network (spec 0012).
    pub community: bool,
    /// PEM certificates of a private CA to trust instead of the public roots, for a
    /// coordinator whose certificate `coordinator tls-init` issued (spec 0023).
    pub ca_pem: Option<Vec<u8>>,
    /// Leave as soon as this turns true (the device's owner paused it, the user came
    /// back): the coordinator gives the units held to other devices.
    pub stop: Option<tokio::sync::watch::Receiver<bool>>,
    /// Updated as the worker goes, for a status page.
    pub progress: Option<Arc<Progress>>,
    /// Hourly idle telemetry to send, when the network's administrator turned it on.
    pub telemetry: Option<Arc<dyn TelemetrySource>>,
    /// How often to send it ([`TELEMETRY_EVERY`]).
    pub telemetry_every: Duration,
    /// Prove this device's identity with this key (spec 0023, L4).
    pub device_key: Option<Arc<DeviceKey>>,
    /// Self-healing's messages to send and answers to deliver (spec 0034).
    pub heal: Option<Arc<heal::HealDesk>>,
}

impl Options {
    /// Defaults for a worker of `url` that reports itself as `device`.
    pub fn new(
        url: impl Into<String>,
        client_version: impl Into<String>,
        device: DeviceInfo,
    ) -> Self {
        Self {
            url: url.into(),
            client_version: client_version.into(),
            device,
            max_units: None,
            exit_when_idle: false,
            client_id: None,
            join_code: None,
            device_name: None,
            resting: false,
            in_flight: 1,
            parallel: 1,
            power: None,
            connect_to: None,
            deadline: None,
            delay: Duration::ZERO,
            community: true,
            ca_pem: None,
            stop: None,
            progress: None,
            telemetry: None,
            telemetry_every: TELEMETRY_EVERY,
            device_key: None,
            heal: None,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    pub completed: u32,
    pub accepted: u32,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    /// Result sent → ack received, per completed unit, in milliseconds.
    pub round_trips_ms: Vec<u32>,
    /// Units the coordinator called off before their result was sent (spec 0029).
    pub cancelled: u32,
}

impl Stats {
    pub fn merge(&mut self, other: Stats) {
        self.completed += other.completed;
        self.accepted += other.accepted;
        self.bytes_sent += other.bytes_sent;
        self.bytes_received += other.bytes_received;
        self.round_trips_ms.extend(other.round_trips_ms);
        self.cancelled += other.cancelled;
    }
}

/// Nearest-rank percentile of `sorted` (ascending), `q` in 0..=1; 0 when empty.
pub fn percentile(sorted: &[u32], q: f64) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// Computes one unit of a template that needs nothing but its params, with the
/// reference kernel.
pub fn compute(template_id: &str, version: u32, params: &Value) -> anyhow::Result<Value> {
    match (template_id, version) {
        (pi::ID, pi::VERSION) => {
            let p: pi::UnitParams = serde_json::from_value(params.clone())?;
            let inside = kernels::pi::count_inside(kernels::pi::UnitParams {
                seed: p.seed,
                unit_index: p.unit_index,
                samples: p.samples,
            });
            Ok(serde_json::to_value(pi::UnitOutput { inside })?)
        }
        (pt::ID, pt::VERSION) => {
            let p: pt::UnitParams = serde_json::from_value(params.clone())?;
            let mut rgb = vec![0.0; p.w as usize * p.h as usize * 3];
            kernels::pt::render_tile(
                &kernels::pt::TileParams {
                    width: p.width,
                    height: p.height,
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    spp: p.spp,
                    pass: p.pass,
                    seed: p.seed,
                },
                &mut rgb,
            );
            Ok(serde_json::to_value(pt::UnitOutput {
                rgb: pt::encode_rgb(&rgb),
            })?)
        }
        (nn::ID, nn::VERSION) => {
            let p: nn::UnitParams = serde_json::from_value(params.clone())?;
            let (output, _) = network::train_unit(&p).map_err(anyhow::Error::msg)?;
            Ok(serde_json::to_value(output)?)
        }
        _ => bail!("unsupported template {template_id} v{version}"),
    }
}

/// Computes one program unit (spec 0012) with the interpreter.
pub fn compute_program(module: &[u8], params: &Value, fuel: u64) -> anyhow::Result<Value> {
    let p: program::UnitParams = serde_json::from_value(params.clone())?;
    let input = STANDARD.decode(p.input)?;
    let output = programs::run(module, &input, fuel)?;
    Ok(serde_json::to_value(program::UnitOutput {
        output: STANDARD.encode(output),
    })?)
}

/// Computes one timetable unit (spec 0013): a search over the school, from its seed.
pub fn compute_timetable(school: &[u8], params: &Value) -> anyhow::Result<Value> {
    let p: tt::UnitParams = serde_json::from_value(params.clone())?;
    let school: tt::School = serde_json::from_slice(school)?;
    let problem = timetable::Problem::new(&school).map_err(anyhow::Error::msg)?;
    let slots = timetable::solve(
        &problem,
        timetable::Search::unit(p.seed, p.index, p.iterations),
    );
    let cost = timetable::cost(&problem, &slots).map_err(anyhow::Error::msg)?;
    let bytes: Vec<u8> = slots.iter().flat_map(|s| s.to_le_bytes()).collect();
    Ok(serde_json::to_value(tt::UnitOutput {
        slots: STANDARD.encode(bytes),
        cost: cost.total,
    })?)
}

/// The last sequence database read, by hash and alphabet: a device runs many units of
/// one database, and reading 16 MB of FASTA for each would cost more than some units.
type ReadDatabase = (String, kernels::sw::Alphabet, Arc<Vec<Vec<u8>>>);
static DATABASE: std::sync::Mutex<Option<ReadDatabase>> = std::sync::Mutex::new(None);

/// An alignment unit ready to compute: its database read (once per device, kept) and its
/// query encoded.
pub struct AlignmentUnit {
    pub alphabet: kernels::sw::Alphabet,
    pub query: Vec<u8>,
    pub first: u32,
    pub top: usize,
    sequences: Arc<Vec<Vec<u8>>>,
    last: u32,
}

impl AlignmentUnit {
    /// The unit's database sequences, as letter codes.
    pub fn targets(&self) -> Vec<&[u8]> {
        self.sequences[self.first as usize..self.last as usize]
            .iter()
            .map(Vec::as_slice)
            .collect()
    }
}

/// Prepares one alignment unit (spec 0024) from the database's FASTA text, checked
/// against the unit's hash when it was downloaded.
pub fn alignment_unit(database: &[u8], params: &Value) -> anyhow::Result<AlignmentUnit> {
    use kernels::sw::{Alphabet, parse_fasta};
    let p: sw::UnitParams = serde_json::from_value(params.clone())?;
    let alphabet = Alphabet::parse(&p.alphabet).context("unknown alphabet")?;
    let cached = DATABASE
        .lock()
        .ok()
        .and_then(|d| d.clone())
        .filter(|(sha, a, _)| *sha == p.database && *a == alphabet)
        .map(|(_, _, seqs)| seqs);
    let sequences = match cached {
        Some(seqs) => seqs,
        None => {
            let records = parse_fasta(database).map_err(anyhow::Error::msg)?;
            let seqs = Arc::new(
                records
                    .iter()
                    .map(|r| alphabet.encode(&r.sequence))
                    .collect::<Vec<_>>(),
            );
            if let Ok(mut d) = DATABASE.lock() {
                *d = Some((p.database.clone(), alphabet, seqs.clone()));
            }
            seqs
        }
    };
    anyhow::ensure!(
        p.first <= p.last && p.last as usize <= sequences.len(),
        "the unit's range is outside the database"
    );
    Ok(AlignmentUnit {
        alphabet,
        query: alphabet.encode(p.sequence.as_bytes()),
        first: p.first,
        top: p.top as usize,
        sequences,
        last: p.last,
    })
}

/// A unit's hits as the protocol sends them.
pub fn alignment_output(hits: Vec<kernels::sw::Hit>) -> anyhow::Result<Value> {
    Ok(serde_json::to_value(sw::UnitOutput {
        hits: hits
            .into_iter()
            .map(|h| sw::Hit {
                target: h.target,
                score: h.score as u32,
                query_end: h.query_end,
                target_end: h.target_end,
            })
            .collect(),
    })?)
}

/// Computes one alignment unit (spec 0024) on the CPU: the query against its range of
/// the database, the best hits kept.
pub fn compute_alignment(database: &[u8], params: &Value) -> anyhow::Result<Value> {
    let u = alignment_unit(database, params)?;
    let hits = kernels::sw::search(u.alphabet, &u.query, u.first, &u.targets(), u.top);
    alignment_output(hits)
}

/// Refuses a unit larger than the coordinator ever makes. The coordinator checks the same
/// when it takes a job, but the one that is asking may have been taken over, and this is
/// the owner's computer (spec 0057): a tile of 60 000 × 60 000 would fill its memory.
fn within_limits(template: &str, params: &Value) -> anyhow::Result<()> {
    let fits = match template {
        pi::ID => {
            let p: pi::UnitParams = serde_json::from_value(params.clone())?;
            p.samples <= pi::MAX_SAMPLES_PER_UNIT
        }
        pt::ID => {
            let p: pt::UnitParams = serde_json::from_value(params.clone())?;
            let inside = |from: u32, size: u32, whole: u32| {
                (1..=pt::MAX_TILE).contains(&size)
                    && whole <= pt::MAX_SIZE
                    && from.checked_add(size).is_some_and(|end| end <= whole)
            };
            inside(p.x, p.w, p.width) && inside(p.y, p.h, p.height) && p.spp <= pt::MAX_SPP
        }
        tt::ID => {
            let p: tt::UnitParams = serde_json::from_value(params.clone())?;
            p.iterations <= tt::MAX_ITERATIONS
        }
        sw::ID => {
            let p: sw::UnitParams = serde_json::from_value(params.clone())?;
            p.sequence.len() <= sw::MAX_QUERY_LETTERS && p.top <= sw::MAX_TOP
        }
        // The sweep checks its own configuration; a program has its sandbox.
        _ => true,
    };
    anyhow::ensure!(
        fits,
        "the unit is larger than any that Swarm makes; refusing it"
    );
    Ok(())
}

/// Where a unit's input comes from, if it needs one: the coordinator's `/api/{dir}`,
/// by hash and file extension.
pub fn needs_input<'a>(
    template: &'a TemplateRef,
    params: &'a Value,
) -> Option<(&'static str, &'a str, &'static str)> {
    match template.id.as_str() {
        program::ID => Some(("modules", template.sha256.as_str(), ".wasm")),
        tt::ID => Some((
            "blobs",
            params
                .get("school")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            ".json",
        )),
        sw::ID => Some((
            "blobs",
            params
                .get("database")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            ".json",
        )),
        _ => None,
    }
}

/// Files units refer to by their hash (program modules, schools), fetched from the
/// coordinator the first time a unit needs one and checked against the hash.
struct Downloads {
    http: reqwest::Client,
    base: reqwest::Url,
    cache: HashMap<String, Arc<Vec<u8>>>,
    cached_bytes: usize,
}

/// What downloads kept for later units may take together.
const MAX_CACHED_BYTES: usize = 64 << 20;
/// A download that sends nothing for this long, or is not done after the second, is
/// given up: the session waits for it.
const DOWNLOAD_SILENCE: Duration = Duration::from_secs(30);
const DOWNLOAD_TIME: Duration = Duration::from_secs(300);

/// The largest file a unit may refer to in `dir`: a program's module, or a school or a
/// sequence database.
fn largest(dir: &str) -> usize {
    match dir {
        "modules" => programs::MAX_MODULE_BYTES,
        _ => sw::MAX_DATABASE_BYTES,
    }
}

impl Downloads {
    fn new(opts: &Options) -> anyhow::Result<Self> {
        let mut base = reqwest::Url::parse(&opts.url)?;
        let scheme = match base.scheme() {
            "ws" => "http",
            "wss" => "https",
            other => bail!("unsupported scheme {other}"),
        };
        base.set_scheme(scheme)
            .map_err(|()| anyhow::anyhow!("cannot use {scheme} for {}", opts.url))?;
        base.set_path("/api/");
        let mut http = reqwest::Client::builder()
            .read_timeout(DOWNLOAD_SILENCE)
            .timeout(DOWNLOAD_TIME)
            // Never sent on: it could be to an address inside the owner's home, and the
            // error would tell the server what answers there.
            .redirect(reqwest::redirect::Policy::none())
            .tls_backend_preconfigured(tls_config(opts.ca_pem.as_deref())?);
        if let (Some(addr), Some(host)) = (opts.connect_to, base.host_str()) {
            http = http.resolve(host, addr);
        }
        Ok(Self {
            http: http.build()?,
            base,
            cache: HashMap::new(),
            cached_bytes: 0,
        })
    }

    /// `/api/{dir}/{sha256}{extension}`, checked against its hash as the browser does.
    async fn get(
        &mut self,
        dir: &str,
        sha256: &str,
        extension: &str,
    ) -> anyhow::Result<Arc<Vec<u8>>> {
        if let Some(bytes) = self.cache.get(sha256) {
            return Ok(bytes.clone());
        }
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("the unit names its input by something that is not a hash");
        }
        let url = self.base.join(&format!("{dir}/{sha256}{extension}"))?;
        let mut answer = self.http.get(url).send().await?;
        let status = answer.status();
        if !status.is_success() {
            bail!("{dir}/{sha256}: the server answered {}", status.as_u16());
        }
        let most = largest(dir);
        let mut bytes = Vec::new();
        while let Some(piece) = answer.chunk().await? {
            if bytes.len() + piece.len() > most {
                bail!("{dir}/{sha256} is over {most} bytes; refusing to read it");
            }
            bytes.extend_from_slice(&piece);
        }
        if hex::encode(Sha256::digest(&bytes)) != sha256 {
            bail!("{dir}/{sha256} hash mismatch; refusing to run");
        }
        let bytes = Arc::new(bytes);
        if self.cached_bytes + bytes.len() > MAX_CACHED_BYTES {
            self.cache.clear();
            self.cached_bytes = 0;
        }
        self.cached_bytes += bytes.len();
        self.cache.insert(sha256.to_owned(), bytes.clone());
        Ok(bytes)
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Empty answers in a row before an `exit_when_idle` worker leaves. One is not enough:
/// a unit another worker is claiming at that moment is skipped (`SKIP LOCKED`), so the
/// queue can look empty while a unit still needs a result from this worker.
const IDLE_ANSWERS: u32 = 3;
const IDLE_RETRY: Duration = Duration::from_millis(50);

/// The longest a connection may take to open, greeting included. Without it a line that
/// swallows a packet holds a computer back for good: nobody would try again.
const CONNECT_WAIT: Duration = Duration::from_secs(20);

async fn connect(opts: &Options, wait: Duration) -> anyhow::Result<Socket> {
    tokio::time::timeout(wait, open(opts))
        .await
        .map_err(|_| anyhow::anyhow!("timed out after {} s", wait.as_secs()))?
}

async fn open(opts: &Options) -> anyhow::Result<Socket> {
    let connector = Some(Connector::Rustls(Arc::new(tls_config(
        opts.ca_pem.as_deref(),
    )?)));
    let ws = match opts.connect_to {
        None => {
            connect_async_tls_with_config(&opts.url, None, false, connector)
                .await?
                .0
        }
        Some(addr) => {
            let tcp = TcpStream::connect(addr).await?;
            client_async_tls_with_config(opts.url.as_str(), tcp, None, connector)
                .await?
                .0
        }
    };
    Ok(ws)
}

/// How an agent checks its server (spec 0023, L3), for the connection and for every file
/// it takes from there: TLS 1.3 only, against the public authorities built into this
/// program, or against nothing but `ca_pem` when the network has an authority of its own.
/// What this computer's own list of authorities says does not matter, and nothing turns
/// the check off.
pub fn tls_config(ca_pem: Option<&[u8]>) -> anyhow::Result<rustls::ClientConfig> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut roots = rustls::RootCertStore::empty();
    match ca_pem {
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
        Some(pem) => {
            for cert in CertificateDer::pem_slice_iter(pem) {
                roots.add(cert.context("reading the CA file")?)?;
            }
            anyhow::ensure!(!roots.is_empty(), "no certificate in the CA file");
        }
    }
    // aws-lc-rs, which offers the post-quantum X25519MLKEM768 first (spec 0023). Named
    // here rather than left to rustls's crate features, so that a dependency switching on
    // another provider cannot make the default ambiguous.
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

/// How long a slot rests after a unit that took `elapsed`, computing `power` percent
/// of the time. 100 % (or more) does not rest; 0 is taken as 1 %.
pub fn rest_after(elapsed: Duration, power: u32) -> Duration {
    let p = power.clamp(1, 100);
    elapsed.mul_f64(f64::from(100 - p) / f64::from(p))
}

/// A unit computed by a slot: its lease, the outcome, and how long it took.
struct Computed {
    lease_id: Uuid,
    outcome: Outcome,
    elapsed: Duration,
}

enum Event {
    Stop,
    Telemetry,
    Retry,
    Beat,
    Computed(Computed),
    Rested,
    Partial(Uuid, Value),
    Heal(WorkerMessage),
    Frame(Option<Result<Message, tokio_tungstenite::tungstenite::Error>>),
}

/// Each unit's stop flag, by lease, from its assignment until it is computed: set when
/// the coordinator calls the unit off (spec 0029), or here, however the session ends.
#[derive(Default)]
struct StopFlags(HashMap<Uuid, Arc<AtomicBool>>);

impl Drop for StopFlags {
    fn drop(&mut self) {
        for stopped in self.0.values() {
            stopped.store(true, Ordering::Relaxed);
        }
    }
}

/// Tells the status page that the worker is connected, until dropped.
struct Online(Arc<Progress>);

impl Online {
    fn new(progress: Arc<Progress>) -> Self {
        progress.connected.store(true, Ordering::Relaxed);
        Self(progress)
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        self.0.connected.store(false, Ordering::Relaxed);
        self.0.computing.store(0, Ordering::Relaxed);
    }
}

/// Tells self-healing that its messages cannot go out any more, when dropped.
struct HealClosing<'a>(Option<&'a heal::HealDesk>);

impl Drop for HealClosing<'_> {
    fn drop(&mut self) {
        if let Some(d) = self.0 {
            d.opened(false);
        }
    }
}

/// Returns once `stop` turns true; never without one, or once its sender is gone.
async fn stop_requested(stop: &mut Option<tokio::sync::watch::Receiver<bool>>) {
    let Some(rx) = stop else {
        return pending().await;
    };
    if rx.wait_for(|s| *s).await.is_err() {
        pending::<()>().await;
    }
}

/// Sleeps until `at`, or forever when there is no such instant.
async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

/// How long to wait for the coordinator's challenge.
const PROOF_WAIT: Duration = Duration::from_secs(30);

/// The host (and a port other than the scheme's default) of a worker endpoint, as the
/// device signs it.
fn connected_host(url: &str) -> anyhow::Result<String> {
    let url = reqwest::Url::parse(url)?;
    let host = url.host_str().context("the URL has no host")?;
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// A device's key pair (spec 0023, L4): ECDSA P-256, the one algorithm every browser's
/// WebCrypto has, so browsers and agents prove themselves alike.
pub struct DeviceKey {
    pair: aws_lc_rs::signature::EcdsaKeyPair,
}

impl DeviceKey {
    /// A new key, and its PKCS#8 form to keep.
    pub fn generate() -> anyhow::Result<(Self, Vec<u8>)> {
        use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
        let rng = aws_lc_rs::rand::SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .map_err(|_| anyhow::anyhow!("could not make a device key"))?;
        let der = doc.as_ref().to_vec();
        Ok((Self::from_pkcs8(&der)?, der))
    }

    pub fn from_pkcs8(der: &[u8]) -> anyhow::Result<Self> {
        use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der)
            .map_err(|_| anyhow::anyhow!("not a P-256 device key"))?;
        Ok(Self { pair })
    }

    /// The key in `path`, or a new one written there, readable by this user only.
    pub fn load_or_create(path: &std::path::Path) -> anyhow::Result<Self> {
        match std::fs::read(path) {
            Ok(der) => {
                Self::from_pkcs8(&der).with_context(|| format!("reading {}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let (key, der) = Self::generate()?;
                let tmp = path.with_extension("new");
                {
                    let mut options = std::fs::OpenOptions::new();
                    options.write(true).create(true).truncate(true);
                    #[cfg(unix)]
                    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                    use std::io::Write as _;
                    let mut f = options
                        .open(&tmp)
                        .with_context(|| format!("writing {}", tmp.display()))?;
                    f.write_all(&der)?;
                    f.sync_all()?;
                }
                std::fs::rename(&tmp, path)?;
                Ok(key)
            }
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// The public key, uncompressed (65 bytes).
    pub fn public_key(&self) -> &[u8] {
        use aws_lc_rs::signature::KeyPair as _;
        self.pair.public_key().as_ref()
    }

    /// The id the coordinator gives this key ([`protocol::device_id`]).
    pub fn device_id(&self) -> Uuid {
        protocol::device_id(self.public_key())
    }

    /// An ECDSA P-256 SHA-256 signature, `r‖s` (64 bytes).
    pub fn sign(&self, message: &[u8]) -> anyhow::Result<Vec<u8>> {
        let rng = aws_lc_rs::rand::SystemRandom::new();
        let sig = self
            .pair
            .sign(&rng, message)
            .map_err(|_| anyhow::anyhow!("signing failed"))?;
        Ok(sig.as_ref().to_vec())
    }
}

impl std::fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceKey({})", self.device_id())
    }
}

/// Counts an answer of the coordinator. One that nothing was asked for ends the session:
/// units nobody requested would pile up without end.
fn answered(owed: &mut u32) -> anyhow::Result<()> {
    *owed = owed
        .checked_sub(1)
        .context("the coordinator answered what was not asked")?;
    Ok(())
}

/// The next tick of a heartbeat; never without one.
async fn beat(heartbeat: &mut Option<tokio::time::Interval>) {
    match heartbeat {
        Some(h) => {
            h.tick().await;
        }
        None => pending().await,
    }
}

/// Connects, then computes units with `engine` until the deadline, `max_units`, an
/// empty queue (`exit_when_idle`), removal from the network or the end of the connection.
pub async fn run(opts: Options, engine: Arc<dyn Engine>) -> anyhow::Result<Stats> {
    if opts.stop.as_ref().is_some_and(|s| *s.borrow()) {
        return Ok(Stats::default());
    }
    let mut line = Line::open(&opts).await?;
    line.introduce().await?;
    if opts.resting {
        line.wait_for_welcome().await?;
        return Ok(line.close().await);
    }
    let mut session = Session::new(line, engine)?;
    for _ in 0..session.asked_first {
        session.request_work().await?;
    }
    while !session.finished() {
        let event = session.next_event().await?;
        if session.handle(event).await?.is_break() {
            break;
        }
    }
    Ok(session.line.close().await)
}

/// A connection to the coordinator, and what went over it.
struct Line<'a> {
    opts: &'a Options,
    ws: Socket,
    stats: Stats,
    online: Online,
}

impl<'a> Line<'a> {
    async fn open(opts: &'a Options) -> anyhow::Result<Self> {
        let ws = connect(opts, CONNECT_WAIT)
            .await
            .with_context(|| format!("connecting to {}", opts.url))?;
        Ok(Self {
            opts,
            ws,
            stats: Stats::default(),
            online: Online::new(opts.progress.clone().unwrap_or_default()),
        })
    }

    async fn send(&mut self, msg: WorkerMessage) -> anyhow::Result<()> {
        let text = serde_json::to_string(&msg).expect("messages serialise");
        self.stats.bytes_sent += text.len() as u64;
        Ok(self.ws.send(Message::text(text)).await?)
    }

    async fn close(mut self) -> Stats {
        let _ = self.ws.close(None).await;
        self.stats
    }

    /// Says what this device is and, with a key, proves it.
    async fn introduce(&mut self) -> anyhow::Result<()> {
        let opts = self.opts;
        self.send(WorkerMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            client_version: opts.client_version.clone(),
            device: opts.device.clone(),
            // With a key, the coordinator derives the id from it unless this device
            // brings an older id (and its reputation) to bind to the key.
            client_id: match (&opts.device_key, opts.client_id) {
                (Some(_), id) => id,
                (None, id) => Some(id.unwrap_or_else(Uuid::new_v4)),
            },
            join_code: opts.join_code.clone(),
            community: (!opts.community).then_some(false),
            parallel: (opts.parallel > 1).then_some(opts.parallel),
            key: opts
                .device_key
                .as_ref()
                .map(|k| URL_SAFE_NO_PAD.encode(k.public_key())),
            cancels: true,
            device_name: opts.device_name.clone(),
            resting: opts.resting,
        })
        .await?;
        match &opts.device_key {
            Some(key) => self.prove(key).await,
            None => Ok(()),
        }
    }

    /// Proves the key before anything else (spec 0023, L4).
    async fn prove(&mut self, key: &DeviceKey) -> anyhow::Result<()> {
        let nonce = loop {
            let frame = tokio::time::timeout(PROOF_WAIT, self.ws.next())
                .await
                .context("no challenge from the coordinator")?
                .context("the coordinator closed the connection")??;
            let Message::Text(text) = frame else {
                continue;
            };
            self.stats.bytes_received += text.len() as u64;
            match serde_json::from_str::<CoordinatorMessage>(&text)? {
                CoordinatorMessage::Challenge { nonce } => break nonce,
                CoordinatorMessage::Error { message } => {
                    bail!("the coordinator refused: {message}")
                }
                other => bail!("expected a challenge, got {other:?}"),
            }
        };
        let host = connected_host(&self.opts.url)?;
        let signature = key.sign(&protocol::device_proof_message(&host, &nonce))?;
        self.send(WorkerMessage::Proof {
            signature: URL_SAFE_NO_PAD.encode(signature),
        })
        .await
    }

    /// For a device that only says it is there: until the coordinator has noted it.
    async fn wait_for_welcome(&mut self) -> anyhow::Result<()> {
        let greeted = async {
            while let Some(frame) = self.ws.next().await {
                let Message::Text(text) = frame? else {
                    continue;
                };
                match serde_json::from_str::<CoordinatorMessage>(&text)? {
                    CoordinatorMessage::Welcome { .. } => return Ok(()),
                    CoordinatorMessage::Error { message } => {
                        bail!("the coordinator refused: {message}")
                    }
                    _ => {}
                }
            }
            bail!("the coordinator closed the connection")
        };
        tokio::time::timeout(PROOF_WAIT, greeted)
            .await
            .context("no greeting from the coordinator")?
    }
}

/// An introduced connection computing units.
struct Session<'a> {
    line: Line<'a>,
    engine: Arc<dyn Engine>,
    stop: Option<tokio::sync::watch::Receiver<bool>>,
    deadline: Option<tokio::time::Instant>,
    downloads: Downloads,

    /// Replies the coordinator still owes: an assign or no_work per request, an ack per
    /// result. Draining stops new requests; the worker leaves once nothing is owed and
    /// nothing is left to compute.
    owed: u32,
    draining: bool,
    /// Units asked for before `welcome`: up to what any coordinator allows. It may allow
    /// more (a device computing several units at once), and the rest are asked for then.
    asked_first: u32,
    retry_at: Option<tokio::time::Instant>,
    retries: u32,
    idle_answers: u32,
    heartbeat: Option<tokio::time::Interval>,
    /// The first tick comes right after `welcome`.
    telemetry_at: Option<tokio::time::Instant>,

    queue: VecDeque<(Uuid, Unit)>,
    /// Units assigned and not yet computed: kept alive by heartbeats as well.
    computing: HashSet<Uuid>,
    /// Units called off while computing (spec 0029): their outcome is dropped.
    cancelled: HashSet<Uuid>,
    /// Results sent and not yet acknowledged, with when they were sent.
    sent: HashMap<Uuid, Instant>,
    /// Each unit's template and, once computed, how long it took: for `progress.recent`.
    about: HashMap<Uuid, (String, u64)>,
    slots: JoinSet<Computed>,
    resting: JoinSet<()>,
    network_power: u32,

    /// Pieces of answers being written (spec 0033), once `welcome` says they are wanted.
    partial_tx: tokio::sync::mpsc::UnboundedSender<(Uuid, Value)>,
    partial_rx: tokio::sync::mpsc::UnboundedReceiver<(Uuid, Value)>,
    partials_wanted: bool,
    /// Self-healing's outgoing messages, once `welcome` says the coordinator takes them.
    heal_rx:
        Option<tokio::sync::MutexGuard<'a, tokio::sync::mpsc::UnboundedReceiver<WorkerMessage>>>,
    heal_open: bool,
    _heal_closing: HealClosing<'a>,
    stop_flags: StopFlags,
}

impl<'a> Session<'a> {
    fn new(line: Line<'a>, engine: Arc<dyn Engine>) -> anyhow::Result<Self> {
        let opts = line.opts;
        let (partial_tx, partial_rx) = tokio::sync::mpsc::unbounded_channel();
        Ok(Self {
            engine,
            stop: opts.stop.clone(),
            deadline: opts.deadline.map(tokio::time::Instant::from_std),
            downloads: Downloads::new(opts)?,
            owed: 0,
            draining: false,
            asked_first: opts.in_flight.clamp(1, MAX_LEASES_PER_WORKER),
            retry_at: None,
            retries: 0,
            idle_answers: 0,
            heartbeat: None,
            telemetry_at: None,
            queue: VecDeque::new(),
            computing: HashSet::new(),
            cancelled: HashSet::new(),
            sent: HashMap::new(),
            about: HashMap::new(),
            slots: JoinSet::new(),
            resting: JoinSet::new(),
            network_power: 100,
            partial_tx,
            partial_rx,
            partials_wanted: false,
            heal_rx: opts.heal.as_ref().and_then(|d| d.rx.try_lock().ok()),
            heal_open: false,
            _heal_closing: HealClosing(opts.heal.as_deref()),
            stop_flags: StopFlags::default(),
            line,
        })
    }

    fn progress(&self) -> &Progress {
        &self.line.online.0
    }

    async fn request_work(&mut self) -> anyhow::Result<()> {
        self.line.send(WorkerMessage::RequestWork).await?;
        self.owed += 1;
        Ok(())
    }

    /// Sends a unit's result or failure, which the coordinator will acknowledge.
    async fn send_outcome(&mut self, lease_id: Uuid, msg: WorkerMessage) -> anyhow::Result<()> {
        self.sent.insert(lease_id, Instant::now());
        self.line.send(msg).await?;
        self.owed += 1;
        Ok(())
    }

    /// Fills the free slots from the queue; true once nothing is left to do or wait for.
    fn finished(&mut self) -> bool {
        let parallel = self.line.opts.parallel.max(1) as usize;
        while self.slots.len() + self.resting.len() < parallel
            && let Some((lease_id, unit)) = self.queue.pop_front()
        {
            let (engine, delay) = (self.engine.clone(), self.line.opts.delay);
            self.slots
                .spawn(compute_in_slot(engine, lease_id, unit, delay));
        }
        self.draining && self.owed == 0 && self.queue.is_empty() && self.slots.is_empty()
    }

    async fn next_event(&mut self) -> anyhow::Result<Event> {
        self.progress()
            .computing
            .store(self.computing.len() as u32, Ordering::Relaxed);
        Ok(tokio::select! {
            () = stop_requested(&mut self.stop) => Event::Stop,
            () = sleep_until_opt(self.deadline) => Event::Stop,
            () = sleep_until_opt(self.retry_at) => Event::Retry,
            () = sleep_until_opt(self.telemetry_at) => Event::Telemetry,
            () = beat(&mut self.heartbeat) => Event::Beat,
            Some(done) = self.slots.join_next(), if !self.slots.is_empty() => match done {
                Ok(computed) => Event::Computed(computed),
                Err(e) => bail!("a unit's task failed: {e}"),
            },
            Some(_) = self.resting.join_next(), if !self.resting.is_empty() => Event::Rested,
            Some((lease_id, delta)) = self.partial_rx.recv() => Event::Partial(lease_id, delta),
            Some(msg) = async { self.heal_rx.as_mut()?.recv().await }, if self.heal_open => {
                Event::Heal(msg)
            }
            frame = self.line.ws.next() => Event::Frame(frame),
        })
    }

    /// Breaks when the session is over.
    async fn handle(&mut self, event: Event) -> anyhow::Result<ControlFlow<()>> {
        match event {
            Event::Stop | Event::Frame(None) => return Ok(ControlFlow::Break(())),
            Event::Rested => {}
            Event::Partial(lease_id, delta) => {
                // Only for a unit still being computed: a late piece is no use.
                if self.computing.contains(&lease_id) {
                    self.line
                        .send(WorkerMessage::Partial { lease_id, delta })
                        .await?;
                }
            }
            Event::Heal(msg) => {
                if let Some(d) = &self.line.opts.heal {
                    d.sent(&msg);
                }
                self.line.send(msg).await?;
            }
            Event::Telemetry => self.send_telemetry().await?,
            Event::Retry => {
                self.retry_at = None;
                for _ in 0..std::mem::take(&mut self.retries) {
                    self.request_work().await?;
                }
            }
            Event::Beat => {
                let lease_ids = self.sent.keys().chain(&self.computing).copied().collect();
                self.line
                    .send(WorkerMessage::Heartbeat { lease_ids })
                    .await?;
            }
            Event::Computed(computed) => self.computed(computed).await?,
            Event::Frame(Some(frame)) => match frame? {
                Message::Text(text) => return self.hear(&text).await,
                Message::Close(_) => return Ok(ControlFlow::Break(())),
                _ => {}
            },
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn send_telemetry(&mut self) -> anyhow::Result<()> {
        let opts = self.line.opts;
        self.telemetry_at = Some(tokio::time::Instant::now() + opts.telemetry_every);
        let Some(source) = &opts.telemetry else {
            return Ok(());
        };
        let mut hours = source.pending();
        // The latest hours, if a long time offline left more than fit.
        let skip = hours.len().saturating_sub(MAX_TELEMETRY_HOURS);
        hours.drain(..skip);
        if !hours.is_empty() {
            self.line.send(WorkerMessage::Telemetry { hours }).await?;
        }
        Ok(())
    }

    async fn computed(&mut self, computed: Computed) -> anyhow::Result<()> {
        let Computed {
            lease_id,
            outcome,
            elapsed,
        } = computed;
        self.stop_flags.0.remove(&lease_id);
        if self.cancelled.remove(&lease_id) {
            // Called off while it computed: nobody wants the outcome, and its slot was
            // asked to be filled when the `cancel` came.
            self.about.remove(&lease_id);
            return Ok(());
        }
        self.computing.remove(&lease_id);
        if let Some(a) = self.about.get_mut(&lease_id) {
            a.1 = elapsed.as_millis() as u64;
        }
        let msg = match outcome {
            Outcome::Done(output) => WorkerMessage::Result {
                lease_id,
                output,
                elapsed_ms: elapsed.as_millis() as u32,
            },
            Outcome::Failed { reason, unfit } => WorkerMessage::Failed {
                lease_id,
                reason,
                unfit,
            },
        };
        self.send_outcome(lease_id, msg).await?;
        if let Some(own) = &self.line.opts.power {
            let own = own.load(Ordering::Relaxed);
            let rest = rest_after(elapsed, own.min(self.network_power));
            if !rest.is_zero() {
                self.resting.spawn(tokio::time::sleep(rest));
            }
        }
        Ok(())
    }

    /// Handles one message of the coordinator; breaks when the session is over.
    async fn hear(&mut self, text: &str) -> anyhow::Result<ControlFlow<()>> {
        self.line.stats.bytes_received += text.len() as u64;
        let opts = self.line.opts;
        match serde_json::from_str::<CoordinatorMessage>(text)? {
            CoordinatorMessage::Welcome {
                heartbeat_interval_ms,
                max_leases,
                partials,
                heal,
                number,
                name,
                ..
            } => {
                if let Ok(mut called) = self.progress().called.lock() {
                    *called = (number, name);
                }
                self.partials_wanted = partials;
                self.heal_open = heal && self.heal_rx.is_some();
                if let Some(d) = &opts.heal {
                    d.opened(self.heal_open);
                }
                self.welcomed(heartbeat_interval_ms, max_leases).await?;
            }
            CoordinatorMessage::Assign {
                lease_id,
                template,
                params,
                ..
            } => self.assigned(lease_id, template, params).await?,
            CoordinatorMessage::Ack {
                lease_id, accepted, ..
            } => self.acknowledged(lease_id, accepted).await?,
            CoordinatorMessage::Cancel { lease_id } => self.called_off(lease_id).await?,
            CoordinatorMessage::NoWork { retry_after_ms } => self.nothing_to_do(retry_after_ms)?,
            // Paused, outside working hours or awaiting approval: work requests get
            // `no_work` meanwhile, which already paces the worker. The power cap applies
            // from the next unit on.
            CoordinatorMessage::Control { control, max_power } => {
                self.network_power = max_power;
                let progress = self.progress();
                progress.network_power.store(max_power, Ordering::Relaxed);
                let removed = control == DeviceControl::Removed;
                if let Ok(mut c) = progress.control.lock() {
                    *c = Some(control);
                }
                if removed {
                    return Ok(ControlFlow::Break(()));
                }
            }
            CoordinatorMessage::Advice {
                request_id,
                advice,
                error,
            } => {
                if let Some(d) = &opts.heal {
                    d.answered(
                        request_id,
                        advice.ok_or_else(|| error.unwrap_or_else(|| "no advice".into())),
                    );
                }
            }
            CoordinatorMessage::TelemetryStored { through } => {
                if let Some(source) = &opts.telemetry {
                    source.stored(through);
                }
            }
            CoordinatorMessage::Error { message } => bail!("coordinator error: {message}"),
            // Only right after hello, answered then.
            CoordinatorMessage::Challenge { .. } => bail!("an unexpected challenge"),
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Asks for the rest of what this coordinator allows, and starts the clocks.
    async fn welcomed(
        &mut self,
        heartbeat_interval_ms: u32,
        max_leases: Option<u32>,
    ) -> anyhow::Result<()> {
        let allowed = max_leases.unwrap_or(MAX_LEASES_PER_WORKER);
        for _ in self.asked_first..self.line.opts.in_flight.min(allowed) {
            if self.draining {
                break;
            }
            self.request_work().await?;
        }
        let period = Duration::from_millis(heartbeat_interval_ms.into());
        let mut h = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        h.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.heartbeat = Some(h);
        if self.line.opts.telemetry.is_some() {
            self.telemetry_at = Some(tokio::time::Instant::now());
        }
        Ok(())
    }

    /// Queues a unit, with the file it needs; one that cannot be computed is refused.
    async fn assigned(
        &mut self,
        lease_id: Uuid,
        template: TemplateRef,
        params: Value,
    ) -> anyhow::Result<()> {
        answered(&mut self.owed)?;
        self.idle_answers = 0;
        self.computing.insert(lease_id);
        self.about.insert(lease_id, (template.id.clone(), 0));
        let input = match within_limits(&template.id, &params) {
            Err(e) => Err(e),
            Ok(()) => match needs_input(&template, &params) {
                None => Ok(None),
                Some((dir, sha256, ext)) => self.downloads.get(dir, sha256, ext).await.map(Some),
            },
        };
        let input = match input {
            Ok(input) => input,
            Err(e) => {
                tracing::warn!(template = template.id, "refused a unit: {e:#}");
                self.computing.remove(&lease_id);
                let msg = WorkerMessage::Failed {
                    lease_id,
                    reason: format!("{e:#}"),
                    unfit: false,
                };
                return self.send_outcome(lease_id, msg).await;
            }
        };
        let mut unit = Unit::new(template, params, input);
        self.stop_flags.0.insert(lease_id, unit.stopped.clone());
        if self.partials_wanted {
            unit.partials = Some(Partials {
                lease_id,
                tx: self.partial_tx.clone(),
            });
        }
        self.queue.push_back((lease_id, unit));
        Ok(())
    }

    async fn acknowledged(&mut self, lease_id: Uuid, accepted: bool) -> anyhow::Result<()> {
        answered(&mut self.owed)?;
        let stats = &mut self.line.stats;
        if let Some(at) = self.sent.remove(&lease_id) {
            stats.round_trips_ms.push(at.elapsed().as_millis() as u32);
        }
        stats.completed += 1;
        stats.accepted += u32::from(accepted);
        let completed = stats.completed;
        let (template, compute_ms) = self.about.remove(&lease_id).unwrap_or_default();
        self.progress().finished(Finished {
            template,
            at_ms: unix_ms(),
            compute_ms,
            accepted,
        });
        if self.line.opts.max_units.is_some_and(|max| completed >= max) {
            self.draining = true;
        }
        if !self.draining {
            self.request_work().await?;
        }
        Ok(())
    }

    /// Not an answer to a request (spec 0029): a unit nobody needs any more. One not
    /// started leaves the queue; one computing is told to stop. Either way its result is
    /// never sent, and its place goes to the next unit. One whose result already went out
    /// is acknowledged as usual.
    async fn called_off(&mut self, lease_id: Uuid) -> anyhow::Result<()> {
        let queued = self.queue.iter().position(|(id, _)| *id == lease_id);
        if let Some(at) = queued {
            self.queue.remove(at);
            self.stop_flags.0.remove(&lease_id);
            self.about.remove(&lease_id);
        } else if self.computing.contains(&lease_id) {
            if let Some(stopped) = self.stop_flags.0.get(&lease_id) {
                stopped.store(true, Ordering::Relaxed);
            }
            self.cancelled.insert(lease_id);
        } else {
            return Ok(());
        }
        self.computing.remove(&lease_id);
        self.line.stats.cancelled += 1;
        tracing::debug!(%lease_id, "a unit was called off");
        if !self.draining {
            self.request_work().await?;
        }
        Ok(())
    }

    /// The queue is empty: asks again later, or leaves (`exit_when_idle`).
    fn nothing_to_do(&mut self, retry_after_ms: u32) -> anyhow::Result<()> {
        answered(&mut self.owed)?;
        self.idle_answers += 1;
        let mut wait = Duration::from_millis(retry_after_ms.into());
        if self.line.opts.exit_when_idle {
            self.draining |= self.idle_answers >= IDLE_ANSWERS;
            wait = wait.min(IDLE_RETRY);
        }
        if !self.draining {
            self.retries += 1;
            self.retry_at
                .get_or_insert_with(|| tokio::time::Instant::now() + wait);
        }
        Ok(())
    }
}

/// Computes one unit away from the connection, then waits `delay`.
async fn compute_in_slot(
    engine: Arc<dyn Engine>,
    lease_id: Uuid,
    unit: Unit,
    delay: Duration,
) -> Computed {
    let stopped = unit.stopped.clone();
    let started = Instant::now();
    let outcome = tokio::task::spawn_blocking(move || engine.compute(unit))
        .await
        .unwrap_or_else(|e| Outcome::failed(format!("the computation failed: {e}")));
    // A simulated slow device stops waiting as soon as its unit is called off.
    let until = tokio::time::Instant::now() + delay;
    while !stopped.load(Ordering::Relaxed) && tokio::time::Instant::now() < until {
        tokio::time::sleep_until(
            until.min(tokio::time::Instant::now() + Duration::from_millis(20)),
        )
        .await;
    }
    Computed {
        lease_id,
        outcome,
        elapsed: started.elapsed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line that opens and then says nothing must not hold a computer back for good.
    #[tokio::test]
    async fn a_silent_server_is_given_up() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let device = DeviceInfo {
            backend: protocol::Backend::Native,
            vendor: "cpu".into(),
            architecture: "x".into(),
            max_buffer_size: None,
            capabilities: Vec::new(),
        };
        for connect_to in [None, Some(addr)] {
            let mut opts = Options::new(format!("ws://{addr}/ws/worker"), "t", device.clone());
            opts.connect_to = connect_to;
            let error = connect(&opts, Duration::from_millis(100))
                .await
                .unwrap_err();
            assert!(error.to_string().contains("timed out"), "{error}");
        }
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let v: Vec<u32> = (1..=100).collect();
        assert_eq!(percentile(&v, 0.5), 50);
        assert_eq!(percentile(&v, 0.95), 95);
        assert_eq!(percentile(&v, 0.99), 99);
        assert_eq!(percentile(&v, 1.0), 100);
        assert_eq!(percentile(&v, 0.0), 1);
        assert_eq!(percentile(&[7], 0.5), 7);
        assert_eq!(percentile(&[], 0.5), 0);
        assert_eq!(percentile(&[1, 2, 3], 0.5), 2);
    }

    #[test]
    fn progress_counts_units_and_keeps_the_last_ones() {
        let p = Progress::default();
        for i in 0..(RECENT_UNITS as u64 + 5) {
            p.finished(Finished {
                template: format!("t{i}"),
                at_ms: i as i64,
                compute_ms: 10,
                accepted: i % 2 == 0,
            });
        }
        let n = RECENT_UNITS as u64 + 5;
        assert_eq!(p.completed.load(Ordering::Relaxed), n);
        assert_eq!(p.accepted.load(Ordering::Relaxed), n.div_ceil(2));
        assert_eq!(p.compute_ms.load(Ordering::Relaxed), n * 10);
        let recent = p.recent.lock().unwrap();
        assert_eq!(recent.len(), RECENT_UNITS);
        assert_eq!(recent.front().unwrap().template, "t5");
        assert_eq!(recent.back().unwrap().template, format!("t{}", n - 1));
    }

    #[test]
    fn rest_keeps_the_share_of_time_computing() {
        let s = Duration::from_secs(1);
        assert_eq!(rest_after(s, 100), Duration::ZERO);
        assert_eq!(rest_after(s, 150), Duration::ZERO);
        assert_eq!(
            rest_after(s, 75),
            Duration::from_secs(1).mul_f64(25.0 / 75.0)
        );
        assert_eq!(rest_after(s, 50), s);
        assert_eq!(rest_after(s, 25), Duration::from_secs(3));
        assert_eq!(rest_after(s, 0), Duration::from_secs(99));
    }

    #[test]
    fn inputs_come_from_their_hash() {
        let template = |id: &str| TemplateRef {
            id: id.into(),
            version: 1,
            sha256: "m".into(),
        };
        let params = serde_json::json!({ "school": "s" });
        assert_eq!(
            needs_input(&template(program::ID), &params),
            Some(("modules", "m", ".wasm"))
        );
        assert_eq!(
            needs_input(&template(tt::ID), &params),
            Some(("blobs", "s", ".json"))
        );
        assert_eq!(needs_input(&template(pi::ID), &params), None);
    }

    #[test]
    fn the_reference_engine_computes_pi_as_the_kernel() {
        let unit = Unit::new(
            TemplateRef {
                id: pi::ID.into(),
                version: pi::VERSION,
                sha256: String::new(),
            },
            serde_json::json!({ "seed": 42, "unit_index": 0, "samples": 65536 }),
            None,
        );
        assert_eq!(
            Reference::default().compute(unit),
            Outcome::Done(serde_json::json!({ "inside": 51425 }))
        );
    }
}
