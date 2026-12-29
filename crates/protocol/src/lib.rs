//! Messages exchanged between the coordinator, workers and dashboards.
//!
//! These types are the single source of truth; TypeScript bindings for the
//! browser are generated from them with `ts-rs` (run `cargo test -p protocol`).
//! Timestamps are Unix milliseconds. 64-bit integers are exported as `number`
//! because JSON carries them as plain numbers (all values stay below 2^53).

pub mod api;
pub mod heal;
pub mod templates;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use uuid::Uuid;

/// Bumped on any incompatible change to the worker protocol.
pub const PROTOCOL_VERSION: u32 = 1;

/// Units one connection may hold at once by default; a coordinator closes the
/// connection of a worker that asks for more. Workers size their prefetch to it.
pub const MAX_LEASES_PER_WORKER: u32 = 8;

/// The most units any connection may hold, however many it computes at once.
pub const MAX_LEASES_CEILING: u32 = 96;

/// Units a connection that computes `parallel` at once may hold: half as many again,
/// so each slot has its next unit ready when it finishes; never fewer than `floor` (the
/// coordinator's default, [`MAX_LEASES_PER_WORKER`]) nor more than
/// [`MAX_LEASES_CEILING`]. A device that says nothing computes one at a time.
pub fn lease_limit(floor: u32, parallel: Option<u32>) -> u32 {
    let p = parallel.unwrap_or(1);
    p.saturating_add(p.div_ceil(2))
        .min(MAX_LEASES_CEILING)
        .max(floor)
}

/// How often a computer that steps aside says that it is there (spec 0051).
pub const CHECK_IN_EVERY_S: u32 = 300;

/// What a network's join code is made of: no letters or digits that look alike.
pub const JOIN_CODE_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
pub const JOIN_CODE_LENGTH: usize = 10;

/// The join code in an installer's file name (spec 0051): `Royak-7kq2m9xwpa.msi`, also as
/// browsers rename a second download, `Royak-7kq2m9xwpa (1).msi`.
pub fn code_in_file_name(path: &str) -> Option<&str> {
    let name = path.rsplit(['\\', '/']).next()?;
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .skip(1)
        .find(|part| is_join_code(part))
}

/// What a network's installer is called: [`code_in_file_name`] finds the code in it.
pub fn installer_name(code: &str) -> String {
    format!("Royak-{code}.msi")
}

fn is_join_code(text: &str) -> bool {
    text.len() == JOIN_CODE_LENGTH && text.bytes().all(|b| JOIN_CODE_ALPHABET.contains(&b))
}

/// The code an installer joins with: the one given to it, else the one in its name. One
/// given wrongly is not passed over for the name's.
pub fn installer_code<'a>(path: &'a str, given: &'a str) -> Option<&'a str> {
    let given = given.trim();
    if given.is_empty() {
        code_in_file_name(path)
    } else {
        is_join_code(given).then_some(given)
    }
}

/// What a device signs to prove it holds its key (spec 0023, L4): this context, the host
/// it connected to ([`normal_host`]) and the coordinator's nonce, one per line.
pub fn device_proof_message(host: &str, nonce: &str) -> Vec<u8> {
    format!("swarm-device-proof-v1\n{}\n{nonce}", normal_host(host)).into_bytes()
}

/// A host as both sides compare it: lower case, without the scheme's default port.
pub fn normal_host(host: &str) -> String {
    let h = host.trim().to_ascii_lowercase();
    for default in [":443", ":80"] {
        if let Some(bare) = h.strip_suffix(default) {
            return bare.to_owned();
        }
    }
    h
}

/// The id of a device with this public key (spec 0023, L4): the first 16 bytes of the
/// key's SHA-256 as a version-8 UUID. No one can claim it without the key.
pub fn device_id(public_key: &[u8]) -> Uuid {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(public_key);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    uuid::Builder::from_custom_bytes(bytes).into_uuid()
}

/// Whether `id` is of the [`device_id`] kind, which only its key may use.
pub fn is_key_derived(id: Uuid) -> bool {
    id.get_version_num() == 8
}

