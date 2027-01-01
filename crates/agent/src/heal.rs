//! Self-healing (spec 0034): the agent checks itself, repairs what a fixed rule
//! recognises, asks a model about the rest (its own, else another device's through the
//! coordinator), and checks again. Every action is one of protocol's fixed list and
//! touches only the agent's own state, processes and settings for this run.

use crate::Agent;
use protocol::heal::{self, Action, Advice, By, Check, Incident, Report};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use worker_core::{Progress, heal::HealDesk};

/// GPU failures within [`GPU_WINDOW`] that turn the GPU off.
pub const GPU_FAILURES: usize = 3;
pub const GPU_WINDOW: Duration = Duration::from_secs(600);
/// Free space the agent wants where it keeps its state.
pub const MIN_FREE: u64 = 1 << 30;
/// Without a connection this long, while allowed to compute, is a fault.
pub const OFFLINE_FOR: Duration = Duration::from_secs(180);
/// A check that did not heal is not tried again for this long.
pub const COOLDOWN: Duration = Duration::from_secs(600);
/// How long another device's model may take.
pub const PEER_WAIT: Duration = Duration::from_secs(150);
/// Incidents kept in the ledger.
const LEDGER_MAX: usize = 100;
/// Starts of a version that each ended within this long count as failed.
pub const FAILED_START: u64 = 120;
/// Failed starts in a row of the newest version that roll it back.
pub const FAILED_STARTS: usize = 3;

/// The GPU's recent failures; three within ten minutes and the healer turns it off.
pub struct GpuFaults {
    recent: Mutex<VecDeque<(Instant, String)>>,
    off: AtomicBool,
    /// Fault injection for tests and demonstrations: this many GPU units fail first
    /// (`SWARM_CHAOS_GPU_FAILS`).
    chaos: std::sync::atomic::AtomicU32,
}

impl Default for GpuFaults {
    fn default() -> Self {
        let chaos = std::env::var("SWARM_CHAOS_GPU_FAILS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        if chaos > 0 {
            tracing::warn!(
                chaos,
                "SWARM_CHAOS_GPU_FAILS: the first GPU units fail on purpose"
            );
        }
        Self {
            recent: Mutex::default(),
            off: AtomicBool::new(false),
            chaos: chaos.into(),
        }
    }
}

