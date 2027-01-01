//! WebSocket endpoints: workers, network dashboards, and the summary a joined device
//! sees of its network.

use crate::{
    api::AppError,
    auth::{self, PUBLIC_NETWORK},
    db::{self, Completion, DeviceRecord, Registration},
    networks::{self, NetworkRules},
    seal,
    state::{AppState, Disruption, SessionCommand},
};
use axum::{
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, Method, header},
    response::{IntoResponse, Response},
};
use jiff::Timestamp;
use protocol::{
    CoordinatorMessage, DashboardEvent, DeviceControl, DeviceInfo, PROTOCOL_VERSION, WorkerMessage,
    WorkerSummary, api::Role,
};
use std::{borrow::Cow, collections::HashMap, time::Duration};
use tokio::sync::{broadcast::error::RecvError, mpsc};
use uuid::Uuid;

/// Sent to clients banned for wrong results (spec 0004).
const BLOCKED: &str = "this device is blocked: too many wrong results";

/// The largest worker message is a picture of the largest size (spec 0028): the largest
/// PNG a unit may return, in base64, and room for the rest of the message. A path
/// tracer's largest tile is about 262 KiB. Anything beyond this is abuse.
pub const MAX_WORKER_MESSAGE_BYTES: usize =
    protocol::templates::img::MAX_PNG_BYTES.div_ceil(3) * 4 + 64 * 1024;

#[utoipa::path(
    operation_id = "ws_worker",
    get,
    path = "/ws/worker",
    tag = "websocket",
    responses((status = 101, description = "WebSocket for a device: work units and results (protocol::WorkerMessage)")),
    security(())
)]
pub async fn worker(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    // The host the device connected to: what its key proof must name (spec 0023, L4).
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(protocol::normal_host);
    ws.read_buffer_size(READ_BUFFER_BYTES)
        .max_message_size(MAX_WORKER_MESSAGE_BYTES)
        .on_upgrade(move |socket| worker_session(socket, state, host))
}

/// What each connection reads at once. The library's default, 128 KiB, is filled and held by
/// every connection for as long as it lasts, while most messages are under a kilobyte; a
/// larger one still gets the room it needs, until it is read.
const READ_BUFFER_BYTES: usize = 8 * 1024;

/// The channels that only tell have nothing to hear: a message larger than this ends one.
const MAX_LISTENER_MESSAGE_BYTES: usize = 4 * 1024;

fn listen_only(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.read_buffer_size(READ_BUFFER_BYTES)
        .max_message_size(MAX_LISTENER_MESSAGE_BYTES)
}

/// The public network's live events, open to anyone (the home page shows them).
#[utoipa::path(
    operation_id = "ws_dashboard",
    get,
    path = "/ws/dashboard",
    tag = "websocket",
    responses((status = 101, description = "WebSocket of the public network's live events (protocol::DashboardEvent)")),
    security(())
)]
pub async fn dashboard(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    listen_only(ws).on_upgrade(move |socket| dashboard_session(socket, state, PUBLIC_NETWORK))
}

/// A network's live events, for its members (spec 0010).
#[utoipa::path(
    operation_id = "ws_network_live",
    get,
    path = "/ws/networks/{id}/live",
    tag = "websocket",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 101, description = "WebSocket of a network's live events, for its members"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn network_live(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(network_id): Path<Uuid>,
) -> Result<Response, AppError> {
    // A browser opens a socket to any site and sends the cookie its rules allow; only a page
    // of ours may listen with it (spec 0056). A program sends no Origin.
    if headers.contains_key(header::ORIGIN)
        && !auth::own_origin(&state.config.public_hosts, &headers)
    {
        return Err(AppError::Forbidden);
    }
    auth::network_access(&state, &method, &headers, network_id, Role::Viewer).await?;
    Ok(listen_only(ws).on_upgrade(move |socket| dashboard_session(socket, state, network_id)))
}

/// What a device that joined a network sees of it, once a second (spec 0010).
#[utoipa::path(
    operation_id = "ws_join_summary",
    get,
    path = "/ws/join/{code}/summary",
    tag = "websocket",
    params(("code" = String, Path, description = "Join code")),
    responses((status = 101, description = "WebSocket of what a joined device sees of its network"), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(())
)]
pub async fn join_summary(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Response, AppError> {
    let rules = networks::by_join_code(&state.db, &code)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(listen_only(ws)
        .on_upgrade(move |socket| summary_session(socket, state, rules.id, rules.name))
        .into_response())
}

async fn summary_session(mut socket: WebSocket, state: AppState, network_id: Uuid, name: String) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            },
            _ = tick.tick() => {
                let summary = match state.network_summary(network_id, &name).await {
                    Ok(summary) => summary,
                    Err(e) => {
                        tracing::error!(error = %e, "failed to build a network summary");
                        return;
                    }
                };
                if !send(&mut socket, &summary).await {
                    return;
                }
            }
        }
    }
}

enum Incoming {
    Message(WorkerMessage),
    Closed,
    Invalid(String),
}