/// One hour of a native agent's idle telemetry (spec 0022): what the computer did,
/// counted in minutes the agent sampled. Only counts: no process names, no window
/// titles, no input.
///
/// A minute is **idle** when nobody had used the keyboard or mouse for
/// `idle_after_minutes` and the other programs used under 10 % of the processor;
/// **in use** when someone had. A minute can be neither (no user, but other programs
/// busy), and **computing** overlaps both (the agent had a unit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HourTelemetry {
    /// The hour's start, in Unix seconds: a multiple of 3600.
    #[ts(type = "number")]
    pub hour: i64,
    /// Minutes sampled: the computer was on and the agent running, 1–60.
    pub on: u16,
    pub idle: u16,
    pub in_use: u16,
    pub computing: u16,
    pub on_battery: u16,
    /// The agent's idle threshold, in minutes, for the definition above.
    pub idle_after_minutes: u16,
}

impl HourTelemetry {
    /// Whether the counts can be true of one hour: within it, and none above the
    /// minutes sampled.
    pub fn is_consistent(&self) -> bool {
        self.hour % 3600 == 0
            && (1..=60).contains(&self.on)
            && u32::from(self.idle) + u32::from(self.in_use) <= u32::from(self.on)
            && self.computing <= self.on
            && self.on_battery <= self.on
            && self.idle_after_minutes <= 24 * 60
    }
}

/// Hours of telemetry one message may carry: two weeks.
pub const MAX_TELEMETRY_HOURS: usize = 14 * 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Backend {
    Webgpu,
    Wasm,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeviceInfo {
    pub backend: Backend,
    /// GPU vendor (e.g. "nvidia"), or CPU description for non-GPU backends.
    pub vendor: String,
    pub architecture: String,
    /// The GPU's largest buffer (`maxBufferSize`), so the coordinator gives language-model
    /// units only to devices that can hold the model (spec 0017). None without a GPU.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub max_buffer_size: Option<u64>,
    /// What else the device can run (spec 0025): `python`, the sandbox of the coding
    /// agent's tests. Jobs that need one go only to devices that list it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub capabilities: Vec<String>,
}

/// Identifies the exact code a worker must run for a unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TemplateRef {
    pub id: String,
    pub version: u32,
    /// Hex SHA-256 of the kernel source; workers refuse units whose hash differs.
    pub sha256: String,
}

/// Worker → coordinator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum WorkerMessage {
    Hello {
        protocol_version: u32,
        client_version: String,
        device: DeviceInfo,
        /// The device's id across connections, kept by the client; its reputation is
        /// tracked under it (spec 0004). Without one, every connection starts afresh.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        client_id: Option<Uuid>,
        /// The network joined, from its join link (spec 0010); none joins the public one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        join_code: Option<String>,
        /// Whether the device also runs reviewed community programs on the public network
        /// (spec 0012); absent means yes. Its own network's programs always run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        community: Option<bool>,
        /// Units the device computes at once (a native agent: one per core); absent
        /// means one. The connection may hold more units accordingly ([`lease_limit`]),
        /// as `welcome` says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        parallel: Option<u32>,
        /// The device's public key (spec 0023, L4): P-256, uncompressed, 65 bytes,
        /// base64url without padding. The coordinator then sends `challenge`, and the
        /// device must answer `proof` before anything else.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        key: Option<String>,
        /// The device understands `cancel` (spec 0029); absent (an older one) means no,
        /// and it is never sent one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        cancels: bool,
        /// The computer's name, from an agent installed for a whole computer of a network
        /// (spec 0051): twenty equal computers are told apart by it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        device_name: Option<String>,
        /// The device only says that it is there: somebody uses it, so it will not compute
        /// now (spec 0051). The coordinator notes it, answers `welcome` and closes.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        resting: bool,
    },
    /// The answer to `challenge`: an ECDSA P-256 SHA-256 signature (`r‖s`, 64 bytes,
    /// base64url) over [`device_proof_message`] of the host connected to and the nonce.
    Proof {
        signature: String,
    },
    RequestWork,
    Heartbeat {
        lease_ids: Vec<Uuid>,
    },
    Result {
        lease_id: Uuid,
        output: Value,
        elapsed_ms: u32,
    },
    Failed {
        lease_id: Uuid,
        reason: String,
        /// The device cannot compute this job's units correctly: its answer to the model's
        /// known question was wrong (spec 0017). The unit goes back without being charged a
        /// try, and this connection gets none of the job's units again.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        unfit: bool,
    },
    /// Hourly idle telemetry of a native agent whose network's administrator turned it
    /// on (spec 0022); at most [`MAX_TELEMETRY_HOURS`]. The hour in progress may come
    /// again later with more minutes: the coordinator keeps the latest. Answered with
    /// `telemetry_stored`. Optional: browsers never send it, so the protocol version
    /// stays.
    Telemetry {
        hours: Vec<HourTelemetry>,
    },
    /// A piece of a unit's answer while it is being written (spec 0033): an OpenAI
    /// `delta` (`content`, `reasoning_content`) of a chat unit. Never stored or checked:
    /// `result` still carries the whole answer. Sent only to a coordinator whose
    /// `welcome` has `partials: true`.
    Partial {
        lease_id: Uuid,
        delta: Value,
    },
    /// A report about a fault the agent could not fix by itself (spec 0034), for a model
    /// of the network to diagnose. Answered with `advice` of the same `request_id`. Sent
    /// only to a coordinator whose `welcome` has `heal: true`.
    Diagnose {
        request_id: Uuid,
        report: heal::Report,
    },
    /// A fault and what was done about it (spec 0034), for the network's health view.
    /// Not answered. Sent only to a coordinator whose `welcome` has `heal: true`.
    Incident {
        incident: heal::Incident,
    },
}