impl GpuFaults {
    /// Whether this GPU unit is to fail on purpose (`SWARM_CHAOS_GPU_FAILS`).
    pub fn chaos(&self) -> bool {
        self.chaos
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub fn note(&self, error: String) {
        let mut r = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        r.push_back((Instant::now(), error));
        while r.len() > 20 {
            r.pop_front();
        }
    }

    /// Failures within [`GPU_WINDOW`], and the latest one's error.
    pub fn recent(&self) -> (usize, Option<String>) {
        let mut r = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        while r.front().is_some_and(|(t, _)| t.elapsed() > GPU_WINDOW) {
            r.pop_front();
        }
        (r.len(), r.back().map(|(_, e)| e.clone()))
    }

    pub fn is_off(&self) -> bool {
        self.off.load(Ordering::SeqCst)
    }

    pub fn turn_off(&self) {
        self.off.store(true, Ordering::SeqCst);
        self.recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

/// What the agent's loop tells the healer about the connection and the Python sandbox.
#[derive(Default)]
pub struct Signals {
    /// Since when the agent has had no connection while allowed to compute.
    pub offline_since: Mutex<Option<Instant>>,
    /// The latest connection error.
    pub connection_error: Mutex<Option<String>>,
    /// Why the Python sandbox did not load, if it did not.
    pub python_error: Mutex<Option<String>>,
    /// Connect again now.
    pub reconnect: tokio::sync::Notify,
    /// Healed, the computer can do again what the network was told it cannot: a new
    /// connection says so.
    pub able_again: tokio::sync::Notify,
}

fn get<T: Clone>(m: &Mutex<T>) -> T {
    m.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set<T>(m: &Mutex<T>, v: T) {
    *m.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

/// A fault a check found.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub check: Check,
    pub symptom: String,
    /// The relevant log lines.
    pub log: String,
}

/// Markers of a model that does not fit in memory, in llama-server's log.
const OUT_OF_MEMORY: [&str; 8] = [
    "out of memory",
    "failed to allocate",
    "cudamalloc failed",
    "erroroutofdevicememory",
    "erroroutofhostmemory",
    "unable to allocate",
    "insufficient memory",
    "not enough memory",
];

/// The fixed rule for a fault, if one recognises it.
pub fn rule(fault: &Fault) -> Option<Action> {
    match fault.check {
        Check::Gpu => Some(Action::GpuOff),
        Check::Model => {
            let text = format!("{}\n{}", fault.symptom, fault.log).to_lowercase();
            if text.contains(crate::child::RESTART) {
                // The last llama-server hangs in the graphics driver: only a person helps.
                None
            } else if OUT_OF_MEMORY.iter().any(|m| text.contains(m)) {
                Some(Action::ModelLessMemory)
            } else if text.contains("no such file") || text.contains("not found") {
                // llama-server itself is missing: restarting will not help.
                None
            } else {
                Some(Action::ModelRestart)
            }
        }
        Check::Python => Some(Action::PythonRefetch),
        Check::Disk => Some(Action::FreeSpace),
        Check::Connection => {
            let text = fault.symptom.to_lowercase();
            // A certificate "not yet valid" or "expired" is usually this computer's clock:
            // reconnecting will not help, a person must set the clock.
            if text.contains("certificate")
                && (text.contains("expired") || text.contains("not yet valid"))
            {
                None
            } else {
                Some(Action::Reconnect)
            }
        }
        Check::Update => Some(Action::RollBack),
    }
}

/// The incidents this computer had, newest last, kept in `heal.json`; each says whether
/// it reached the coordinator.
pub struct Ledger {
    path: PathBuf,
    items: Mutex<Vec<Entry>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    incident: Incident,
    #[serde(default)]
    reported: bool,
}

impl Ledger {
    pub fn open(state: &Path) -> Self {
        let path = state.join("heal.json");
        let items = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            path,
            items: Mutex::new(items),
        }
    }

    pub fn add(&self, incident: Incident) {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.push(Entry {
            incident,
            reported: false,
        });
        let over = items.len().saturating_sub(LEDGER_MAX);
        items.drain(..over);
        self.save(&items);
    }

    /// Newest first.
    pub fn recent(&self) -> Vec<Incident> {
        let items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.iter().rev().map(|e| e.incident.clone()).collect()
    }

    /// The incidents not yet reported, marked as reported.
    fn take_unreported(&self) -> Vec<Incident> {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        let out: Vec<Incident> = items
            .iter_mut()
            .filter(|e| !e.reported)
            .map(|e| {
                e.reported = true;
                e.incident.clone()
            })
            .collect();
        if !out.is_empty() {
            self.save(&items);
        }
        out
    }

    fn save(&self, items: &[Entry]) {
        if let Ok(bytes) = serde_json::to_vec(items) {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }
}

/// Free bytes on the disk that holds `dir`, if the system says.
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = plain(dir.canonicalize().ok()?);
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

/// A path without Windows' verbatim prefix (`\\?\C:\…`, what `canonicalize` gives there),
/// which no disk's mount point (`C:\`) begins with.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

/// Self-healing's `free_space`: the agent's own leftovers in `state`. Bytes freed.
pub fn free_own_space(state: &Path) -> u64 {
    let mut freed = 0;
    let mut remove = |p: &Path| {
        if let Ok(m) = std::fs::metadata(p)
            && m.is_file()
            && std::fs::remove_file(p).is_ok()
        {
            freed += m.len();
        }
    };
    // Logs over 10 MB.
    if let Ok(entries) = std::fs::read_dir(state) {
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let big = e.metadata().is_ok_and(|m| m.len() > 10 << 20);
            if (name.ends_with(".log") && big)
                || name.ends_with(".part")
                || name.ends_with(".tmp")
                || name.ends_with(".download")
            {
                remove(&p);
            }
        }
    }
    // Updates staged and not installed, and a version rolled back.
    for dir in [state.join("staged"), state.join("bin")] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if dir.ends_with("staged") || name.ends_with(".bad") || name.ends_with(".bad.exe") {
                    remove(&e.path());
                }
            }
        }
    }
    freed
}