/// The next message from the worker, or `Invalid` if none comes within `timeout`.
/// WebSocket pings and pongs do not count: a proxy or library may exchange them on a
/// connection whose worker is long gone, and would keep its units from the queue.
async fn recv(socket: &mut WebSocket, timeout: Duration) -> Incoming {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let msg = match tokio::time::timeout_at(deadline, socket.recv()).await {
            Err(_) => return Incoming::Invalid("idle timeout".into()),
            Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))) => return Incoming::Closed,
            Ok(Some(Ok(msg))) => msg,
        };
        return match msg {
            Message::Text(text) => match serde_json::from_str(&without_zeros(&text)) {
                Ok(m) => Incoming::Message(m),
                Err(e) => Incoming::Invalid(format!("malformed message: {e}")),
            },
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Binary(_) => Incoming::Invalid("binary messages are not supported".into()),
            Message::Close(_) => Incoming::Closed,
        };
    }
}

/// JSON with every zero character in its texts replaced by U+FFFD. PostgreSQL keeps no
/// zeros, and an honest result may have one: a pupil's program that printed it.
fn without_zeros(json: &str) -> Cow<'_, str> {
    const ZERO: &str = "\\u0000";
    if !json.contains(ZERO) {
        return json.into();
    }
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix(ZERO) {
            out.push_str("\\ufffd");
            rest = after;
        } else {
            // The backslash and what it escapes: `\\u0000` is no zero.
            let escaped = rest.chars().nth(1).map_or(0, char::len_utf8);
            out.push_str(&rest[..1 + escaped]);
            rest = &rest[1 + escaped..];
        }
    }
    out.push_str(rest);
    out.into()
}

async fn send<T: serde::Serialize>(socket: &mut WebSocket, msg: &T) -> bool {
    let text = serde_json::to_string(msg).expect("protocol types always serialize");
    socket.send(Message::Text(text.into())).await.is_ok()
}

async fn reject(socket: &mut WebSocket, message: impl Into<String>) {
    let message = message.into();
    tracing::debug!(%message, "rejecting worker");
    send(socket, &CoordinatorMessage::Error { message }).await;
    let _ = socket.send(Message::Close(None)).await;
}

/// The most characters kept of anything a device says about itself, and the most
/// capabilities: everyone who watches the network is sent them.
const MAX_SAID: usize = 200;
const MAX_CAPABILITIES: usize = 64;

fn cut(text: &mut String) {
    if let Some((end, _)) = text.char_indices().nth(MAX_SAID) {
        text.truncate(end);
    }
}

/// Sent when a hello without a key names an id that only a key may use.
const KEY_REQUIRED: &str =
    "this device proves who it is with its key: update the program or reload the page";

/// The device proves it holds `key_b64` (spec 0023, L4): a fresh nonce, signed with the
/// host this connection came to. Returns the client id it may use: the one it brought,
/// bound to the key on the first proof, or the one derived from the key.
async fn prove_key(
    socket: &mut WebSocket,
    state: &AppState,
    host: Option<&str>,
    key_b64: &str,
    claimed: Option<Uuid>,
) -> Result<Uuid, String> {
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let key = URL_SAFE_NO_PAD
        .decode(key_b64)
        .ok()
        .filter(|k| k.len() == 65 && k[0] == 4)
        .ok_or("the key is not an uncompressed P-256 public key")?;
    let derived = protocol::device_id(&key);
    let id = match claimed {
        Some(id) if protocol::is_key_derived(id) && id != derived => {
            return Err("this device id belongs to another key".into());
        }
        Some(id) => id,
        None => derived,
    };
    // The host the device named must be this connection's, or one of the coordinator's
    // own public hosts (a proxy in front may pass its upstream's address as `Host`). A
    // proof relayed through someone else's coordinator names that one, and fails.
    let hosts: Vec<&str> = host
        .into_iter()
        .chain(state.config.public_hosts.iter().map(String::as_str))
        .collect();
    if hosts.is_empty() {
        return Err("no Host header to prove the key against".into());
    }
    let mut nonce = [0u8; 32];
    aws_lc_rs::rand::fill(&mut nonce).map_err(|_| "internal error")?;
    let nonce = URL_SAFE_NO_PAD.encode(nonce);
    if !send(
        socket,
        &CoordinatorMessage::Challenge {
            nonce: nonce.clone(),
        },
    )
    .await
    {
        return Err("connection lost".into());
    }
    let signature = match recv(socket, state.config.idle_timeout).await {
        Incoming::Message(WorkerMessage::Proof { signature }) => signature,
        Incoming::Message(_) => return Err("expected proof".into()),
        Incoming::Invalid(e) => return Err(e),
        Incoming::Closed => return Err("connection lost".into()),
    };
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| "the proof is not base64url")?;
    let public_key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &key);
    if !hosts.iter().any(|host| {
        public_key
            .verify(&protocol::device_proof_message(host, &nonce), &signature)
            .is_ok()
    }) {
        return Err("the key proof does not check out".into());
    }
    let bound = db::retrying(|| db::bind_client_key(&state.db, id, &key))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to bind a device key");
            "internal error".to_string()
        })?;
    if bound != key {
        return Err("this device id belongs to another key".into());
    }
    Ok(id)
}

