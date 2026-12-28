use crate::{
    db::{Ban, Released},
    render::Renders,
};
use protocol::{
    DashboardEvent, JobProgress, JobProgressSummary, NetworkSummary, WorkerProgress, WorkerSummary,
};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, atomic::AtomicUsize},
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, mpsc, watch};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Config {
    /// How long a worker may hold a unit without a heartbeat.
    pub lease_ttl: Duration,
    /// Heartbeats never extend a lease beyond this age, so a worker that stays
    /// connected but never finishes cannot hold a unit forever (spec 0002).
    pub max_lease_duration: Duration,
    /// A unit whose leases ended this many times without a result fails its job, unless a
    /// connected device that could compute it has not tried yet.
    pub max_releases: u32,
    /// How long a unit that keeps coming back waits for those other devices.
    pub give_up_after: Duration,
    /// How often expired leases are returned to the queue.
    pub reap_interval: Duration,
    /// Results from different clients that must agree before a unit counts (spec 0004).
    /// 1 turns verification off: one result decides the unit.
    pub redundancy: u32,
    /// Extra results a disputed unit may ask for before it fails.
    pub max_extra_results: u32,
    /// A unit out this long at least, and three times its job's median unit time, gets a
    /// backup copy on an idle device once the job has nothing pending (spec 0029).
    pub straggler_after: Duration,
    /// Share of work requests answered with an already verified unit.
    pub honeypot_rate: f64,
    /// The same for clients that have not yet earned trust.
    pub new_client_honeypot_rate: f64,
    /// Share of a trusted client's units that are still replicated.
    pub spot_check_rate: f64,
    /// Correct results a client needs before it is trusted.
    pub trust_min_correct: u32,
    /// Trust (Beta posterior mean) a client needs before it is trusted.
    pub trust_threshold: f64,
    /// Incorrect results after which a client with low trust is banned.
    pub ban_min_incorrect: u32,
    /// Trust below which such a client is banned.
    pub ban_trust_below: f64,
    /// Wrong answers to known-answer units after which a client is banned whatever its
    /// trust: colluders can agree with each other, but not with a known answer.
    pub ban_honeypot_failures: u32,
    /// How often workers must send a message (heartbeat or request).
    pub heartbeat_interval: Duration,
    /// Connections silent for this long are considered dead.
    pub idle_timeout: Duration,
    /// Back-off suggested to workers when the queue is empty.
    pub no_work_retry: Duration,
    /// Maximum units a single worker may hold at once. Workers fetch units in advance so
    /// round trips overlap the work; a fast device behind a slow link needs several in
    /// flight to stay busy. A device computing several at once may hold more
    /// ([`protocol::lease_limit`]); this is the floor.
    pub max_leases_per_worker: usize,
    /// How long a sign-in waits for one of the [`crate::auth::SIGN_IN_CHECKS`] password
    /// checks before it is told to try again (spec 0016).
    pub sign_in_wait: Duration,
    /// Password for submitting jobs (`SWARM_SUBMIT_TOKEN`). Anyone may join as a worker,
    /// but on a public address only the organiser starts jobs. Without it, only the
    /// public network's admins do, unless `open_public`. The chaos panel needs it too
    /// (spec 0008).
    pub submit_token: Option<String>,
    /// Without a submit token, lets anyone who does not sign in act as the public
    /// network's admin: start jobs, use the chaos panel, manage its devices
    /// (`SWARM_OPEN_PUBLIC=1`). For a development machine only; a coordinator that
    /// forgets its token stays closed (spec 0016).
    pub open_public: bool,
    /// This coordinator's own worker endpoint, which cheaters added by the chaos panel
    /// connect to like any device. None turns adding cheaters off.
    pub self_url: Option<String>,
    /// The private CA that signed this coordinator's certificate, which those cheaters
    /// trust when it serves TLS (spec 0023).
    pub self_ca: Option<Vec<u8>>,
    /// Platform administrators sign in with a second step before they administer
    /// (spec 0052). `SWARM_ADMIN_SECOND_STEP=off` for development and tests only.
    pub admins_need_second_step: bool,
    /// Session cookies are always `Secure`, not only for pages served over HTTPS: set
    /// when the coordinator serves TLS, as in production (spec 0023).
    pub secure_cookies: bool,
    /// Accepts jobs for, and serves, the catalog's test models (`SWARM_TEST_MODELS=1`):
    /// for browser tests and development only (spec 0017).
    pub test_models: bool,
    /// Where `just models` put the model files (`SWARM_MODELS_DIR`, default `models`).
    pub models_dir: std::path::PathBuf,
    /// The native agent's signed updates (spec 0022, step 7), served at
    /// `/agent/update/` (`SWARM_AGENT_UPDATES`): the manifest, its signature and the
    /// binaries. The agents check the signature; this only serves the files.
    pub agent_updates: Option<std::path::PathBuf>,
    /// Runtimes the agents fetch, served at `/runtimes/` (`SWARM_RUNTIMES`): CPython for
    /// WebAssembly (spec 0025). The agents check each file's pinned SHA-256.
    pub runtimes: Option<std::path::PathBuf>,
    /// The hosts devices reach this coordinator by from outside (`SWARM_PUBLIC_HOSTS`,
    /// comma-separated), which their key proofs may name (spec 0023, L4) besides the
    /// `Host` header: a proxy in front may pass on its own upstream's address instead.
    pub public_hosts: Vec<String>,
    /// What private data is sealed with in the database (`SWARM_DATA_KEY`, spec 0054);
    /// without it, it is stored open.
    pub data_keys: Option<crate::seal::Keys>,
}