/// The last `max` characters of a file.
fn tail_of(path: &Path, max: usize) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let from = bytes.len().saturating_sub(max * 4);
    heal::tail(&String::from_utf8_lossy(&bytes[from..]), max)
}

/// The healer: checks every `every`, heals, records.
pub struct Healer {
    pub engine: Arc<Agent>,
    pub state: PathBuf,
    pub signals: Arc<Signals>,
    pub progress: Arc<Progress>,
    pub desk: Option<Arc<HealDesk>>,
    pub ledger: Arc<Ledger>,
    /// Whether the rules hold the agent back now: no connection is expected then.
    pub held: tokio::sync::watch::Receiver<bool>,
    /// Fetches the Python runtime again: (coordinator URL, CA), unless Python is off.
    pub python: Option<(String, Option<Vec<u8>>)>,
    pub gpu: Option<String>,
    pub min_free: u64,
    pub offline_for: Duration,
    tried_at: HashMap<Check, Instant>,
}

impl Healer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: Arc<Agent>,
        state: PathBuf,
        signals: Arc<Signals>,
        progress: Arc<Progress>,
        desk: Option<Arc<HealDesk>>,
        ledger: Arc<Ledger>,
        held: tokio::sync::watch::Receiver<bool>,
        python: Option<(String, Option<Vec<u8>>)>,
        gpu: Option<String>,
    ) -> Self {
        Self {
            engine,
            state,
            signals,
            progress,
            desk,
            ledger,
            held,
            python,
            gpu,
            min_free: MIN_FREE,
            offline_for: OFFLINE_FOR,
            tried_at: HashMap::new(),
        }
    }

    /// Checks every `every` until the agent stops.
    pub async fn run(mut self, every: Duration) {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            self.report_pending();
            self.round().await;
        }
    }

    /// One look at every check; the incidents it produced.
    pub async fn round(&mut self) -> Vec<Incident> {
        let mut out = Vec::new();
        for check in Check::ALL {
            if self
                .tried_at
                .get(&check)
                .is_some_and(|t| t.elapsed() < COOLDOWN)
            {
                continue;
            }
            if let Some(fault) = self.probe(check).await {
                let incident = self.heal(fault).await;
                if !incident.healed {
                    self.tried_at.insert(check, Instant::now());
                }
                out.push(incident);
            }
        }
        out
    }

    fn report_pending(&self) {
        if let Some(desk) = &self.desk
            && desk.is_open()
        {
            for i in self.ledger.take_unreported() {
                desk.record(i);
            }
        }
    }

    /// The fault a check finds now, if any.
    pub async fn probe(&self, check: Check) -> Option<Fault> {
        let fault = |symptom: String, log: String| {
            Some(Fault {
                check,
                symptom,
                log,
            })
        };
        match check {
            Check::Gpu => {
                if self.engine.gpu_faults.is_off() {
                    return None;
                }
                let (n, last) = self.engine.gpu_faults.recent();
                (n >= GPU_FAILURES).then(|| Fault {
                    check,
                    symptom: format!("{n} GPU failures in {} minutes", GPU_WINDOW.as_secs() / 60),
                    log: last.unwrap_or_default(),
                })
            }
            Check::Model => {
                let writer = self.engine.writer.get()?;
                let error = writer.last_error()?;
                fault(error, tail_of(writer.log(), heal::MAX_LOG_CHARS))
            }
            Check::Python => {
                self.python.as_ref()?;
                if self.engine.python.get().is_some() {
                    return None;
                }
                let error = get(&self.signals.python_error)?;
                fault(error, String::new())
            }
            Check::Disk => {
                let state = self.state.clone();
                let free = tokio::task::spawn_blocking(move || free_space(&state))
                    .await
                    .ok()
                    .flatten()?;
                (free < self.min_free).then(|| Fault {
                    check,
                    symptom: format!("{} MiB free where the agent keeps its state", free >> 20),
                    log: String::new(),
                })
            }
            Check::Connection => {
                if *self.held.borrow() || self.progress.connected.load(Ordering::Relaxed) {
                    return None;
                }
                let since = get(&self.signals.offline_since)?;
                if since.elapsed() < self.offline_for {
                    return None;
                }
                let error =
                    get(&self.signals.connection_error).unwrap_or_else(|| "no connection".into());
                fault(
                    format!(
                        "no connection for {} minutes: {error}",
                        since.elapsed().as_secs() / 60
                    ),
                    String::new(),
                )
            }
            // Checked at start (`roll_back_if_failing`).
            Check::Update => None,
        }
    }

    /// Heals `fault`: the fixed rule, then a model's advice, each checked afterwards.
    pub async fn heal(&self, fault: Fault) -> Incident {
        let started = Instant::now();
        tracing::warn!(check = fault.check.as_str(), symptom = %fault.symptom, "self-healing: a fault");
        let mut incident = Incident {
            id: heal::new_incident_id(),
            at: unix_ms(),
            check: fault.check,
            symptom: heal::cut(&heal::redact(&fault.symptom), heal::MAX_TEXT_CHARS),
            actions: Vec::new(),
            by: By::Nobody,
            cause: None,
            explanation: None,
            healed: false,
            seconds: 0,
        };
        if let Some(action) = rule(&fault) {
            incident.actions.push(action);
            incident.by = By::Rule;
            self.apply(action).await;
            incident.healed = self.verify(fault.check).await;
            // Less memory is a ladder: half the context again, then no layers on the GPU,
            // until the model loads or there is nothing left to lower.
            while action == Action::ModelLessMemory
                && !incident.healed
                && self.engine.writer.get().is_some_and(|w| {
                    w.last_error().is_some_and(|e| {
                        let text = format!("{e}\n{}", tail_of(w.log(), heal::MAX_LOG_CHARS))
                            .to_lowercase();
                        OUT_OF_MEMORY.iter().any(|m| text.contains(m))
                    })
                })
            {
                let Some(change) = self.engine.writer.get().and_then(|w| w.less_memory()) else {
                    break;
                };
                tracing::info!("the model gets less memory again: {change}");
                incident.healed = self.verify(fault.check).await;
            }
        }
        if !incident.healed {
            let report = Report {
                check: fault.check,
                symptom: fault.symptom.clone(),
                tried: incident.actions.clone(),
                log: fault.log.clone(),
                os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
                version: env!("CARGO_PKG_VERSION").into(),
                gpu: self.gpu.clone(),
            }
            .redacted();
            let advice = match self.ask_local(&report).await {
                Some(a) => Some((By::Local, a)),
                None => self.ask_peer(report).await.map(|a| (By::Peer, a)),
            };
            if let Some((by, advice)) = advice {
                tracing::info!(by = ?by, action = advice.action.as_str(), cause = %advice.cause, "self-healing: a model's advice");
                incident.by = by;
                incident.cause = Some(advice.cause);
                incident.explanation = Some(advice.explanation);
                if advice.action != Action::None && !incident.actions.contains(&advice.action) {
                    incident.actions.push(advice.action);
                    self.apply(advice.action).await;
                    incident.healed = self.verify(fault.check).await;
                } else if advice.action == Action::None {
                    incident.actions.push(Action::None);
                }
            }
        }
        incident.seconds = started.elapsed().as_secs() as u32;
        tracing::info!(check = fault.check.as_str(), healed = incident.healed, by = ?incident.by, seconds = incident.seconds, "self-healing: done");
        self.ledger.add(incident.clone());
        if incident.healed && matches!(fault.check, Check::Model | Check::Python) {
            // The new connection reports the incident: this one is about to end.
            self.signals.able_again.notify_one();
        } else {
            self.report_pending();
        }
        incident
    }

    /// The model on this computer, when it has one that works and the fault is not the
    /// model's own.
    async fn ask_local(&self, report: &Report) -> Option<Advice> {
        if report.check == Check::Model {
            return None;
        }
        let writer = self.engine.writer.get()?.clone();
        if writer.last_error().is_some() {
            return None;
        }
        let request = heal::prompt(&writer.model.model.id, report);
        let check = report.check;
        let answer = tokio::task::spawn_blocking(move || {
            writer.start(&|| false)?;
            writer.answer(&request, None, &|| false)
        })
        .await
        .ok()?;
        match answer
            .map_err(|e| format!("{e:#}"))
            .and_then(|a| heal::parse_advice(&a, check))
        {
            Ok(a) => Some(a),
            Err(e) => {
                tracing::info!("the local model gave no usable advice: {e}");
                None
            }
        }
    }

    /// Another device's model, through the coordinator.
    async fn ask_peer(&self, report: Report) -> Option<Advice> {
        let desk = self.desk.as_ref()?;
        if !report.fits() {
            return None;
        }
        // The connection may be starting again just then (the agent reconnects to offer
        // what it can newly do): wait for it, and ask again if it ended mid-question.
        for attempt in 1..=3 {
            for _ in 0..30 {
                if desk.is_open() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            match desk.diagnose(report.clone(), PEER_WAIT).await {
                Ok(a) => return Some(a),
                Err(e) if e.contains("connection ended") && attempt < 3 => {
                    tracing::info!("the connection ended while asking the network; asking again");
                }
                Err(e) => {
                    tracing::info!("no advice from the network: {e}");
                    return None;
                }
            }
        }
        None
    }

    /// Does `action`; only the agent's own state, processes and settings.
    pub async fn apply(&self, action: Action) {
        tracing::info!(action = action.as_str(), "self-healing: acting");
        match action {
            Action::GpuOff => self.engine.gpu_faults.turn_off(),
            Action::ModelRestart => {
                if let Some(w) = self.engine.writer.get() {
                    w.restart();
                }
            }
            Action::ModelLessMemory => {
                if let Some(w) = self.engine.writer.get()
                    && let Some(change) = w.less_memory()
                {
                    tracing::info!("the model gets less memory: {change}");
                }
            }
            Action::PythonRefetch => {
                if let Some((url, ca)) = self.python.clone() {
                    let state = self.state.clone();
                    let _ = tokio::task::spawn_blocking({
                        let state = state.clone();
                        move || crate::python::remove(&state)
                    })
                    .await;
                    let result =
                        crate::python::prepare(state, url, ca, self.engine.python.clone()).await;
                    set(&self.signals.python_error, result.err());
                }
            }
            Action::FreeSpace => {
                let state = self.state.clone();
                let freed = tokio::task::spawn_blocking(move || free_own_space(&state))
                    .await
                    .unwrap_or(0);
                tracing::info!(mib = freed >> 20, "freed the agent's own leftovers");
            }
            Action::Reconnect => self.signals.reconnect.notify_one(),
            // At start only (`roll_back_if_failing`).
            Action::RollBack | Action::None => {}
        }
    }

    /// Whether the check passes now.
    pub async fn verify(&self, check: Check) -> bool {
        match check {
            Check::Gpu => self.engine.gpu_faults.is_off() || self.engine.gpu_faults.recent().0 == 0,
            Check::Model => {
                let Some(w) = self.engine.writer.get().cloned() else {
                    return true;
                };
                // Loading the model is the only proof; llama-server stops again after two
                // idle minutes.
                tokio::task::spawn_blocking(move || w.start(&|| false).is_ok())
                    .await
                    .unwrap_or(false)
            }
            Check::Python => self.python.is_none() || self.engine.python.get().is_some(),
            Check::Disk => self.probe(Check::Disk).await.is_none(),
            Check::Connection => {
                for _ in 0..60 {
                    if self.progress.connected.load(Ordering::Relaxed) || *self.held.borrow() {
                        return true;
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                false
            }
            Check::Update => true,
        }
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// One start of the agent, in `boots.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Boot {
    pub version: String,
    /// Seconds it has run, updated every half minute.
    pub alive: u64,
}

/// Whether the last starts say `version` fails: [`FAILED_STARTS`] starts in a row of it,
/// each over within [`FAILED_START`] seconds, and an earlier version was seen before them.
pub fn should_roll_back(boots: &[Boot], version: &str) -> bool {
    if boots.len() <= FAILED_STARTS {
        return false;
    }
    let (before, last) = boots.split_at(boots.len() - FAILED_STARTS);
    last.iter()
        .all(|b| b.version == version && b.alive < FAILED_START)
        && before.last().is_some_and(|b| b.version != version)
}

/// Notes this start in `boots.json` and keeps its `alive` current; at start, if this
/// version keeps failing and the installed copy has the previous one beside it, puts that
/// back, remembers not to take this version again, and says so (the caller exits for the
/// service manager to start it).
pub fn boots(state: &Path, version: &str) -> (Vec<Boot>, usize) {
    let path = state.join("boots.json");
    let mut list: Vec<Boot> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    list.push(Boot {
        version: version.into(),
        alive: 0,
    });
    let over = list.len().saturating_sub(10);
    list.drain(..over);
    let _ = std::fs::write(&path, serde_json::to_vec(&list).unwrap_or_default());
    let index = list.len() - 1;
    (list, index)
}

/// Updates this start's `alive` every 30 s.
pub async fn keep_alive_noted(state: PathBuf, index: usize) {
    let path = state.join("boots.json");
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let Some(mut list) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Boot>>(&b).ok())
        else {
            continue;
        };
        if let Some(b) = list.get_mut(index) {
            b.alive = started.elapsed().as_secs();
            let _ = std::fs::write(&path, serde_json::to_vec(&list).unwrap_or_default());
        }
        if started.elapsed().as_secs() > FAILED_START * 2 {
            return;
        }
    }
}

/// The previous version kept beside `exe` by an update.
pub fn previous(exe: &Path) -> PathBuf {
    exe.with_extension(if cfg!(windows) { "old.exe" } else { "old" })
}

/// Self-healing's `roll_back`: `exe` becomes `.bad`, its `.old` becomes `exe`, and the
/// version is not taken again (`update-skip`). The running program survives the renames.
pub fn roll_back(state: &Path, exe: &Path, version: &str) -> std::io::Result<()> {
    let old = previous(exe);
    if !old.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no previous version kept",
        ));
    }
    let bad = exe.with_extension(if cfg!(windows) { "bad.exe" } else { "bad" });
    let _ = std::fs::remove_file(&bad);
    std::fs::rename(exe, &bad)?;
    std::fs::rename(&old, exe)?;
    std::fs::write(state.join("update-skip"), version)?;
    // The previous version starts with a clean record.
    let _ = std::fs::remove_file(state.join("boots.json"));
    Ok(())
}