/// What a device says of itself in its `hello`.
struct Hello {
    client_version: String,
    device: DeviceInfo,
    client_id: Option<Uuid>,
    join_code: Option<String>,
    community: bool,
    parallel: Option<u32>,
    key: Option<String>,
    cancels: bool,
    device_name: Option<String>,
    resting: bool,
}

/// Why a connection does not become a session.
enum NotAdmitted {
    /// It closed first: there is nobody to tell.
    Gone,
    Refused(String),
}

impl<T: Into<String>> From<T> for NotAdmitted {
    fn from(reason: T) -> Self {
        Self::Refused(reason.into())
    }
}

/// Logs a failure of the database and gives what the device is told instead.
fn internal(e: &sqlx::Error, what: &str) -> NotAdmitted {
    tracing::error!(error = %e, "{what}");
    "internal error".into()
}

/// A device that may join: who it is, and the network it joins.
struct Admitted {
    worker_id: Uuid,
    client_id: Uuid,
    hello: Hello,
    rules: NetworkRules,
    device: DeviceRecord,
    connected_at: time::OffsetDateTime,
}

impl Admitted {
    fn welcome(&self, cfg: &crate::Config, max_leases: Option<u32>) -> CoordinatorMessage {
        CoordinatorMessage::Welcome {
            worker_id: self.worker_id,
            heartbeat_interval_ms: cfg.heartbeat_interval.as_millis() as u32,
            max_leases,
            partials: true,
            heal: true,
            number: self.device.number.and_then(|n| u32::try_from(n).ok()),
            name: self.device.name.clone(),
        }
    }
}