/// Coordinator → worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum CoordinatorMessage {
    /// To a device that sent its key: sign this (spec 0023, L4). 32 random bytes,
    /// base64url.
    Challenge {
        nonce: String,
    },
    Welcome {
        worker_id: Uuid,
        heartbeat_interval_ms: u32,
        /// Units this connection may hold at once ([`lease_limit`]); absent (an older
        /// coordinator) means [`MAX_LEASES_PER_WORKER`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        max_leases: Option<u32>,
        /// This coordinator takes `partial` messages (spec 0033); absent (an older one)
        /// means no.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        partials: bool,
        /// This coordinator takes `diagnose` and `incident` messages (spec 0034); absent
        /// (an older one) means no.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        heal: bool,
        /// This computer's number in its network (spec 0071), and the name somebody gave
        /// it: what it is called on the network's pages, for its own screen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        number: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        name: Option<String>,
    },
    Assign {
        lease_id: Uuid,
        unit_id: Uuid,
        template: TemplateRef,
        params: Value,
        #[ts(type = "number")]
        lease_expires_at: i64,
    },
    NoWork {
        retry_after_ms: u32,
    },
    /// Nobody needs this unit's result any more (spec 0029): another copy decided it, or
    /// its job ended. The device stops computing it if it can, sends nothing for it and
    /// asks for the next unit; the lease is already released. Not an answer to a request,
    /// and sent only to a device whose `hello` had `cancels: true`.
    Cancel {
        lease_id: Uuid,
    },
    Ack {
        lease_id: Uuid,
        accepted: bool,
    },
    /// What the network's owner allows this device right now (spec 0010). Sent after
    /// `welcome` and whenever it changes; while not `running`, work requests get
    /// `no_work`. The device never computes above `max_power` percent.
    Control {
        control: DeviceControl,
        max_power: u32,
    },
    /// The telemetry hours received are stored, up to the hour starting at `through`
    /// (Unix seconds); the worker may forget the finished ones.
    TelemetryStored {
        #[ts(type = "number")]
        through: i64,
    },
    /// The answer to `diagnose` (spec 0034): a model's advice, its action already checked
    /// against the check's allowed list, or why there is none.
    Advice {
        request_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        advice: Option<heal::Advice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
    /// Protocol violation; the coordinator closes the connection after sending it.
    Error {
        message: String,
    },
}