impl Config {
    /// Defaults, with `SWARM_REDUNDANCY` from the environment if set (1 for a single
    /// device in development; production keeps 2).
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Some(r) = std::env::var("SWARM_REDUNDANCY")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|r| *r >= 1)
        {
            cfg.redundancy = r;
        }
        cfg.submit_token = std::env::var("SWARM_SUBMIT_TOKEN")
            .ok()
            .filter(|t| !t.is_empty());
        cfg.open_public = std::env::var("SWARM_OPEN_PUBLIC").is_ok_and(|v| v == "1");
        cfg.admins_need_second_step =
            std::env::var("SWARM_ADMIN_SECOND_STEP").as_deref() != Ok("off");
        cfg.test_models = std::env::var("SWARM_TEST_MODELS").is_ok_and(|v| v == "1");
        if let Some(dir) = std::env::var_os("SWARM_MODELS_DIR").filter(|d| !d.is_empty()) {
            cfg.models_dir = dir.into();
        }
        cfg.public_hosts = std::env::var("SWARM_PUBLIC_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(protocol::normal_host)
            .filter(|h| !h.is_empty())
            .collect();
        cfg.agent_updates = std::env::var_os("SWARM_AGENT_UPDATES")
            .filter(|d| !d.is_empty())
            .map(Into::into);
        cfg.data_keys = None;
        cfg.runtimes = std::env::var_os("SWARM_RUNTIMES")
            .filter(|d| !d.is_empty())
            .map(Into::into);
        cfg
    }

    /// Mean of the Beta posterior over a client's correct and incorrect results.
    pub fn trust(correct: i32, incorrect: i32) -> f64 {
        (f64::from(correct) + 1.0) / (f64::from(correct) + f64::from(incorrect) + 2.0)
    }

    // Counts are compared as i64: a `u32` limit above `i32::MAX` must not wrap negative
    // and trust (or ban) everyone.
    pub fn is_trusted(&self, correct: i32, incorrect: i32) -> bool {
        i64::from(correct) >= i64::from(self.trust_min_correct)
            && Self::trust(correct, incorrect) >= self.trust_threshold
    }

    pub fn should_ban(&self, correct: i32, incorrect: i32, honeypot_failures: i32) -> bool {
        i64::from(honeypot_failures) >= i64::from(self.ban_honeypot_failures)
            || (i64::from(incorrect) >= i64::from(self.ban_min_incorrect)
                && Self::trust(correct, incorrect) < self.ban_trust_below)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            lease_ttl: Duration::from_secs(60),
            max_lease_duration: Duration::from_secs(600),
            max_releases: 8,
            give_up_after: Duration::from_secs(600),
            reap_interval: Duration::from_secs(5),
            redundancy: 2,
            max_extra_results: 3,
            straggler_after: Duration::from_secs(10),
            honeypot_rate: 0.05,
            new_client_honeypot_rate: 0.2,
            spot_check_rate: 0.1,
            trust_min_correct: 20,
            trust_threshold: 0.95,
            ban_min_incorrect: 3,
            ban_trust_below: 0.5,
            ban_honeypot_failures: 2,
            heartbeat_interval: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(30),
            no_work_retry: Duration::from_secs(2),
            max_leases_per_worker: protocol::MAX_LEASES_PER_WORKER as usize,
            sign_in_wait: Duration::from_secs(10),
            submit_token: None,
            admins_need_second_step: true,
            open_public: false,
            self_url: None,
            self_ca: None,
            secure_cookies: false,
            test_models: false,
            models_dir: "models".into(),
            agent_updates: None,
            runtimes: None,
            public_hosts: Vec::new(),
            data_keys: Some(crate::seal::Keys::random()),
        }
    }
}