async fn worker_session(mut socket: WebSocket, state: AppState, host: Option<String>) {
    let admitted = match admit(&mut socket, &state, host.as_deref()).await {
        Ok(admitted) => admitted,
        Err(NotAdmitted::Gone) => return,
        Err(NotAdmitted::Refused(reason)) => return reject(&mut socket, reason).await,
    };
    if admitted.hello.resting {
        send(&mut socket, &admitted.welcome(&state.config, None)).await;
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    serve(&mut socket, &state, admitted).await;
}

/// From `hello` to a registered device: who it is, which network it joins, and whether
/// it may.
async fn admit(
    socket: &mut WebSocket,
    state: &AppState,
    host: Option<&str>,
) -> Result<Admitted, NotAdmitted> {
    let mut hello = read_hello(socket, state.config.idle_timeout).await?;
    let client_id = identify(socket, state, host, &hello).await?;

    // The network of the join link, or the public one.
    let rules = match &hello.join_code {
        Some(code) => networks::by_join_code(&state.db, code).await,
        None => networks::by_id(&state.db, PUBLIC_NETWORK).await,
    }
    .map_err(|e| internal(&e, "failed to look up the network"))?
    .ok_or(UNKNOWN_NETWORK)?;

    let worker_id = Uuid::now_v7();
    let joining = db::Joining {
        network_id: rules.id,
        approval: rules.join_mode == protocol::api::JoinMode::Approval,
        community: hello.community,
    };
    let (db, version) = (&state.db, &hello.client_version);
    let registration = if hello.resting {
        db::check_in(db, &hello.device, version, client_id, joining).await
    } else {
        db::insert_worker(db, worker_id, &hello.device, version, client_id, joining).await
    };
    let (connected_at, mut device) =
        match registration.map_err(|e| internal(&e, "failed to register worker"))? {
            Registration::Registered {
                connected_at,
                device,
            } => (connected_at, device),
            Registration::Banned => return Err(BLOCKED.into()),
            Registration::Removed => return Err(REMOVED.into()),
        };
    // The computer's own name, until somebody gives it another. Never on the public network.
    let name = hello
        .device_name
        .take()
        .filter(|_| rules.id != PUBLIC_NETWORK);
    if let Some(name) = name.and_then(|n| networks::clean_name(&n).ok()) {
        match db::name_device(&state.db, device.id, &name).await {
            Ok(true) => device.name = Some(name),
            Ok(false) => {}
            Err(e) => tracing::warn!(error = %e, "could not name a device"),
        }
    }
    Ok(Admitted {
        worker_id,
        client_id,
        hello,
        rules,
        device,
        connected_at,
    })
}

/// The first message, with what it says cut to a sane length.
async fn read_hello(socket: &mut WebSocket, wait: Duration) -> Result<Hello, NotAdmitted> {
    let mut hello = match recv(socket, wait).await {
        Incoming::Message(WorkerMessage::Hello {
            protocol_version,
            client_version,
            device,
            client_id,
            join_code,
            community,
            parallel,
            key,
            cancels,
            device_name,
            resting,
        }) => {
            if protocol_version != PROTOCOL_VERSION {
                return Err(format!(
                    "protocol version {protocol_version} unsupported, expected {PROTOCOL_VERSION}"
                )
                .into());
            }
            Hello {
                client_version,
                device,
                client_id,
                join_code,
                community: community.unwrap_or(true),
                parallel,
                key,
                cancels,
                device_name,
                resting,
            }
        }
        Incoming::Message(_) => return Err("expected hello".into()),
        Incoming::Invalid(e) => return Err(e.into()),
        Incoming::Closed => return Err(NotAdmitted::Gone),
    };
    cut(&mut hello.client_version);
    let device = &mut hello.device;
    cut(&mut device.vendor);
    cut(&mut device.architecture);
    // One cut short would name something else.
    device
        .capabilities
        .retain(|c| c.chars().count() <= MAX_SAID);
    device.capabilities.truncate(MAX_CAPABILITIES);
    Ok(hello)
}

/// Who the device is (spec 0023, L4): proven by its key, or, without one, the id it
/// brings, unless that id is for keys only.
async fn identify(
    socket: &mut WebSocket,
    state: &AppState,
    host: Option<&str>,
    hello: &Hello,
) -> Result<Uuid, NotAdmitted> {
    if let Some(key) = &hello.key {
        return Ok(prove_key(socket, state, host, key, hello.client_id).await?);
    }
    // Without an id of its own, the connection is a new client.
    let Some(id) = hello.client_id else {
        return Ok(Uuid::now_v7());
    };
    if protocol::is_key_derived(id) {
        return Err(KEY_REQUIRED.into());
    }
    match db::client_key(&state.db, id).await {
        Ok(None) => Ok(id),
        Ok(Some(_)) => Err(KEY_REQUIRED.into()),
        Err(e) => Err(internal(&e, "failed to look up a client")),
    }
}

/// An admitted device's connection, from `welcome` until it leaves.
async fn serve(socket: &mut WebSocket, state: &AppState, admitted: Admitted) {
    // A device that computes many units at once (a native agent on many cores) may hold
    // more, so that none of its slots waits for a round trip.
    let floor = u32::try_from(state.config.max_leases_per_worker).unwrap_or(u32::MAX);
    let max_leases = protocol::lease_limit(floor, admitted.hello.parallel);
    let welcome = admitted.welcome(&state.config, Some(max_leases));
    let Admitted {
        worker_id,
        client_id,
        hello,
        rules,
        device,
        connected_at,
    } = admitted;

    let summary = WorkerSummary {
        id: worker_id,
        device: hello.device,
        connected_at: db::unix_ms(connected_at),
        units_done: 0,
    };
    let mut commands = state.commands_of(worker_id);
    let (network_id, client_version) = (rules.id, hello.client_version);
    state.worker_joined(summary, client_id, network_id, device.id);
    tracing::info!(%worker_id, %client_id, %network_id, %client_version, "worker joined");

    let mut session = Session {
        worker_id,
        rules,
        device,
        control: DeviceControl::Running,
        max_leases: max_leases as usize,
        cancels: hello.cancels,
    };
    if send(socket, &welcome).await
        && let Err(e) = worker_loop(socket, state, &mut session, &mut commands).await
    {
        tracing::error!(%worker_id, error = %e, "worker session failed");
    }
    depart(state, worker_id).await;
}

/// Whatever the reason a session ended, gives its units back to the queue.
async fn depart(state: &AppState, worker_id: Uuid) {
    let mut units_returned = 0;
    match db::retrying(|| db::release_worker_leases(&state.db, worker_id, &state.config)).await {
        Ok(released) => {
            units_returned = released.leases as u32;
            if released.leases > 0 {
                tracing::info!(%worker_id, released = released.leases, "released leases of departed worker");
            }
            after_release(state, released).await;
        }
        Err(e) => tracing::error!(%worker_id, error = %e, "failed to release leases"),
    }
    if let Err(e) = db::mark_worker_disconnected(&state.db, worker_id).await {
        tracing::error!(%worker_id, error = %e, "failed to mark worker disconnected");
        state.departed_unrecorded(worker_id);
    }
    state.worker_left(worker_id, units_returned);
    tracing::info!(%worker_id, "worker left");
}

/// Records the departures the database could not take when they happened (it was away, or its
/// disk was full): until then those devices count as connected, and a unit could wait for one.
pub async fn record_departures(state: &AppState) {
    let mut left = state.take_unrecorded_departures().into_iter();
    while let Some(worker_id) = left.next() {
        let recorded = async {
            let cfg = &state.config;
            let released =
                db::retrying(|| db::release_worker_leases(&state.db, worker_id, cfg)).await?;
            after_release(state, released).await;
            db::mark_worker_disconnected(&state.db, worker_id).await
        };
        if let Err(e) = recorded.await {
            tracing::warn!(error = %e, "departures still not recorded");
            // The database is still away: all of them again at the next turn.
            state.departed_unrecorded(worker_id);
            left.for_each(|id| state.departed_unrecorded(id));
            return;
        }
    }
}

/// Sent to devices whose join link names no network (any more).
const UNKNOWN_NETWORK: &str = "this network does not exist: the link may be out of date";
/// Sent to devices removed from their network by its owner.
const REMOVED: &str = "this device was removed from the network";

/// A worker's network and device, and what they allow it.
struct Session {
    worker_id: Uuid,
    rules: NetworkRules,
    device: DeviceRecord,
    control: DeviceControl,
    /// Units the connection may hold at once, as `welcome` said.
    max_leases: usize,
    /// The device understands `cancel` (spec 0029).
    cancels: bool,
}

impl Session {
    /// What the device may do now; hours open and close as time passes.
    fn current(&self) -> DeviceControl {
        networks::control(&self.rules, &self.device, Timestamp::now())
    }

    /// Reloads the network and the device after the console changed them. A network
    /// or device that no longer exists means the device was removed.
    async fn reload(&mut self, state: &AppState) -> Result<(), sqlx::Error> {
        match networks::by_id(&state.db, self.rules.id).await? {
            Some(rules) => self.rules = rules,
            None => self.device.status = "removed".into(),
        }
        match db::device_record(&state.db, self.device.id).await? {
            Some(device) => self.device = device,
            None => self.device.status = "removed".into(),
        }
        Ok(())
    }

    fn message(&self) -> CoordinatorMessage {
        CoordinatorMessage::Control {
            control: self.control.clone(),
            max_power: self.rules.max_power,
        }
    }
}

/// Tells the device if what it may do changed (or `force`). Returns false when the
/// connection is gone.
async fn sync_control(socket: &mut WebSocket, session: &mut Session, force: bool) -> bool {
    let now = session.current();
    if !force && now == session.control {
        return true;
    }
    if now != session.control {
        tracing::debug!(worker_id = %session.worker_id, control = ?now, "device control changed");
    }
    session.control = now;
    send(socket, &session.message()).await
}

/// Whether a job started (true) or the parked requests' time ran out (false).
async fn parked_wake(
    news: &mut tokio::sync::watch::Receiver<u64>,
    until: Option<tokio::time::Instant>,
) -> bool {
    let Some(until) = until else {
        return false;
    };
    tokio::select! {
        changed = news.changed() => changed.is_ok(),
        () = tokio::time::sleep_until(until) => false,
    }
}

fn no_work(cfg: &crate::Config) -> CoordinatorMessage {
    CoordinatorMessage::NoWork {
        retry_after_ms: cfg.no_work_retry.as_millis() as u32,
    }
}

/// A unit for this device, if it may take one now and one is to be had: its assignment.
async fn try_claim(
    state: &AppState,
    session: &Session,
    active: &mut HashMap<Uuid, Uuid>,
) -> Result<Option<CoordinatorMessage>, sqlx::Error> {
    if session.control != DeviceControl::Running || active.len() >= session.max_leases {
        return Ok(None);
    }
    let (worker_id, cfg) = (session.worker_id, &state.config);
    let (network, lend) = (session.rules.id, session.rules.lend_idle);
    let Some(claim) =
        db::retrying(|| db::claim_unit(&state.db, worker_id, network, lend, cfg)).await?
    else {
        return Ok(None);
    };
    active.insert(claim.lease_id, claim.job_id);
    if let Some(job) = claim.job_started {
        state.publish(job.network_id, DashboardEvent::JobUpdated { job });
    }
    tracing::debug!(%worker_id, lease_id = %claim.lease_id, job_id = %claim.job_id, "unit assigned");
    Ok(Some(CoordinatorMessage::Assign {
        lease_id: claim.lease_id,
        unit_id: claim.unit_id,
        template: claim.template,
        params: claim.params,
        lease_expires_at: db::unix_ms(claim.expires_at),
    }))
}

/// The next command from the chaos panel or the console; never, once none can come.
async fn next_command(
    commands: &mut Option<&mut mpsc::UnboundedReceiver<SessionCommand>>,
) -> SessionCommand {
    if let Some(rx) = commands {
        if let Some(command) = rx.recv().await {
            return command;
        }
        *commands = None;
    }
    std::future::pending().await
}

/// The work of one connection: the units it holds and the requests that wait.
struct Work {
    /// Lease → job.
    active: HashMap<Uuid, Uuid>,
    /// Changes when a job starts.
    news: tokio::sync::watch::Receiver<u64>,
    /// Requests that found nothing and wait for a job to start, until `park_until`.
    parked: u32,
    park_until: Option<tokio::time::Instant>,
}

/// What a message gets.
enum Answer {
    Reply(CoordinatorMessage),
    Silence,
    /// The connection ends, with this reason.
    Refuse(&'static str),
}

async fn worker_loop(
    socket: &mut WebSocket,
    state: &AppState,
    session: &mut Session,
    commands: &mut mpsc::UnboundedReceiver<SessionCommand>,
) -> Result<(), sqlx::Error> {
    let cfg = &state.config;
    let mut commands = Some(commands);
    let mut work = Work {
        active: HashMap::new(),
        news: state.work_added.subscribe(),
        parked: 0,
        park_until: None,
    };
    if !sync_control(socket, session, true).await {
        return Ok(());
    }

    loop {
        let waiting = work.parked > 0;
        // A device whose request is parked waits for us, not the other way round.
        let patience = if waiting {
            cfg.idle_timeout + cfg.no_work_retry
        } else {
            cfg.idle_timeout
        };
        let incoming = tokio::select! {
            incoming = recv(socket, patience) => incoming,
            news_came = parked_wake(&mut work.news, work.park_until), if waiting => {
                if !answer_parked(socket, state, session, &mut work, news_came).await? {
                    return Ok(());
                }
                continue;
            }
            command = next_command(&mut commands) => {
                if !obey(socket, state, session, &mut work, command).await? {
                    return Ok(());
                }
                continue;
            }
        };
        let msg = match incoming {
            Incoming::Message(m) => m,
            Incoming::Closed => return Ok(()),
            Incoming::Invalid(e) => {
                reject(socket, e).await;
                return Ok(());
            }
        };
        // Banned through another connection's result (an agreeing cheater, or the same
        // client on two devices).
        if state.is_banned(session.worker_id) {
            reject(socket, BLOCKED).await;
            return Ok(());
        }
        // Working hours open and close as time passes.
        if !sync_control(socket, session, false).await {
            return Ok(());
        }
        match answer(state, session, &mut work, msg).await? {
            Answer::Silence => {}
            Answer::Reply(reply) => {
                if !send(socket, &reply).await {
                    return Ok(());
                }
            }
            Answer::Refuse(reason) => {
                reject(socket, reason).await;
                return Ok(());
            }
        }
    }
}

/// After new work came, the parked requests try for it; at the deadline, or once nothing
/// is to be had, they get their answer. Returns false when the connection is gone.
async fn answer_parked(
    socket: &mut WebSocket,
    state: &AppState,
    session: &Session,
    work: &mut Work,
    news_came: bool,
) -> Result<bool, sqlx::Error> {
    while work.parked > 0 {
        let reply = if news_came {
            work.news.borrow_and_update();
            match try_claim(state, session, &mut work.active).await? {
                Some(assign) => assign,
                None => break,
            }
        } else {
            no_work(&state.config)
        };
        work.parked -= 1;
        if !send(socket, &reply).await {
            return Ok(false);
        }
    }
    if work.parked == 0 {
        work.park_until = None;
    }
    Ok(true)
}

/// Does what the chaos panel, the console or the coordinator itself asks of this
/// connection. Returns false when the connection ends.
async fn obey(
    socket: &mut WebSocket,
    state: &AppState,
    session: &mut Session,
    work: &mut Work,
    command: SessionCommand,
) -> Result<bool, sqlx::Error> {
    let worker_id = session.worker_id;
    match command {
        SessionCommand::Disrupt(disruption) => {
            tracing::info!(%worker_id, ?disruption, "worker disrupted by the chaos panel");
            match disruption {
                Disruption::Kill => {
                    let _ = socket.send(Message::Close(None)).await;
                }
                // Nothing more is read or sent; the session ends as a silent one does.
                Disruption::CutOff => tokio::time::sleep(state.config.idle_timeout).await,
            }
            Ok(false)
        }
        SessionCommand::Send(message) => Ok(send(socket, &*message).await),
        // A copy nobody needs (spec 0029): released here, where the session knows the
        // lease is still its own, and only for a device that understands `cancel`; any
        // other finishes it as before.
        SessionCommand::Cancel(lease_id) => {
            if session.cancels
                && work.active.contains_key(&lease_id)
                && db::retrying(|| db::cancel_lease(&state.db, worker_id, lease_id)).await?
            {
                work.active.remove(&lease_id);
                tracing::info!(%worker_id, %lease_id, "cancelled a copy nobody needs");
                return Ok(send(socket, &CoordinatorMessage::Cancel { lease_id }).await);
            }
            Ok(true)
        }
        SessionCommand::Refresh => {
            let max_power = session.rules.max_power;
            session.reload(state).await?;
            let force = session.rules.max_power != max_power;
            if !sync_control(socket, session, force).await {
                return Ok(false);
            }
            if session.control == DeviceControl::Removed {
                let _ = socket.send(Message::Close(None)).await;
                return Ok(false);
            }
            Ok(true)
        }
    }
}

/// Handles one message of the device.
async fn answer(
    state: &AppState,
    session: &Session,
    work: &mut Work,
    msg: WorkerMessage,
) -> Result<Answer, sqlx::Error> {
    let worker_id = session.worker_id;
    let (network_id, device_id) = (session.rules.id, session.device.id);
    Ok(match msg {
        WorkerMessage::Hello { .. } => Answer::Refuse("duplicate hello"),
        WorkerMessage::Proof { .. } => Answer::Refuse("unexpected proof"),
        WorkerMessage::RequestWork => request_work(state, session, work).await?,

        WorkerMessage::Heartbeat { lease_ids } => {
            let owned: Vec<Uuid> = lease_ids
                .into_iter()
                .filter(|id| work.active.contains_key(id))
                .collect();
            db::retrying(|| db::heartbeat(&state.db, worker_id, &owned, &state.config)).await?;
            Answer::Silence
        }

        WorkerMessage::Result {
            lease_id,
            output,
            elapsed_ms,
        } => {
            // A chat answer tells how fast this device is (spec 0027).
            if output.get("object").and_then(|o| o.as_str()) == Some("chat.completion")
                && let Some(speed) = output
                    .pointer("/timings/predicted_per_second")
                    .and_then(|s| s.as_f64())
            {
                state.record_chat_speed(device_id, speed);
            }
            let (accepted, banned) = if work.active.remove(&lease_id).is_some() {
                handle_completion(state, worker_id, lease_id, &output, elapsed_ms).await?
            } else {
                (false, false)
            };
            if banned {
                return Ok(Answer::Refuse(BLOCKED));
            }
            Answer::Reply(CoordinatorMessage::Ack { lease_id, accepted })
        }

        WorkerMessage::Failed {
            lease_id,
            reason,
            unfit,
        } => {
            if work.active.remove(&lease_id).is_some() {
                give_back(state, worker_id, lease_id, &reason, unfit).await?;
            }
            Answer::Reply(CoordinatorMessage::Ack {
                lease_id,
                accepted: false,
            })
        }

        // A piece of an answer being written (spec 0033): only from the lease that
        // holds its unit now.
        WorkerMessage::Partial { lease_id, delta } => {
            if let Some(job_id) = work.active.get(&lease_id) {
                state.partial(*job_id, delta);
            }
            Answer::Silence
        }

        // Self-healing (spec 0034): a fault for the network's models to diagnose, and
        // the device's incidents for the health view.
        WorkerMessage::Diagnose { request_id, report } => {
            crate::heal::diagnose(
                state.clone(),
                network_id,
                device_id,
                worker_id,
                request_id,
                report,
            );
            Answer::Silence
        }
        WorkerMessage::Incident { incident } => {
            let incident = &incident;
            db::retrying(|| crate::heal::store(&state.db, network_id, device_id, incident.clone()))
                .await?;
            Answer::Silence
        }
        WorkerMessage::Telemetry { hours } => {
            let through =
                db::retrying(|| crate::telemetry::store(&state.db, network_id, device_id, &hours))
                    .await?;
            Answer::Reply(CoordinatorMessage::TelemetryStored { through })
        }
    })
}

/// A unit if there is one; otherwise the request waits, beside the loop, for a job to
/// start or for as long as the device would have waited to ask again (spec 0027: a
/// person or an agent may be waiting for that job).
async fn request_work(
    state: &AppState,
    session: &Session,
    work: &mut Work,
) -> Result<Answer, sqlx::Error> {
    if work.active.len() >= session.max_leases {
        return Ok(Answer::Refuse("lease limit reached"));
    }
    // Seen before claiming, so a job started meanwhile is not missed.
    work.news.borrow_and_update();
    if let Some(assign) = try_claim(state, session, &mut work.active).await? {
        return Ok(Answer::Reply(assign));
    }
    let cfg = &state.config;
    if session.control == DeviceControl::Running && (work.parked as usize) < session.max_leases {
        work.parked += 1;
        work.park_until
            .get_or_insert_with(|| tokio::time::Instant::now() + cfg.no_work_retry);
        return Ok(Answer::Silence);
    }
    Ok(Answer::Reply(no_work(cfg)))
}

/// Returns to the queue a unit that the device could not compute.
async fn give_back(
    state: &AppState,
    worker_id: Uuid,
    lease_id: Uuid,
    reason: &str,
    unfit: bool,
) -> Result<(), sqlx::Error> {
    let reason = seal::for_log(reason);
    let released = if unfit {
        tracing::warn!(%worker_id, %lease_id, reason, "worker is unfit for a job");
        db::retrying(|| db::release_unfit(&state.db, worker_id, lease_id)).await?
    } else {
        tracing::warn!(%worker_id, %lease_id, reason, "worker failed a unit");
        db::retrying(|| db::release_lease(&state.db, worker_id, lease_id, &state.config)).await?
    };
    after_release(state, released).await;
    Ok(())
}

/// Tells the render cache, the progress counters and the dashboards that `completion`
/// decided a unit, and that it finished its job if it did. Returns whether the worker
/// that produced the accepted result looks suspicious (its result was not in the
/// agreeing group). Anything but `Completion::Decided` announces nothing.
pub async fn announce_decided(state: &AppState, worker_id: Uuid, completion: Completion) -> bool {
    let Completion::Decided {
        job_id,
        network_id,
        unit_id,
        unit_params,
        output,
        agreed,
        units_done,
        units_total,
        job_finished,
        job_created,
        ..
    } = completion
    else {
        return false;
    };
    state
        .renders
        .unit_accepted(job_id, unit_id, &unit_params, &output)
        .await;
    if let Some(w) = state.workers.lock().unwrap().get_mut(&worker_id) {
        w.units_done += 1;
    }
    state.unit_decided(network_id, job_id, worker_id, units_done, units_total);
    if let Some(job) = job_finished {
        tracing::info!(%job_id, status = ?job.status, "job finished");
        state.publish(network_id, DashboardEvent::JobUpdated { job });
    }
    if let Some(job) = job_created {
        state.publish(job.network_id, DashboardEvent::JobUpdated { job: *job });
    }
    !agreed
}

/// Records a result and announces what it changed. Returns whether the worker is told
/// its result was accepted, and whether its client got banned by it.
async fn handle_completion(
    state: &AppState,
    worker_id: Uuid,
    lease_id: Uuid,
    output: &serde_json::Value,
    elapsed_ms: u32,
) -> Result<(bool, bool), sqlx::Error> {
    let completion = db::retrying(|| {
        db::complete_lease(
            &state.db,
            worker_id,
            lease_id,
            output,
            elapsed_ms,
            &state.config,
        )
    })
    .await?;
    let accepted = completion.accepted();

    if let Some(bans) = completion.bans() {
        state.clients_banned(&bans.clients);
    }
    // A ban reopened units in these jobs: their images and progress changed.
    for job_id in completion.reopened() {
        state.renders.forget(*job_id).await;
        if let Some(job) = db::get_job(&state.db, *job_id).await? {
            tracing::warn!(%job_id, units_done = job.units_done, "reopened units of a banned client");
            state.publish(job.network_id, DashboardEvent::JobUpdated { job });
        }
    }

    let suspicious = match completion {
        decided @ Completion::Decided { .. } => {
            if let Completion::Decided { unit_id, .. } = &decided {
                stop_copies(state, db::open_copies_of_unit(&state.db, *unit_id).await);
            }
            announce_decided(state, worker_id, decided).await
        }
        Completion::Unresolved { job } => {
            if let Some(job) = job {
                let error = seal::for_log(job.error.as_deref().unwrap_or(""));
                tracing::warn!(job_id = %job.id, error, "job failed");
                stop_job_copies(state, job.id).await;
                state.publish(job.network_id, DashboardEvent::JobUpdated { job });
            }
            false
        }
        Completion::Honeypot { correct, .. } => {
            if !correct {
                tracing::warn!(%worker_id, %lease_id, "wrong answer to a known-answer unit");
            }
            !correct
        }
        Completion::Late { agreed, .. } => !agreed,
        Completion::InvalidOutput {
            reason, released, ..
        } => {
            let reason = seal::for_log(&reason);
            tracing::warn!(%worker_id, %lease_id, reason, "rejected invalid output");
            after_release(state, released).await;
            true
        }
        Completion::Recorded | Completion::Disputed { .. } | Completion::StaleLease => false,
    };
    let banned = suspicious && db::worker_banned(&state.db, worker_id).await?;
    Ok((accepted, banned))
}

/// Tells the sessions holding `copies` (lease, worker) that nobody needs them (spec
/// 0029). Each session checks and releases its own lease; devices connected to another
/// coordinator finish theirs as before. A failed lookup only costs the device's time.
fn stop_copies(state: &AppState, copies: sqlx::Result<Vec<(Uuid, Uuid)>>) {
    match copies {
        Ok(copies) => {
            for (lease_id, worker_id) in copies {
                state.command(worker_id, SessionCommand::Cancel(lease_id));
            }
        }
        Err(e) => tracing::warn!(error = %e, "failed to look up copies to stop"),
    }
}

/// Stops the copies of `job_id`'s units still out: the job ended without them (spec 0029).
pub async fn stop_job_copies(state: &AppState, job_id: Uuid) {
    stop_copies(state, db::open_copies_of_job(&state.db, job_id).await);
}

/// Announces released leases, and stops the copies still out of the jobs they failed.
pub async fn after_release(state: &AppState, released: db::Released) {
    for job in &released.failed_jobs {
        stop_job_copies(state, job.id).await;
    }
    state.publish_released(released);
}

async fn dashboard_session(mut socket: WebSocket, state: AppState, network_id: Uuid) {
    // Subscribe before taking the snapshot so no event falls in between.
    let mut events = state.events.subscribe();
    if !send_snapshot(&mut socket, &state, network_id).await {
        return;
    }
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            },
            event = events.recv() => {
                let sent = match event {
                    Ok((network, _)) if network != network_id => true,
                    Ok((_, event)) => send(&mut socket, &event).await,
                    // Too slow to keep up: resynchronise with a fresh snapshot.
                    Err(RecvError::Lagged(_)) => send_snapshot(&mut socket, &state, network_id).await,
                    Err(RecvError::Closed) => return,
                };
                if !sent {
                    return;
                }
            }
        }
    }
}