/// Whether a device may compute, as its network's owner decided (spec 0010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum DeviceControl {
    Running,
    /// The owner paused this device.
    PausedByOwner,
    /// The owner paused the whole network.
    NetworkPaused,
    /// Outside the network's working hours; `resumes_at` is when the next window opens.
    OutsideHours {
        #[ts(type = "number | null")]
        resumes_at: Option<i64>,
    },
    /// The network admits devices only after approval, which has not happened yet.
    PendingApproval,
    /// The owner removed this device from the network; the connection closes next.
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Failed,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "done" => Self::Done,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct JobSummary {
    pub id: Uuid,
    pub network_id: Uuid,
    pub template: String,
    pub status: JobStatus,
    pub params: Value,
    pub units_total: u32,
    pub units_done: u32,
    pub result: Option<Value>,
    /// Why the job failed, when it did.
    pub error: Option<String>,
    /// Agreeing results each unit needs (spec 0004).
    pub quorum: u32,
    /// The network that submitted it, when it runs on the public network for another
    /// network (spec 0012).
    pub owner_network_id: Option<Uuid>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
    /// Put away by its network (spec 0038): left out of the list of jobs.
    #[serde(default)]
    pub hidden: bool,
    /// It waits for a capability that no connected device of its network has (spec 0062).
    #[serde(default)]
    pub no_device: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkerSummary {
    pub id: Uuid,
    pub device: DeviceInfo,
    #[ts(type = "number")]
    pub connected_at: i64,
    pub units_done: u32,
}

/// A job's progress as of a [`DashboardEvent::UnitsCompleted`] batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobProgress {
    pub job_id: Uuid,
    pub units_done: u32,
    pub units_total: u32,
}

/// Units a worker decided within a [`DashboardEvent::UnitsCompleted`] batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkerProgress {
    pub worker_id: Uuid,
    pub units: u32,
}

/// Coordinator → dashboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum DashboardEvent {
    Snapshot {
        workers: Vec<WorkerSummary>,
        jobs: Vec<JobSummary>,
    },
    WorkerJoined {
        worker: WorkerSummary,
    },
    WorkerLeft {
        worker_id: Uuid,
        /// Units it held that went back to the queue for other devices.
        units_returned: u32,
    },
    /// The worker's client returned wrong results and is blocked (spec 0004). A
    /// connected worker's connection closes next, with a `worker_left`; a cheater may
    /// also be outvoted only after it left.
    WorkerBanned {
        worker: WorkerSummary,
        /// Whether it was still connected.
        connected: bool,
        /// Wrong results it returned, known answers included.
        wrong_results: u32,
        /// Units it had helped decide that are computed again.
        units_redone: u32,
    },
    /// Units decided since the previous event, sent a few times a second rather than
    /// once per unit, so dashboards keep up however many devices take part.
    UnitsCompleted {
        /// Units decided in this batch.
        units: u32,
        jobs: Vec<JobProgress>,
        workers: Vec<WorkerProgress>,
    },
    JobUpdated {
        job: JobSummary,
    },
    /// A job its network put away or deleted (spec 0038).
    JobRemoved {
        job_id: Uuid,
    },
}

/// What a device that joined a network sees of it (spec 0010): enough to show the
/// network at work, nothing about other devices or the jobs' data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NetworkSummary {
    pub name: String,
    pub devices_gpu: u32,
    pub devices_cpu: u32,
    pub devices_server: u32,
    /// Parts (units) decided per second over the last ten seconds.
    pub units_per_second: f64,
    pub job: Option<JobProgressSummary>,
}

/// The job a network is working on, as a device sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobProgressSummary {
    pub template: String,
    pub units_done: u32,
    pub units_total: u32,
}

/// `POST /api/jobs` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreateJob {
    pub template: String,
    pub params: Value,
    /// Agreeing results each unit needs: 1, 2 or 3, in a network other than the public
    /// one (spec 0012). Public jobs use the coordinator's setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub quorum: Option<u32>,
    /// Run an approved program on the public network, for this network.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub public: Option<bool>,
}

/// Where a program stands in review (spec 0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Review {
    /// Runs only in its network.
    Private,
    /// Its network asked for review.
    Pending,
    /// May run on the public network.
    Approved,
    /// May not; the note says why.
    Rejected,
}

impl Review {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "private" => Self::Private,
            "pending" => Self::Pending,
            "approved" => Self::Approved,
            "rejected" => Self::Rejected,
            _ => return None,
        })
    }
}

/// `POST /api/networks/{id}/programs` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct UploadProgram {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Where its source can be read, for review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_url: Option<String>,
    /// The WebAssembly module, base64.
    pub module: String,
}