pub type AppState = Arc<State>;

pub struct State {
    pub db: PgPool,
    pub config: Config,
    /// Fan-out of live events to dashboards, tagged with their network.
    pub events: broadcast::Sender<(Uuid, DashboardEvent)>,
    /// Counts the jobs started here: a device with nothing to do waits on it instead of
    /// asking again a while later, so a chat request (spec 0027) is picked up at once.
    pub work_added: watch::Sender<u64>,
    /// Workers connected to this instance. Moves to Redis with multiple instances.
    pub workers: Mutex<HashMap<Uuid, WorkerSummary>>,
    /// Who each connected worker is: its client, network and device.
    links: Mutex<HashMap<Uuid, WorkerLink>>,
    /// Connected workers whose client was banned; each session ends at its next message.
    banned: Mutex<HashSet<Uuid>>,
    /// Workers that left within [`DEPARTED_FOR`], oldest first: a cheater may be outvoted
    /// only after it left, and its ban is still announced.
    departed: Mutex<VecDeque<Departed>>,
    /// Live images of path-tracer jobs.
    pub renders: Renders,
    /// Units decided since dashboards were last told, by network (see
    /// [`State::flush_progress`]).
    progress: Mutex<HashMap<Uuid, Progress>>,
    /// Units decided per device since they were last written to the database.
    device_units: Mutex<HashMap<Uuid, i32>>,
    /// Connections that ended while the database could not be told ([`crate::ws::record_departures`]).
    unrecorded_departures: Mutex<Vec<Uuid>>,
    /// Decided units per network over the last [`RATE_WINDOW`], for join summaries.
    rates: Mutex<HashMap<Uuid, VecDeque<(Instant, u32)>>>,
    /// What a network's devices see of it, computed at most once a second.
    summaries: Mutex<HashMap<Uuid, (Instant, NetworkSummary)>>,
    /// How the chaos panel and the console reach each connected worker's session.
    commands: Mutex<HashMap<Uuid, mpsc::UnboundedSender<SessionCommand>>>,
    /// Cheaters added by the chaos panel that are still running.
    pub chaos_cheaters: AtomicUsize,
    /// Failed sign-ins per email (spec 0010).
    pub logins: crate::auth::LoginLimiter,
    /// Password checks running now, at most [`crate::auth::SIGN_IN_CHECKS`] (spec 0016).
    pub sign_ins: Arc<tokio::sync::Semaphore>,
    /// Each device's recent speed answering chat requests, in tokens per second (spec
    /// 0027): a new conversation goes to the fastest of the free devices.
    chat_speed: Mutex<HashMap<Uuid, f64>>,
    /// Held from choosing a chat request's device until its job exists, so requests
    /// arriving together see each other's choice.
    pub chat_placement: tokio::sync::Mutex<()>,
    /// Streamed chat requests waiting for their unit's pieces (spec 0033), by job.
    partials: Mutex<HashMap<Uuid, tokio::sync::mpsc::UnboundedSender<serde_json::Value>>>,
    /// Diagnoses devices asked for recently (spec 0034).
    pub heal_asks: crate::heal::Asks,
}

#[derive(Debug, Clone, Copy)]
struct WorkerLink {
    client_id: Uuid,
    network_id: Uuid,
    device_id: Uuid,
}

/// What the chaos panel does to a connected worker (spec 0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disruption {
    /// The device is switched off: the connection closes and its units go back at once.
    Kill,
    /// The device loses its signal: nothing more arrives from it or reaches it, and the
    /// coordinator finds out only when the connection has been silent too long.
    CutOff,
}