/// The version an earlier rollback refused, if any.
pub fn skipped_version(state: &Path) -> Option<String> {
    std::fs::read_to_string(state.join("update-skip"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// The incident of a rollback, for the ledger.
pub fn rollback_incident(version: &str) -> Incident {
    Incident {
        id: heal::new_incident_id(),
        at: unix_ms(),
        check: Check::Update,
        symptom: format!(
            "version {version} ended within {FAILED_START} s at each of its last {FAILED_STARTS} starts"
        ),
        actions: vec![Action::RollBack],
        by: By::Rule,
        cause: None,
        explanation: None,
        healed: true,
        seconds: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(check: Check, symptom: &str, log: &str) -> Fault {
        Fault {
            check,
            symptom: symptom.into(),
            log: log.into(),
        }
    }

    fn tempdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("swarm-heal-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rules_recognise_their_faults() {
        assert_eq!(
            rule(&fault(Check::Gpu, "3 GPU failures", "")),
            Some(Action::GpuOff)
        );
        assert_eq!(
            rule(&fault(
                Check::Model,
                "llama-server ended (exit status: 1) while loading the model",
                "ggml_vulkan: Device memory allocation of size 8589934592 failed.\nErrorOutOfDeviceMemory"
            )),
            Some(Action::ModelLessMemory)
        );
        assert_eq!(
            rule(&fault(
                Check::Model,
                "llama-server ended (signal: 9)",
                "loading tensors"
            )),
            Some(Action::ModelRestart)
        );
        assert_eq!(
            rule(&fault(
                Check::Model,
                "starting llama-server: No such file or directory",
                ""
            )),
            None
        );
        assert_eq!(
            rule(&fault(
                Check::Model,
                "the last model server (process 7) cannot be stopped: the graphics driver does not answer; restart the computer",
                "ggml_vulkan: ErrorOutOfDeviceMemory"
            )),
            None
        );
        assert_eq!(
            rule(&fault(Check::Python, "SHA-256 differs", "")),
            Some(Action::PythonRefetch)
        );
        assert_eq!(
            rule(&fault(Check::Disk, "200 MiB free", "")),
            Some(Action::FreeSpace)
        );
        assert_eq!(
            rule(&fault(Check::Connection, "connection refused", "")),
            Some(Action::Reconnect)
        );
        assert_eq!(
            rule(&fault(
                Check::Connection,
                "invalid peer certificate: certificate expired",
                ""
            )),
            None,
            "the clock: for a model to explain"
        );
    }

    #[test]
    fn every_rule_is_on_the_checks_list() {
        for check in Check::ALL {
            for (s, l) in [
                ("x", ""),
                ("out of memory", ""),
                ("certificate expired", ""),
            ] {
                if let Some(a) = rule(&fault(check, s, l)) {
                    assert!(a.allowed_for(check), "{a:?} for {check:?}");
                }
            }
        }
    }

    #[test]
    fn windows_verbatim_paths_lose_their_prefix() {
        assert_eq!(
            plain(PathBuf::from(r"\\?\C:\Users\x")),
            PathBuf::from(r"C:\Users\x")
        );
        assert_eq!(plain(PathBuf::from("/home/x")), PathBuf::from("/home/x"));
        let unc = PathBuf::from(r"\\?\UNC\server\share");
        assert_eq!(plain(unc.clone()), unc);
    }

    #[test]
    fn the_disk_that_holds_the_state_is_found() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|f| f > 0));
    }

    #[test]
    fn three_gpu_failures_turn_it_off() {
        let g = GpuFaults::default();
        g.note("a".into());
        g.note("b".into());
        assert_eq!(g.recent(), (2, Some("b".into())));
        g.note("c".into());
        assert_eq!(g.recent().0, GPU_FAILURES);
        g.turn_off();
        assert!(g.is_off());
        assert_eq!(g.recent().0, 0);
    }

    #[test]
    fn a_version_that_keeps_failing_is_rolled_back() {
        let b = |v: &str, alive| Boot {
            version: v.into(),
            alive,
        };
        let failing = [
            b("0.1.1", 9000),
            b("0.1.2", 5),
            b("0.1.2", 3),
            b("0.1.2", 0),
        ];
        assert!(should_roll_back(&failing, "0.1.2"));
        // One start of it ran long enough.
        assert!(!should_roll_back(
            &[
                b("0.1.1", 9000),
                b("0.1.2", 500),
                b("0.1.2", 3),
                b("0.1.2", 0)
            ],
            "0.1.2"
        ));
        // No earlier version: nothing to go back to.
        assert!(!should_roll_back(
            &[b("0.1.2", 5), b("0.1.2", 3), b("0.1.2", 0)],
            "0.1.2"
        ));
        assert!(!should_roll_back(
            &[b("0.1.2", 1), b("0.1.2", 5), b("0.1.2", 3), b("0.1.2", 0)],
            "0.1.2"
        ));
    }

    #[test]
    fn rolling_back_restores_the_previous_program() {
        let d = tempdir("roll");
        let exe = d.join("swarm-agent");
        std::fs::write(&exe, b"new").unwrap();
        assert!(
            roll_back(&d, &exe, "0.1.2").is_err(),
            "nothing kept to go back to"
        );
        std::fs::write(previous(&exe), b"old").unwrap();
        roll_back(&d, &exe, "0.1.2").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        let bad = exe.with_extension(if cfg!(windows) { "bad.exe" } else { "bad" });
        assert_eq!(std::fs::read(bad).unwrap(), b"new");
        assert_eq!(skipped_version(&d).as_deref(), Some("0.1.2"));
        // Freeing space takes the bad one too.
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::write(d.join("bin").join("swarm-agent.bad"), vec![0u8; 100]).unwrap();
        std::fs::write(d.join("llama-server.log"), vec![b'x'; 11 << 20]).unwrap();
        std::fs::write(d.join("small.log"), b"keep").unwrap();
        std::fs::write(d.join("runtime.zip.part"), vec![0u8; 50]).unwrap();
        assert_eq!(free_own_space(&d), 100 + (11 << 20) + 50);
        assert!(d.join("small.log").exists());
    }

    #[test]
    fn the_ledger_survives_a_restart_and_reports_once() {
        let d = tempdir("ledger");
        let l = Ledger::open(&d);
        l.add(rollback_incident("0.1.2"));
        assert_eq!(l.take_unreported().len(), 1);
        assert!(l.take_unreported().is_empty());
        l.add(rollback_incident("0.1.3"));
        let again = Ledger::open(&d);
        assert_eq!(again.recent().len(), 2);
        assert_eq!(again.take_unreported().len(), 1);
    }

    fn healer(d: &Path) -> Healer {
        let (_tx, rx) = tokio::sync::watch::channel(false);
        Healer::new(
            Arc::new(Agent::new(None)),
            d.to_path_buf(),
            Arc::default(),
            Arc::default(),
            None,
            Arc::new(Ledger::open(d)),
            rx,
            None,
            None,
        )
    }

    #[tokio::test]
    async fn gpu_failures_are_healed_by_the_rule() {
        let d = tempdir("gpu");
        let mut h = healer(&d);
        for _ in 0..GPU_FAILURES {
            h.engine.gpu_faults.note("wgpu: device lost".into());
        }
        let incidents = h.round().await;
        assert_eq!(incidents.len(), 1);
        let i = &incidents[0];
        assert_eq!((i.check, i.by, i.healed), (Check::Gpu, By::Rule, true));
        assert_eq!(i.actions, vec![Action::GpuOff]);
        assert!(h.engine.gpu_faults.is_off());
        assert!(h.round().await.is_empty(), "healed: nothing more to do");
        assert_eq!(h.ledger.recent().len(), 1);
    }

    #[tokio::test]
    async fn a_fault_nothing_heals_is_recorded_and_left_alone_for_a_while() {
        let d = tempdir("disk");
        let mut h = healer(&d);
        // No disk has this much free.
        h.min_free = u64::MAX;
        let incidents = h.round().await;
        let i = incidents
            .iter()
            .find(|i| i.check == Check::Disk)
            .expect("a disk fault");
        assert!(!i.healed);
        assert_eq!(i.actions, vec![Action::FreeSpace]);
        assert_eq!(i.by, By::Rule, "the rule tried; no model to ask");
        assert!(
            !h.round().await.iter().any(|i| i.check == Check::Disk),
            "not tried again within the cooldown"
        );
    }

    #[tokio::test]
    async fn a_healed_model_is_offered_to_the_network_again() {
        let d = tempdir("able");
        let h = healer(&d);
        let told = |h: &Healer| {
            let signals = h.signals.clone();
            async move {
                tokio::time::timeout(Duration::from_millis(50), signals.able_again.notified())
                    .await
                    .is_ok()
            }
        };
        let fault = |check| Fault {
            check,
            symptom: "llama-server ended (exit status: 1) while loading the model".into(),
            log: "ggml_vulkan: ErrorOutOfDeviceMemory".into(),
        };
        // No model here, so nothing is left to fail: the fault counts as healed.
        assert!(h.heal(fault(Check::Model)).await.healed);
        assert!(told(&h).await, "the old connection still says it cannot");
        assert!(h.heal(fault(Check::Disk)).await.healed);
        assert!(!told(&h).await, "nothing new to offer: the work goes on");
    }

    #[tokio::test]
    async fn a_long_offline_spell_reconnects() {
        let d = tempdir("offline");
        let mut h = healer(&d);
        h.offline_for = Duration::from_millis(10);
        *h.signals.offline_since.lock().unwrap() = Some(Instant::now());
        *h.signals.connection_error.lock().unwrap() = Some("connection refused".into());
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The main loop, told to reconnect, connects.
        let (signals, progress) = (h.signals.clone(), h.progress.clone());
        tokio::spawn(async move {
            signals.reconnect.notified().await;
            progress.connected.store(true, Ordering::Relaxed);
        });
        let fault = h.probe(Check::Connection).await.expect("offline");
        assert!(fault.symptom.contains("connection refused"));
        let i = h.heal(fault).await;
        assert!(i.healed);
        assert_eq!(i.actions, vec![Action::Reconnect]);
    }
}