/// A school a network keeps (spec 0014), without its data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SchoolSummary {
    pub id: Uuid,
    pub name: String,
    /// Grows with every save.
    pub version: u32,
    pub classes: u32,
    pub teachers: u32,
    /// Lesson hours a week.
    pub hours: u32,
    #[ts(type = "number")]
    pub updated_at: i64,
    /// The account that saved it last, if it still exists.
    pub updated_by: Option<String>,
}

/// A school with its data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SchoolRecord {
    pub summary: SchoolSummary,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub school: templates::tt::School,
}

/// Creates a school, or saves one edited from `version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SaveSchool {
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub school: templates::tt::School,
    /// The version the edit started from; none when creating.
    #[serde(default)]
    #[ts(optional)]
    pub version: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct ProgramSummary {
    pub id: Uuid,
    pub network_id: Uuid,
    pub network_name: String,
    pub name: String,
    pub description: String,
    pub source_url: Option<String>,
    /// Hex SHA-256 of the module: what devices check before running it.
    pub sha256: String,
    /// Module size in bytes.
    pub size: u32,
    pub review: Review,
    pub review_note: Option<String>,
    #[ts(type = "number")]
    pub created_at: i64,
}

/// `POST /api/admin/programs/{id}/decision` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ReviewDecision {
    pub approve: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

/// A program job's outputs in unit order, base64; `null` for units not decided yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct JobOutputs {
    pub outputs: Vec<Option<String>>,
}

/// `POST /api/chaos/cheaters` body: simulated devices that make up every result join
/// the grid, for the chaos panel (spec 0008).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AddCheaters {
    /// How many, 1–3.
    pub count: u32,
    /// All return the same wrong answer, so they agree with each other.
    pub collude: bool,
}

/// `GET /api/stats`: what the platform has computed so far, for the home page when no
/// device is online. Counts only, of every network: nothing about any job's data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct PlatformStats {
    /// Units decided (computed and verified) in all jobs.
    #[ts(type = "number")]
    pub units_decided: i64,
    /// Jobs that finished with a result.
    #[ts(type = "number")]
    pub jobs_done: i64,
    /// Browser devices (WebGPU or WebAssembly) that ever joined a network; the server's
    /// own simulated workers are not counted.
    #[ts(type = "number")]
    pub devices: i64,
}

/// One accepted unit of the public network, handed to anyone who wants to recompute it
/// themselves (spec 0021). Only templates whose answers agree to the last bit are offered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AuditSample {
    pub job_id: Uuid,
    pub unit_id: Uuid,
    pub template: String,
    pub version: u32,
    /// Hex SHA-256 of the kernel that computed it: the one the site ships today.
    pub sha256: String,
    pub params: Value,
    /// The answer the coordinator accepted.
    pub output: Value,
}

