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

/// Ends with the session: tells the units still computing, and the status page.
struct Session {
    /// Each unit's stop flag, by lease, from its assignment until it is computed: set
    /// when the coordinator calls the unit off (spec 0029) or the session ends.
    units: HashMap<Uuid, Arc<AtomicBool>>,
    progress: Arc<Progress>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for stopped in self.units.values() {
            stopped.store(true, Ordering::Relaxed);
        }
        self.progress.connected.store(false, Ordering::Relaxed);
        self.progress.computing.store(0, Ordering::Relaxed);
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

/// Connects, then computes units with `engine` until the deadline, `max_units`, an
/// empty queue (`exit_when_idle`), removal from the network or the end of the connection.
pub async fn run(opts: Options, engine: Arc<dyn Engine>) -> anyhow::Result<Stats> {
    let mut stop = opts.stop.clone();
    if stop.as_ref().is_some_and(|s| *s.borrow()) {
        return Ok(Stats::default());
    }
    let mut ws = connect(&opts, CONNECT_WAIT)
        .await
        .with_context(|| format!("connecting to {}", opts.url))?;
    let progress = opts.progress.clone().unwrap_or_default();
    // However the session ends, units still computing are told, and the status says so.
    let mut session = Session {
        units: HashMap::new(),
        progress: progress.clone(),
    };
    progress.connected.store(true, Ordering::Relaxed);

    let mut stats = Stats::default();
    let send = async |ws: &mut Socket, stats: &mut Stats, msg: WorkerMessage| {
        let text = serde_json::to_string(&msg).expect("messages serialise");
        stats.bytes_sent += text.len() as u64;
        ws.send(Message::text(text)).await
    };
    send(
        &mut ws,
        &mut stats,
        WorkerMessage::Hello {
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
        },
    )
    .await?;
    // Prove the key before anything else (spec 0023, L4).
    if let Some(key) = &opts.device_key {
        let nonce = loop {
            let frame = tokio::time::timeout(PROOF_WAIT, ws.next())
                .await
                .context("no challenge from the coordinator")?
                .context("the coordinator closed the connection")??;
            let Message::Text(text) = frame else {
                continue;
            };
            stats.bytes_received += text.len() as u64;
            match serde_json::from_str::<CoordinatorMessage>(&text)? {
                CoordinatorMessage::Challenge { nonce } => break nonce,
                CoordinatorMessage::Error { message } => {
                    bail!("the coordinator refused: {message}")
                }
                other => bail!("expected a challenge, got {other:?}"),
            }
        };
        let host = connected_host(&opts.url)?;
        let signature = key.sign(&protocol::device_proof_message(&host, &nonce))?;
        send(
            &mut ws,
            &mut stats,
            WorkerMessage::Proof {
                signature: URL_SAFE_NO_PAD.encode(signature),
            },
        )
        .await?;
    }

    if opts.resting {
        let greeted = async {
            while let Some(frame) = ws.next().await {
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
            .context("no greeting from the coordinator")??;
        let _ = ws.close(None).await;
        return Ok(stats);
    }

    // Replies the coordinator still owes: an assign or no_work per request, an ack per
    // result. Draining stops new requests; the worker leaves once nothing is owed and
    // nothing is left to compute.
    let mut owed = 0u32;
    let mut draining = false;
    // Up to what any coordinator allows; `welcome` may allow more (a device computing
    // several units at once), and the rest are asked for then.
    let first = opts.in_flight.clamp(1, MAX_LEASES_PER_WORKER);
    for _ in 0..first {
        send(&mut ws, &mut stats, WorkerMessage::RequestWork).await?;
        owed += 1;
    }

    let deadline = opts.deadline.map(tokio::time::Instant::from_std);
    let mut downloads = Downloads::new(&opts)?;
    let mut retry_at = None;
    let mut retries = 0u32;
    let mut heartbeat = None::<tokio::time::Interval>;
    // Results sent and not yet acknowledged, with when they were sent.
    let mut sent: HashMap<Uuid, Instant> = HashMap::new();
    // Units assigned and not yet computed: kept alive by heartbeats as well.
    let mut computing: HashSet<Uuid> = HashSet::new();
    // Each unit's template and, once computed, how long it took: for `progress.recent`.
    let mut about: HashMap<Uuid, (String, u64)> = HashMap::new();
    let mut queue: VecDeque<(Uuid, Unit)> = VecDeque::new();
    // Units called off while computing (spec 0029): their outcome is dropped.
    let mut cancelled: HashSet<Uuid> = HashSet::new();
    // Pieces of answers being written (spec 0033), once `welcome` says they are wanted.
    let (partial_tx, mut partial_rx) = tokio::sync::mpsc::unbounded_channel::<(Uuid, Value)>();
    let mut partials_wanted = false;
    // Self-healing's outgoing messages, once `welcome` says the coordinator takes them.
    let mut heal_rx = opts.heal.as_ref().and_then(|d| d.rx.try_lock().ok());
    let mut heal_open = false;
    struct Closing<'a>(Option<&'a heal::HealDesk>);
    impl Drop for Closing<'_> {
        fn drop(&mut self) {
            if let Some(d) = self.0 {
                d.opened(false);
            }
        }
    }
    let _closing = Closing(opts.heal.as_deref());
    let mut slots: JoinSet<Computed> = JoinSet::new();
    let mut resting: JoinSet<()> = JoinSet::new();
    let parallel = opts.parallel.max(1) as usize;
    let mut network_power = 100u32;
    // The first tick comes right after `welcome`.
    let mut telemetry_at = None::<tokio::time::Instant>;
    let mut idle_answers = 0u32;

    loop {
        // Fill the free slots from the queue.
        while slots.len() + resting.len() < parallel
            && let Some((lease_id, unit)) = queue.pop_front()
        {
            let (engine, delay) = (engine.clone(), opts.delay);
            let stopped = unit.stopped.clone();
            slots.spawn(async move {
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
            });
        }
        if draining && owed == 0 && queue.is_empty() && slots.is_empty() {
            break;
        }

        let beat = async {
            match heartbeat.as_mut() {
                Some(h) => h.tick().await,
                None => pending().await,
            }
        };
        progress
            .computing
            .store(computing.len() as u32, Ordering::Relaxed);
        let event = tokio::select! {
            () = stop_requested(&mut stop) => Event::Stop,
            _ = sleep_until_opt(deadline) => Event::Stop,
            _ = sleep_until_opt(retry_at) => Event::Retry,
            _ = sleep_until_opt(telemetry_at) => Event::Telemetry,
            _ = beat => Event::Beat,
            Some(done) = slots.join_next(), if !slots.is_empty() => match done {
                Ok(computed) => Event::Computed(computed),
                Err(e) => bail!("a unit's task failed: {e}"),
            },
            Some(_) = resting.join_next(), if !resting.is_empty() => Event::Rested,
            Some((lease_id, delta)) = partial_rx.recv() => Event::Partial(lease_id, delta),
            Some(msg) = async { heal_rx.as_mut()?.recv().await }, if heal_open => Event::Heal(msg),
            frame = ws.next() => Event::Frame(frame),
        };
        let frame = match event {
            Event::Stop => break,
            Event::Rested => continue,
            Event::Partial(lease_id, delta) => {
                // Only for a unit still being computed: a late piece is no use.
                if computing.contains(&lease_id) {
                    send(
                        &mut ws,
                        &mut stats,
                        WorkerMessage::Partial { lease_id, delta },
                    )
                    .await?;
                }
                continue;
            }
            Event::Heal(msg) => {
                if let Some(d) = &opts.heal {
                    d.sent(&msg);
                }
                send(&mut ws, &mut stats, msg).await?;
                continue;
            }
            Event::Telemetry => {
                telemetry_at = Some(tokio::time::Instant::now() + opts.telemetry_every);
                if let Some(source) = &opts.telemetry {
                    let mut hours = source.pending();
                    // The latest hours, if a long time offline left more than fit.
                    let skip = hours.len().saturating_sub(MAX_TELEMETRY_HOURS);
                    hours.drain(..skip);
                    if !hours.is_empty() {
                        send(&mut ws, &mut stats, WorkerMessage::Telemetry { hours }).await?;
                    }
                }
                continue;
            }
            Event::Retry => {
                retry_at = None;
                for _ in 0..std::mem::take(&mut retries) {
                    send(&mut ws, &mut stats, WorkerMessage::RequestWork).await?;
                    owed += 1;
                }
                continue;
            }
            Event::Beat => {
                let lease_ids = sent.keys().chain(computing.iter()).copied().collect();
                send(&mut ws, &mut stats, WorkerMessage::Heartbeat { lease_ids }).await?;
                continue;
            }
            Event::Computed(Computed {
                lease_id,
                outcome,
                elapsed,
            }) => {
                session.units.remove(&lease_id);
                if cancelled.remove(&lease_id) {
                    // Called off while it computed: nobody wants the outcome, and its
                    // slot was asked to be filled when the `cancel` came.
                    about.remove(&lease_id);
                    continue;
                }
                computing.remove(&lease_id);
                if let Some(a) = about.get_mut(&lease_id) {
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
                sent.insert(lease_id, Instant::now());
                send(&mut ws, &mut stats, msg).await?;
                owed += 1;
                if let Some(own) = &opts.power {
                    let own = own.load(Ordering::Relaxed);
                    let rest = rest_after(elapsed, own.min(network_power));
                    if !rest.is_zero() {
                        resting.spawn(tokio::time::sleep(rest));
                    }
                }
                continue;
            }
            Event::Frame(frame) => frame,
        };
        let text = match frame {
            None => break,
            Some(frame) => match frame? {
                Message::Text(t) => t,
                Message::Close(_) => break,
                _ => continue,
            },
        };
        stats.bytes_received += text.len() as u64;
        match serde_json::from_str::<CoordinatorMessage>(&text)? {
            CoordinatorMessage::Welcome {
                heartbeat_interval_ms,
                max_leases,
                partials,
                heal,
                number,
                name,
                ..
            } => {
                if let Ok(mut called) = progress.called.lock() {
                    *called = (number, name);
                }
                partials_wanted = partials;
                heal_open = heal && heal_rx.is_some();
                if let Some(d) = &opts.heal {
                    d.opened(heal_open);
                }
                let allowed = max_leases.unwrap_or(MAX_LEASES_PER_WORKER);
                for _ in first..opts.in_flight.min(allowed) {
                    if draining {
                        break;
                    }
                    send(&mut ws, &mut stats, WorkerMessage::RequestWork).await?;
                    owed += 1;
                }
                let period = Duration::from_millis(heartbeat_interval_ms.into());
                let mut h = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
                h.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                heartbeat = Some(h);
                if opts.telemetry.is_some() {
                    telemetry_at = Some(tokio::time::Instant::now());
                }
            }
            CoordinatorMessage::Assign {
                lease_id,
                template,
                params,
                ..
            } => {
                answered(&mut owed)?;
                idle_answers = 0;
                computing.insert(lease_id);
                about.insert(lease_id, (template.id.clone(), 0));
                let input = match within_limits(&template.id, &params) {
                    Err(e) => Err(e),
                    Ok(()) => match needs_input(&template, &params) {
                        None => Ok(None),
                        Some((dir, sha256, ext)) => downloads.get(dir, sha256, ext).await.map(Some),
                    },
                };
                let input = match input {
                    Ok(input) => input,
                    Err(e) => {
                        tracing::warn!(template = template.id, "refused a unit: {e:#}");
                        computing.remove(&lease_id);
                        let msg = WorkerMessage::Failed {
                            lease_id,
                            reason: format!("{e:#}"),
                            unfit: false,
                        };
                        sent.insert(lease_id, Instant::now());
                        send(&mut ws, &mut stats, msg).await?;
                        owed += 1;
                        continue;
                    }
                };
                let mut unit = Unit::new(template, params, input);
                session.units.insert(lease_id, unit.stopped.clone());
                if partials_wanted {
                    unit.partials = Some(Partials {
                        lease_id,
                        tx: partial_tx.clone(),
                    });
                }
                queue.push_back((lease_id, unit));
            }
            CoordinatorMessage::Ack {
                lease_id, accepted, ..
            } => {
                answered(&mut owed)?;
                if let Some(at) = sent.remove(&lease_id) {
                    stats.round_trips_ms.push(at.elapsed().as_millis() as u32);
                }
                stats.completed += 1;
                stats.accepted += u32::from(accepted);
                let (template, compute_ms) = about.remove(&lease_id).unwrap_or_default();
                progress.finished(Finished {
                    template,
                    at_ms: unix_ms(),
                    compute_ms,
                    accepted,
                });
                if opts.max_units.is_some_and(|max| stats.completed >= max) {
                    draining = true;
                }
                if !draining {
                    send(&mut ws, &mut stats, WorkerMessage::RequestWork).await?;
                    owed += 1;
                }
            }
            // Not an answer to a request (spec 0029): a unit nobody needs any more. One
            // not started leaves the queue; one computing is told to stop. Either way
            // its result is never sent, and its place goes to the next unit. One whose
            // result already went out is acknowledged as usual.
            CoordinatorMessage::Cancel { lease_id } => {
                let queued = queue.iter().position(|(id, _)| *id == lease_id);
                if let Some(at) = queued {
                    queue.remove(at);
                    session.units.remove(&lease_id);
                    about.remove(&lease_id);
                } else if computing.contains(&lease_id) {
                    if let Some(stopped) = session.units.get(&lease_id) {
                        stopped.store(true, Ordering::Relaxed);
                    }
                    cancelled.insert(lease_id);
                } else {
                    continue;
                }
                computing.remove(&lease_id);
                stats.cancelled += 1;
                tracing::debug!(%lease_id, "a unit was called off");
                if !draining {
                    send(&mut ws, &mut stats, WorkerMessage::RequestWork).await?;
                    owed += 1;
                }
            }
            CoordinatorMessage::NoWork { retry_after_ms } => {
                answered(&mut owed)?;
                idle_answers += 1;
                let mut wait = Duration::from_millis(retry_after_ms.into());
                if opts.exit_when_idle {
                    draining |= idle_answers >= IDLE_ANSWERS;
                    wait = wait.min(IDLE_RETRY);
                }
                if !draining {
                    retries += 1;
                    retry_at.get_or_insert_with(|| tokio::time::Instant::now() + wait);
                }
            }
            // Paused, outside working hours or awaiting approval: work requests get
            // `no_work` meanwhile, which already paces the worker. The power cap applies
            // from the next unit on.
            CoordinatorMessage::Control { control, max_power } => {
                network_power = max_power;
                progress.network_power.store(max_power, Ordering::Relaxed);
                let removed = control == DeviceControl::Removed;
                if let Ok(mut c) = progress.control.lock() {
                    *c = Some(control);
                }
                if removed {
                    break;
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
            // Only right after hello, answered above.
            CoordinatorMessage::Challenge { .. } => bail!("an unexpected challenge"),
        }
    }
    let _ = ws.close(None).await;
    Ok(stats)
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