/// Something a worker's session must act on.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionCommand {
    Disrupt(Disruption),
    /// Its network's rules or its device changed: reload them and tell the device.
    Refresh,
    /// Send this to the device (spec 0034: advice that took a while).
    Send(Box<protocol::CoordinatorMessage>),
    /// Nobody needs this lease's result any more (spec 0029): release it and tell the
    /// device to stop, if it understands `cancel`.
    Cancel(Uuid),
}

/// How often dashboards hear about decided units.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
/// The window over which join summaries measure speed.
pub const RATE_WINDOW: Duration = Duration::from_secs(10);

/// A worker that left, as dashboards last saw it.
struct Departed {
    worker: WorkerSummary,
    client_id: Uuid,
    network_id: Uuid,
    at: Instant,
}

/// How long a worker that left can still be announced as caught: longer than its last
/// results take to be outvoted.
const DEPARTED_FOR: Duration = Duration::from_secs(600);
/// At most this many are remembered, however many come and go within [`DEPARTED_FOR`].
const MAX_DEPARTED: usize = 10_000;

#[derive(Default)]
struct Progress {
    units: u32,
    /// Highest `units_done` seen and `units_total`, by job.
    jobs: HashMap<Uuid, (u32, u32)>,
    workers: HashMap<Uuid, u32>,
}

impl State {
    pub fn new(db: PgPool, config: Config) -> AppState {
        if let Some(keys) = &config.data_keys {
            crate::seal::use_keys(keys.clone());
        }
        let (events, _) = broadcast::channel(1024);
        Arc::new(Self {
            db,
            config,
            events,
            work_added: watch::Sender::new(0),
            workers: Mutex::new(HashMap::new()),
            links: Mutex::new(HashMap::new()),
            banned: Mutex::new(HashSet::new()),
            departed: Mutex::new(VecDeque::new()),
            renders: Renders::default(),
            progress: Mutex::new(HashMap::new()),
            device_units: Mutex::new(HashMap::new()),
            unrecorded_departures: Mutex::new(Vec::new()),
            rates: Mutex::new(HashMap::new()),
            summaries: Mutex::new(HashMap::new()),
            commands: Mutex::new(HashMap::new()),
            chaos_cheaters: AtomicUsize::new(0),
            logins: crate::auth::LoginLimiter::default(),
            sign_ins: Arc::new(tokio::sync::Semaphore::new(crate::auth::SIGN_IN_CHECKS)),
            chat_speed: Mutex::default(),
            partials: Mutex::default(),
            heal_asks: crate::heal::Asks::default(),
            chat_placement: tokio::sync::Mutex::new(()),
        })
    }