/// Error body returned by the REST API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct ApiError {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installers_name_holds_the_code() {
        let code = Some("7kq2m9xwpa");
        assert_eq!(code_in_file_name(&installer_name("7kq2m9xwpa")), code);
        assert_eq!(
            code_in_file_name(r"C:\Users\Иван Петров\Downloads\Royak-7kq2m9xwpa (1).msi"),
            code
        );
        assert_eq!(
            code_in_file_name(r"\\server\share\Royak-7kq2m9xwpa.msi"),
            code
        );
        // A folder's name is not the file's; other words are not codes.
        assert_eq!(code_in_file_name(r"C:\Royak-7kq2m9xwpa\setup.msi"), None);
        assert_eq!(
            code_in_file_name("Royak-installers.msi"),
            None,
            "i and l are in no code"
        );
        assert_eq!(code_in_file_name("Royak-0.1.2-windows.msi"), None);
        assert_eq!(code_in_file_name("7kq2m9xwpa.msi"), None);

        assert_eq!(installer_code("setup.msi", " 7kq2m9xwpa "), code);
        assert_eq!(installer_code("Royak-7kq2m9xwpa.msi", ""), code);
        assert_eq!(installer_code("Royak-7kq2m9xwpa.msi", "wrong"), None);
        assert_eq!(installer_code("setup.msi", ""), None);
    }

    #[test]
    fn device_ids_and_proofs() {
        let key = [4u8; 65];
        let id = device_id(&key);
        assert!(is_key_derived(id));
        assert_eq!(id, device_id(&key));
        assert_ne!(id, device_id(&[5u8; 65]));
        assert!(!is_key_derived(Uuid::new_v4()));
        assert_eq!(normal_host("Swarm.Example:443"), "swarm.example");
        assert_eq!(normal_host("127.0.0.1:7700"), "127.0.0.1:7700");
        assert_eq!(normal_host("a.example:80"), "a.example");
        assert_eq!(
            device_proof_message("A.example:443", "bm9uY2U"),
            b"swarm-device-proof-v1\na.example\nbm9uY2U"
        );
    }

    #[test]
    fn a_device_computing_more_at_once_may_hold_more() {
        let floor = MAX_LEASES_PER_WORKER;
        // The browser and old agents: the default.
        assert_eq!(lease_limit(floor, None), 8);
        assert_eq!(lease_limit(floor, Some(1)), 8);
        assert_eq!(lease_limit(floor, Some(4)), 8);
        // Half as many again beyond the floor.
        assert_eq!(lease_limit(floor, Some(8)), 12);
        assert_eq!(lease_limit(floor, Some(16)), 24);
        assert_eq!(lease_limit(floor, Some(31)), 47);
        // Never past the ceiling, however many it claims.
        assert_eq!(lease_limit(floor, Some(64)), MAX_LEASES_CEILING);
        assert_eq!(lease_limit(floor, Some(u32::MAX)), MAX_LEASES_CEILING);
        // A coordinator configured with a higher floor keeps it.
        assert_eq!(lease_limit(200, Some(16)), 200);
    }
    use serde_json::json;

    #[test]
    fn worker_message_wire_format() {
        let msg = WorkerMessage::RequestWork;
        assert_eq!(
            serde_json::to_value(&msg).unwrap(),
            json!({"type": "request_work"})
        );

        let parsed: WorkerMessage = serde_json::from_value(json!({
            "type": "hello",
            "protocol_version": 1,
            "client_version": "web-0.1.0",
            "device": {"backend": "webgpu", "vendor": "nvidia", "architecture": "lovelace"}
        }))
        .unwrap();
        assert!(
            matches!(parsed, WorkerMessage::Hello { device, client_id: None, .. } if device.backend == Backend::Webgpu)
        );
    }

    #[test]
    fn unknown_message_is_rejected() {
        assert!(serde_json::from_value::<WorkerMessage>(json!({"type": "rm_rf"})).is_err());
    }

    #[test]
    fn job_status_round_trip() {
        for s in [
            JobStatus::Queued,
            JobStatus::Running,
            JobStatus::Done,
            JobStatus::Failed,
        ] {
            assert_eq!(JobStatus::parse(s.as_str()), Some(s));
        }
    }
}

/// A found timetable as a person edited it (spec 0015).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TimetableEdit {
    /// Base64 of one little-endian `u16` slot per lesson hour, as the job's result.
    pub slots: String,
    /// Hours to keep where they are in the next search, by index.
    pub pinned: Vec<u32>,
    /// Its cost, as the coordinator computed it.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub cost: templates::tt::Cost,
    /// Grows with every save.
    pub version: u32,
    #[ts(type = "number")]
    pub updated_at: i64,
    /// The account that saved it last, if it still exists.
    pub updated_by: Option<String>,
}

/// A piece of a transcript as a person corrected it (spec 0060).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TranscriptEdit {
    /// Its place among the job's pieces, from 0.
    pub piece: u32,
    pub text: String,
    /// Grows with every save.
    pub version: u32,
    #[ts(type = "number")]
    pub updated_at: i64,
    /// The account that saved it last, if it still exists.
    pub updated_by: Option<String>,
}

/// Corrects pieces of a transcript, all of them or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SaveTranscriptEdits {
    pub pieces: Vec<SaveTranscriptEdit>,
}

/// One piece, corrected from `version`; none for its first correction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SaveTranscriptEdit {
    pub piece: u32,
    /// None: back to what the computers heard.
    pub text: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub version: Option<u32>,
}

/// Saves an edited timetable, edited from `version`; none for the first edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SaveTimetableEdit {
    pub slots: String,
    pub pinned: Vec<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub version: Option<u32>,
}