async fn send_snapshot(socket: &mut WebSocket, state: &AppState, network_id: Uuid) -> bool {
    let jobs = match db::recent_jobs(&state.db, network_id, 50).await {
        Ok(jobs) => jobs,
        Err(e) => {
            tracing::error!(error = %e, "failed to load jobs for snapshot");
            return false;
        }
    };
    send(
        socket,
        &DashboardEvent::Snapshot {
            workers: state.worker_snapshot(network_id),
            jobs,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::without_zeros;
    use serde_json::{Value, json};

    #[test]
    fn a_zero_becomes_a_mark_and_the_rest_stays() {
        let read = |text: &str| serde_json::from_str::<Value>(&without_zeros(text)).unwrap();
        for v in [
            json!("a\0b\0"),
            json!({ "\0": ["\0\0", "да\0"] }),
            json!("\\u0000 is written out"),
            json!("\\\0 is a backslash and a zero"),
            json!("C:\\u0000\\\"\n"),
        ] {
            let expected = v.to_string();
            let expected: Value = serde_json::from_str(&expected).unwrap();
            assert_eq!(read(&v.to_string()), marked(expected), "{v}");
        }
        // Broken JSON stays broken, whatever it ends with.
        for bad in ["\"\\u0000\\", "\\", "\\u0000\\д"] {
            assert!(serde_json::from_str::<Value>(&without_zeros(bad)).is_err());
        }
    }

    fn marked(v: Value) -> Value {
        match v {
            Value::String(s) => Value::String(s.replace('\0', "\u{fffd}")),
            Value::Array(a) => a.into_iter().map(marked).collect(),
            Value::Object(o) => o
                .into_iter()
                .map(|(k, v)| (k.replace('\0', "\u{fffd}"), marked(v)))
                .collect(),
            other => other,
        }
    }
}