    /// Where the session of `worker_id` hears of commands; until it leaves.
    pub fn commands_of(&self, worker_id: Uuid) -> mpsc::UnboundedReceiver<SessionCommand> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.commands.lock().unwrap().insert(worker_id, tx);
        rx
    }

    /// Gives `command` to the session of `worker_id`, if it is still connected here.
    pub fn command(&self, worker_id: Uuid, command: SessionCommand) -> bool {
        let tx = self.commands.lock().unwrap().get(&worker_id).cloned();
        tx.is_some_and(|tx| tx.send(command).is_ok())
    }

    /// Disrupts a connected worker of `network_id`; false if no such worker is
    /// connected here.
    pub fn disrupt(&self, network_id: Uuid, worker_id: Uuid, disruption: Disruption) -> bool {
        if self.network_of(worker_id) != Some(network_id) {
            return false;
        }
        let tx = self.commands.lock().unwrap().get(&worker_id).cloned();
        tx.is_some_and(|tx| tx.send(SessionCommand::Disrupt(disruption)).is_ok())
    }

    /// Tells every connected worker of a network that its rules changed.
    pub fn refresh_network(&self, network_id: Uuid) {
        self.refresh_where(|link| link.network_id == network_id);
    }

    /// Tells a device's connected workers that it changed.
    pub fn refresh_device(&self, device_id: Uuid) {
        self.refresh_where(|link| link.device_id == device_id);
    }

    fn refresh_where(&self, matches: impl Fn(&WorkerLink) -> bool) {
        let workers: Vec<Uuid> = self
            .links
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, link)| matches(link))
            .map(|(id, _)| *id)
            .collect();
        let commands = self.commands.lock().unwrap();
        for id in workers {
            if let Some(tx) = commands.get(&id) {
                let _ = tx.send(SessionCommand::Refresh);
            }
        }
    }

    /// Connected workers of `network_id` that offer `capability` (spec 0027).
    pub fn connected_with(&self, network_id: Uuid, capability: &str) -> Vec<Uuid> {
        self.connected_devices_with(network_id, capability)
            .into_iter()
            .map(|(worker, _)| worker)
            .collect()
    }

    /// The same, with each worker's device.
    pub fn connected_devices_with(&self, network_id: Uuid, capability: &str) -> Vec<(Uuid, Uuid)> {
        let devices: HashMap<Uuid, Uuid> = self
            .links
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, l)| l.network_id == network_id)
            .map(|(id, l)| (*id, l.device_id))
            .collect();
        self.workers
            .lock()
            .unwrap()
            .values()
            .filter(|w| w.device.capabilities.iter().any(|c| c == capability))
            .filter_map(|w| devices.get(&w.id).map(|d| (w.id, *d)))
            .collect()
    }

    /// Notes a device's speed from one chat answer: a moving average, the latest
    /// answer weighing a third.
    pub fn record_chat_speed(&self, device_id: Uuid, tokens_per_second: f64) {
        if tokens_per_second.is_finite() && tokens_per_second > 0.0 {
            let mut speeds = self.chat_speed.lock().unwrap();
            let speed = speeds.entry(device_id).or_insert(tokens_per_second);
            *speed += (tokens_per_second - *speed) / 3.0;
        }
    }

    /// Listens for the pieces of a job's answer (spec 0033) until [`Self::stop_partials`].
    pub fn listen_partials(
        &self,
        job_id: Uuid,
    ) -> tokio::sync::mpsc::UnboundedReceiver<serde_json::Value> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.partials.lock().unwrap().insert(job_id, tx);
        rx
    }

    pub fn stop_partials(&self, job_id: Uuid) {
        self.partials.lock().unwrap().remove(&job_id);
    }

    /// A piece of a job's answer from its device: to the request streaming it, if any.
    pub fn partial(&self, job_id: Uuid, delta: serde_json::Value) {
        if let Some(tx) = self.partials.lock().unwrap().get(&job_id) {
            let _ = tx.send(delta);
        }
    }

    pub fn chat_speed(&self, device_id: Uuid) -> Option<f64> {
        self.chat_speed.lock().unwrap().get(&device_id).copied()
    }

    pub fn network_of(&self, worker_id: Uuid) -> Option<Uuid> {
        self.links
            .lock()
            .unwrap()
            .get(&worker_id)
            .map(|l| l.network_id)
    }

    /// Connected workers of a device; the console shows them as online.
    pub fn online_devices(&self, network_id: Uuid) -> HashSet<Uuid> {
        self.links
            .lock()
            .unwrap()
            .values()
            .filter(|l| l.network_id == network_id)
            .map(|l| l.device_id)
            .collect()
    }

    /// The connected workers of a device.
    pub fn workers_of_device(&self, device_id: Uuid) -> Vec<Uuid> {
        self.links
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, l)| l.device_id == device_id)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Sends an event to a network's dashboards; having none connected is fine. Units
    /// decided before it are announced first, so a dashboard sees events in order.
    /// A job a network runs on the public network is also announced to that network
    /// (spec 0012).
    pub fn publish(&self, network_id: Uuid, event: DashboardEvent) {
        self.flush_progress();
        if let DashboardEvent::JobUpdated { job } = &event
            && job.status == protocol::JobStatus::Queued
        {
            self.work_added.send_modify(|n| *n = n.wrapping_add(1));
        }
        if let DashboardEvent::JobUpdated { job } = &event
            && let Some(owner) = job.owner_network_id
            && owner != network_id
        {
            let _ = self.events.send((owner, event.clone()));
        }
        let _ = self.events.send((network_id, event));
    }

    /// Registers a connected worker and announces it to its network.
    pub fn worker_joined(
        &self,
        worker: WorkerSummary,
        client_id: Uuid,
        network_id: Uuid,
        device_id: Uuid,
    ) {
        self.links.lock().unwrap().insert(
            worker.id,
            WorkerLink {
                client_id,
                network_id,
                device_id,
            },
        );
        self.workers
            .lock()
            .unwrap()
            .insert(worker.id, worker.clone());
        self.summaries.lock().unwrap().remove(&network_id);
        self.publish(network_id, DashboardEvent::WorkerJoined { worker });
    }

    /// Forgets a worker whose connection ended and announces it.
    pub fn worker_left(&self, worker_id: Uuid, units_returned: u32) {
        let worker = self.workers.lock().unwrap().remove(&worker_id);
        let link = self.links.lock().unwrap().remove(&worker_id);
        let banned = self.banned.lock().unwrap().remove(&worker_id);
        self.commands.lock().unwrap().remove(&worker_id);
        if let (Some(worker), Some(link), false) = (worker, &link, banned) {
            let now = Instant::now();
            let mut departed = self.departed.lock().unwrap();
            while departed
                .front()
                .is_some_and(|d| now - d.at > DEPARTED_FOR || departed.len() >= MAX_DEPARTED)
            {
                departed.pop_front();
            }
            departed.push_back(Departed {
                worker,
                client_id: link.client_id,
                network_id: link.network_id,
                at: now,
            });
        }
        if let Some(link) = link {
            self.summaries.lock().unwrap().remove(&link.network_id);
            self.publish(
                link.network_id,
                DashboardEvent::WorkerLeft {
                    worker_id,
                    units_returned,
                },
            );
        }
    }

    /// Marks the connected workers of banned clients, so their sessions end, and
    /// announces each, and each that already left: on the projector, this is the
    /// cheater being caught.
    pub fn clients_banned(&self, bans: &[Ban]) {
        for ban in bans {
            let connected: Vec<(Uuid, Uuid)> = self
                .links
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, link)| link.client_id == ban.client_id)
                .map(|(worker, link)| (*worker, link.network_id))
                .collect();
            let mut caught: Vec<(WorkerSummary, Uuid, bool)> = {
                let workers = self.workers.lock().unwrap();
                let mut banned = self.banned.lock().unwrap();
                connected
                    .into_iter()
                    .filter_map(|(id, network_id)| {
                        banned.insert(id);
                        Some((workers.get(&id)?.clone(), network_id, true))
                    })
                    .collect()
            };
            // Announced once: the departed are forgotten as they are announced.
            self.departed.lock().unwrap().retain(|d| {
                if d.client_id != ban.client_id {
                    return true;
                }
                caught.push((d.worker.clone(), d.network_id, false));
                false
            });
            for (worker, network_id, connected) in caught {
                self.publish(
                    network_id,
                    DashboardEvent::WorkerBanned {
                        worker,
                        connected,
                        wrong_results: ban.wrong_results,
                        units_redone: ban.units_redone,
                    },
                );
            }
        }
    }

    /// Whether the worker's client was banned while it was connected.
    pub fn is_banned(&self, worker_id: Uuid) -> bool {
        self.banned.lock().unwrap().contains(&worker_id)
    }

    /// Records a decided unit of a job in `network_id` for the next
    /// [`DashboardEvent::UnitsCompleted`] of that network.
    pub fn unit_decided(
        &self,
        network_id: Uuid,
        job_id: Uuid,
        worker_id: Uuid,
        units_done: u32,
        units_total: u32,
    ) {
        {
            let mut all = self.progress.lock().unwrap();
            let p = all.entry(network_id).or_default();
            p.units += 1;
            let job = p.jobs.entry(job_id).or_insert((0, units_total));
            job.0 = job.0.max(units_done);
            *p.workers.entry(worker_id).or_default() += 1;
        }
        let device = self
            .links
            .lock()
            .unwrap()
            .get(&worker_id)
            .map(|l| l.device_id);
        if let Some(device) = device {
            *self.device_units.lock().unwrap().entry(device).or_default() += 1;
        }
    }

    /// Announces the units decided since the last call, if any, to each network's
    /// dashboards. Runs every [`PROGRESS_INTERVAL`]: one event per batch instead of one
    /// per unit, which with a thousand devices would be more than a browser can draw.
    pub fn flush_progress(&self) {
        let all = std::mem::take(&mut *self.progress.lock().unwrap());
        if all.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut rates = self.rates.lock().unwrap();
        for (network_id, p) in all {
            if p.units == 0 {
                continue;
            }
            let window = rates.entry(network_id).or_default();
            window.push_back((now, p.units));
            // Only the last RATE_WINDOW is ever read; trimmed here too, not only when a
            // join summary asks: otherwise a network nobody watches grows four entries a
            // second for as long as the coordinator runs.
            while window
                .front()
                .is_some_and(|(at, _)| now.duration_since(*at) > RATE_WINDOW)
            {
                window.pop_front();
            }
            let _ = self.events.send((
                network_id,
                DashboardEvent::UnitsCompleted {
                    units: p.units,
                    jobs: p
                        .jobs
                        .into_iter()
                        .map(|(job_id, (units_done, units_total))| JobProgress {
                            job_id,
                            units_done,
                            units_total,
                        })
                        .collect(),
                    workers: p
                        .workers
                        .into_iter()
                        .map(|(worker_id, units)| WorkerProgress { worker_id, units })
                        .collect(),
                },
            ));
        }
    }

    /// Takes the per-device unit counts gathered since the last call.
    pub fn take_device_units(&self) -> Vec<(Uuid, i32)> {
        std::mem::take(&mut *self.device_units.lock().unwrap())
            .into_iter()
            .collect()
    }

    /// Gives back counts the database did not take, for the next time.
    pub fn return_device_units(&self, counts: Vec<(Uuid, i32)>) {
        let mut units = self.device_units.lock().unwrap();
        for (device, count) in counts {
            *units.entry(device).or_default() += count;
        }
    }

    pub fn departed_unrecorded(&self, worker_id: Uuid) {
        self.unrecorded_departures.lock().unwrap().push(worker_id);
    }

    pub fn take_unrecorded_departures(&self) -> Vec<Uuid> {
        std::mem::take(&mut *self.unrecorded_departures.lock().unwrap())
    }

    /// Announces jobs that failed because a released unit was released too often.
    pub fn publish_released(&self, released: Released) {
        for job in released.failed_jobs {
            tracing::warn!(job_id = %job.id, error = job.error.as_deref().unwrap_or(""), "job failed");
            self.publish(job.network_id, DashboardEvent::JobUpdated { job });
        }
    }

    /// A network's connected workers, oldest first.
    pub fn worker_snapshot(&self, network_id: Uuid) -> Vec<WorkerSummary> {
        let links = self.links.lock().unwrap();
        let mut workers: Vec<_> = self
            .workers
            .lock()
            .unwrap()
            .values()
            .filter(|w| links.get(&w.id).is_some_and(|l| l.network_id == network_id))
            .cloned()
            .collect();
        workers.sort_by_key(|w| w.connected_at);
        workers
    }

    /// Decided units per second in a network over the last [`RATE_WINDOW`].
    fn units_per_second(&self, network_id: Uuid) -> f64 {
        let mut rates = self.rates.lock().unwrap();
        let Some(window) = rates.get_mut(&network_id) else {
            return 0.0;
        };
        while window
            .front()
            .is_some_and(|(at, _)| at.elapsed() > RATE_WINDOW)
        {
            window.pop_front();
        }
        let units: u32 = window.iter().map(|(_, n)| n).sum();
        f64::from(units) / RATE_WINDOW.as_secs_f64()
    }

    /// What a network's devices see of it: computed at most once a second however
    /// many devices ask.
    pub async fn network_summary(
        &self,
        network_id: Uuid,
        name: &str,
    ) -> Result<NetworkSummary, sqlx::Error> {
        if let Some((at, summary)) = self.summaries.lock().unwrap().get(&network_id)
            && at.elapsed() < Duration::from_secs(1)
        {
            return Ok(summary.clone());
        }
        let job: Option<(String, i32, i32)> = sqlx::query_as(
            "SELECT template, units_done, units_total FROM jobs
             WHERE network_id = $1 AND status IN ('queued', 'running')
             ORDER BY created_at LIMIT 1",
        )
        .bind(network_id)
        .fetch_optional(&self.db)
        .await?;
        let (mut gpu, mut cpu, mut server) = (0, 0, 0);
        for w in self.worker_snapshot(network_id) {
            match w.device.backend {
                protocol::Backend::Webgpu => gpu += 1,
                protocol::Backend::Wasm => cpu += 1,
                protocol::Backend::Native => server += 1,
            }
        }
        let summary = NetworkSummary {
            name: name.to_owned(),
            devices_gpu: gpu,
            devices_cpu: cpu,
            devices_server: server,
            units_per_second: self.units_per_second(network_id),
            job: job.map(|(template, units_done, units_total)| JobProgressSummary {
                template,
                units_done: units_done as u32,
                units_total: units_total as u32,
            }),
        };
        self.summaries
            .lock()
            .unwrap()
            .insert(network_id, (Instant::now(), summary.clone()));
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Backend, DeviceInfo};

    fn state() -> AppState {
        let db = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
        State::new(db, Config::default())
    }

    fn join(state: &State, client_id: Uuid, network_id: Uuid) -> Uuid {
        let worker = WorkerSummary {
            id: Uuid::now_v7(),
            device: DeviceInfo {
                backend: Backend::Native,
                vendor: "test".into(),
                architecture: "test".into(),
                max_buffer_size: None,
                capabilities: Vec::new(),
            },
            connected_at: 0,
            units_done: 3,
        };
        let id = worker.id;
        state.worker_joined(worker, client_id, network_id, Uuid::now_v7());
        id
    }

    fn ban(client_id: Uuid) -> Ban {
        Ban {
            client_id,
            wrong_results: 2,
            units_redone: 1,
        }
    }

    /// The bans announced since `events` subscribed: worker, network, still connected.
    fn bans(events: &mut broadcast::Receiver<(Uuid, DashboardEvent)>) -> Vec<(Uuid, Uuid, bool)> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|(network, e)| match e {
                DashboardEvent::WorkerBanned {
                    worker, connected, ..
                } => Some((worker.id, network, connected)),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn a_cheater_outvoted_after_it_left_is_still_announced_once() {
        let state = state();
        let (cheater, honest, network) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let gone = join(&state, cheater, network);
        let other = join(&state, honest, network);
        state.worker_left(gone, 0);
        state.worker_left(other, 0);

        let mut events = state.events.subscribe();
        state.clients_banned(&[ban(cheater)]);
        assert_eq!(bans(&mut events), [(gone, network, false)]);
        // Announced once, and the honest client's worker never.
        state.clients_banned(&[ban(cheater)]);
        assert_eq!(bans(&mut events), []);
        state.clients_banned(&[ban(Uuid::now_v7())]);
        assert_eq!(bans(&mut events), []);
    }

    #[tokio::test]
    async fn a_connected_cheater_is_announced_and_not_again_once_it_leaves() {
        let state = state();
        let (cheater, network) = (Uuid::now_v7(), Uuid::now_v7());
        let gone = join(&state, cheater, network);
        state.worker_left(gone, 0);
        let here = join(&state, cheater, network);

        let mut events = state.events.subscribe();
        state.clients_banned(&[ban(cheater)]);
        let mut seen = bans(&mut events);
        seen.sort();
        let mut expected = vec![(gone, network, false), (here, network, true)];
        expected.sort();
        assert_eq!(seen, expected);
        assert!(state.is_banned(here));

        state.worker_left(here, 0);
        state.clients_banned(&[ban(cheater)]);
        assert_eq!(bans(&mut events), []);
    }

    #[tokio::test]
    async fn the_rate_window_keeps_only_its_window() {
        let state = state();
        let network = Uuid::now_v7();
        let old = Instant::now() - RATE_WINDOW - Duration::from_secs(1);
        state
            .rates
            .lock()
            .unwrap()
            .insert(network, std::iter::repeat_n((old, 3), 1000).collect());
        let (job, worker) = (Uuid::now_v7(), Uuid::now_v7());
        state.unit_decided(network, job, worker, 1, 10);
        state.flush_progress();
        let rates = state.rates.lock().unwrap();
        assert_eq!(
            rates[&network].len(),
            1,
            "the old entries are gone, the new one stays"
        );
    }

    #[tokio::test]
    async fn departed_workers_are_remembered_up_to_a_limit() {
        let state = state();
        let network = Uuid::now_v7();
        let first = Uuid::now_v7();
        let id = join(&state, first, network);
        state.worker_left(id, 0);
        for _ in 0..MAX_DEPARTED {
            let id = join(&state, Uuid::now_v7(), network);
            state.worker_left(id, 0);
        }
        assert_eq!(state.departed.lock().unwrap().len(), MAX_DEPARTED);
        // The oldest made room.
        let mut events = state.events.subscribe();
        state.clients_banned(&[ban(first)]);
        assert_eq!(bans(&mut events), []);
    }
}
