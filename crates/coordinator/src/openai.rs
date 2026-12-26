//! An OpenAI-compatible door for agent harnesses (spec 0027): `GET /v1/models` and
//! `POST /v1/chat/completions`, answered by the devices of the caller's network that hold
//! the model. Private networks only: a prompt goes to the device that answers it.

use crate::{
    api::AppError,
    auth::{self, PUBLIC_NETWORK},
    db,
    state::AppState,
    templates,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use protocol::{DashboardEvent, JobStatus, api::Role, templates::chat};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// An error as OpenAI's clients read it.
fn error(status: StatusCode, message: impl Into<String>) -> Response {
    let kind = match status {
        StatusCode::UNAUTHORIZED => "authentication_error",
        StatusCode::FORBIDDEN => "permission_error",
        StatusCode::NOT_FOUND => "not_found_error",
        s if s.is_server_error() => "server_error",
        _ => "invalid_request_error",
    };
    (
        status,
        Json(json!({ "error": { "message": message.into(), "type": kind } })),
    )
        .into_response()
}

/// Names the network for a request signed in with a session instead of a key (spec 0031).
pub const NETWORK_HEADER: &str = "x-swarm-network";

/// The private network the request acts on: its API key's, or, for a session (the
/// desktop app, spec 0031), the one named in `x-swarm-network`, of which the account is
/// an admin or owner. Sessions are held to the same CSRF rule as the rest of the API.
pub(crate) async fn network(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
) -> Result<Uuid, Response> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let network = match bearer {
        Some(key) => auth::key_network(state, key)
            .await
            .map_err(|_| {
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the key could not be checked",
                )
            })?
            .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "unknown API key"))?,
        None => {
            let Some(named) = headers.get(NETWORK_HEADER) else {
                return Err(error(
                    StatusCode::UNAUTHORIZED,
                    "an API key of a network is needed, or a session and the x-swarm-network header",
                ));
            };
            let id = named
                .to_str()
                .ok()
                .and_then(|v| Uuid::parse_str(v.trim()).ok())
                .ok_or_else(|| {
                    error(
                        StatusCode::BAD_REQUEST,
                        "x-swarm-network is not a network id",
                    )
                })?;
            auth::network_access(state, method, headers, id, Role::Admin)
                .await
                .map_err(|e| match e {
                    AppError::Unauthorized => {
                        error(StatusCode::UNAUTHORIZED, "sign in, or use an API key")
                    }
                    AppError::Forbidden => error(
                        StatusCode::FORBIDDEN,
                        "only the network's admins and owners chat through it, from its own pages or the app",
                    ),
                    AppError::NotFound => error(StatusCode::NOT_FOUND, "no such network"),
                    _ => error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "the session could not be checked",
                    ),
                })?
                .network_id
        }
    };
    if network == PUBLIC_NETWORK {
        return Err(error(
            StatusCode::FORBIDDEN,
            "chat goes only through private networks: on the public one, prompts would reach strangers' devices",
        ));
    }
    Ok(network)
}

/// `GET /v1/models`: the catalog's models some connected device of the network holds.
#[utoipa::path(
    operation_id = "openai_models",
    get,
    path = "/v1/models",
    tag = "openai",
    responses((status = 200, description = "The models the network's connected devices hold, as OpenAI lists them"), (status = 401, description = "No key, or an unknown one"), (status = 403, description = "The public network's token: chat goes only through private networks")),
    security(("api_key" = []))
)]
pub async fn models(State(state): State<AppState>, method: Method, headers: HeaderMap) -> Response {
    let network = match network(&state, &method, &headers).await {
        Ok(n) => n,
        Err(e) => return e,
    };
    let data: Vec<Value> = templates::chat::models()
        .filter(|id| {
            !state
                .connected_with(network, &protocol::templates::code::needs(id))
                .is_empty()
        })
        .map(|id| json!({ "id": id, "object": "model", "created": 0, "owned_by": "swarm" }))
        .collect();
    Json(json!({ "object": "list", "data": data })).into_response()
}

/// `POST /v1/chat/completions`: one chat unit, answered by a device of the network that
/// holds the model; the answer is that device's llama-server's own.
#[utoipa::path(
    operation_id = "openai_chat_completions",
    post,
    path = "/v1/chat/completions",
    tag = "openai",
    request_body(content = serde_json::Value, description = "An OpenAI chat request: model, messages, and tools and the like as they are; stream gives server-sent events"),
    responses((status = 200, description = "The device's answer, as OpenAI's"), (status = 400, description = "An unknown model or an empty request"), (status = 401, description = "No key, or an unknown one"), (status = 403, description = "The public network: chat goes only through private networks"), (status = 502, description = "No device could answer"), (status = 504, description = "No device answered in time")),
    security(("api_key" = []))
)]
pub async fn chat_completions(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let network = match network(&state, &method, &headers).await {
        Ok(n) => n,
        Err(e) => return e,
    };
    if let Err(e) =
        crate::flags::require(&state.db, crate::flags::AI_JOBS, "language-model jobs").await
    {
        return e.into_response();
    }
    let stream = request.get("stream").and_then(Value::as_bool) == Some(true);
    let template = templates::get(chat::ID).expect("the chat template is registered");
    let units = match template.template.split(&request) {
        Ok(u) => u,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let model = templates::chat::model_of(&request).expect("checked by split");
    let needs = protocol::templates::code::needs(model);
    let chain = conversation_chain(model, &request);
    let placing = state.chat_placement.lock().await;
    // Without a preference any device may answer, as before: no reason to refuse.
    let preferred = preferred_device(&state, network, &needs, &chain)
        .await
        .unwrap_or_default();
    let mut new = db::NewJob::new(network, template, &units[0], units.clone(), 1);
    new.conversation = chain.last().cloned();
    new.prefer = preferred.map(|device| (device, PREFER_FOR.as_secs_f64()));
    let job = match db::create_job(&state.db, new).await {
        Ok(j) => j,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the request could not be queued",
            );
        }
    };
    drop(placing);
    state.publish(network, DashboardEvent::JobUpdated { job: job.clone() });

    // Cancelled if the harness hangs up before the answer, so no device answers nobody.
    let pending = Pending::new(state.clone(), job.id);
    let waiter = Waiter::new(state.clone(), network, needs, job.id);
    if stream {
        return streamed(state, job.id, waiter, pending);
    }
    let mut pending = pending;
    let mut waiter = waiter;
    let answer = loop {
        match waiter.poll().await {
            Some(Ok(answer)) => break answer,
            Some(Err((status, message))) => return error(status, message),
            None => tokio::time::sleep(POLL).await,
        }
    };
    pending.disarm();
    // The model refused the request (an unsupported setting, too long a prompt): its
    // answer goes back to the harness as it is.
    if let Some(refusal) = answer.get("error") {
        let status = answer
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|s| StatusCode::from_u16(s as u16).ok())
            .filter(StatusCode::is_client_error)
            .unwrap_or(StatusCode::BAD_REQUEST);
        return (status, Json(json!({ "error": refusal }))).into_response();
    }
    Json(answer).into_response()
}

/// How often a waiting request looks at its job.
const POLL: Duration = Duration::from_millis(100);
/// A comment line this often while a stream waits: proxies keep the connection, and a
/// caller who left is noticed (spec 0033).
const KEEPALIVE: Duration = Duration::from_secs(10);

/// Waits for a chat job's answer: its result, its failure, no device to give it, or the
/// time running out.
struct Waiter {
    state: AppState,
    network: Uuid,
    needs: String,
    job_id: Uuid,
    started: Instant,
    nobody_since: Option<Instant>,
    checked: Instant,
}

impl Waiter {
    fn new(state: AppState, network: Uuid, needs: String, job_id: Uuid) -> Self {
        Self {
            state,
            network,
            needs,
            job_id,
            started: Instant::now(),
            nobody_since: None,
            checked: Instant::now() - FIT_CHECK,
        }
    }

    /// The answer, an error to give, or None while there is neither yet.
    async fn poll(&mut self) -> Option<Result<Value, (StatusCode, String)>> {
        let state = &self.state;
        match db::get_job(&state.db, self.job_id).await {
            Ok(Some(j)) if j.status == JobStatus::Done => {
                return Some(j.result.ok_or((
                    StatusCode::BAD_GATEWAY,
                    "the device returned nothing".into(),
                )));
            }
            Ok(Some(j)) if j.status == JobStatus::Failed => {
                return Some(Err((
                    StatusCode::BAD_GATEWAY,
                    j.error.unwrap_or_else(|| "no device could answer".into()),
                )));
            }
            Ok(_) => {}
            Err(_) => {
                return Some(Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the job could not be read".into(),
                )));
            }
        }
        if self.started.elapsed() > Duration::from_secs(chat::WAIT_SECONDS) {
            return Some(Err((
                StatusCode::GATEWAY_TIMEOUT,
                "no device of the network answered in time".into(),
            )));
        }
        // Nobody connected can answer (no device holds the model, or those that do
        // cannot load it): say so soon rather than after the whole wait.
        if self.checked.elapsed() >= FIT_CHECK {
            self.checked = Instant::now();
            match fit_devices(state, self.network, &self.needs, self.job_id).await {
                Ok(0) => {
                    let since = *self.nobody_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= NOBODY_FOR {
                        return Some(Err((
                            StatusCode::SERVICE_UNAVAILABLE,
                            "no connected device of the network can run this model now".into(),
                        )));
                    }
                }
                Ok(_) => self.nobody_since = None,
                Err(_) => {}
            }
        }
        None
    }
}

/// Stops listening for a job's pieces when its stream ends, however it ends.
struct Listening(AppState, Uuid);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.stop_partials(self.1);
    }
}

/// The answer as server-sent events (spec 0033): the pieces as the device writes them,
/// then what they did not carry, then `[DONE]`.
fn streamed(state: AppState, job_id: Uuid, mut waiter: Waiter, pending: Pending) -> Response {
    let mut pieces = state.listen_partials(job_id);
    let listening = Listening(state, job_id);
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(256);
    tokio::spawn(async move {
        // The whole guard moves here (not just its flag): it cancels the job when this
        // task ends early because the caller left.
        let mut pending = pending;
        let _listening = listening;
        let id = format!("chatcmpl-{}", job_id.simple());
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let chunk = |delta: Value, finish: Value| {
            let c = json!({"id": id, "object": "chat.completion.chunk", "created": created,
                "model": "", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
            format!("data: {c}\n\n")
        };
        // The caller sees at once that the request is taken.
        if tx
            .send(chunk(
                json!({"role": "assistant", "content": ""}),
                Value::Null,
            ))
            .await
            .is_err()
        {
            return;
        }
        let mut sent = Streamed::default();
        let mut poll = tokio::time::interval(POLL);
        let mut alive =
            tokio::time::interval_at(tokio::time::Instant::now() + KEEPALIVE, KEEPALIVE);
        let end = loop {
            tokio::select! {
                Some(delta) = pieces.recv() => {
                    sent.add(&delta);
                    if tx.send(chunk(delta, Value::Null)).await.is_err() {
                        return; // the caller left: `pending` cancels the job
                    }
                }
                _ = alive.tick() => {
                    if tx.send(": waiting for the device\n\n".into()).await.is_err() {
                        return;
                    }
                }
                _ = poll.tick() => {
                    if let Some(end) = waiter.poll().await {
                        break end;
                    }
                }
            }
        };
        pending.armed = false;
        // Pieces that came in with the result.
        while let Ok(delta) = pieces.try_recv() {
            sent.add(&delta);
            let _ = tx.send(chunk(delta, Value::Null)).await;
        }
        let last = match end {
            Ok(answer) if answer.get("error").is_some() => {
                format!(
                    "data: {}\n\ndata: [DONE]\n\n",
                    json!({ "error": answer["error"] })
                )
            }
            Ok(answer) => as_events(&answer, &sent),
            Err((_, message)) => format!(
                "data: {}\n\ndata: [DONE]\n\n",
                json!({"error": {"message": message, "type": "server_error"}})
            ),
        };
        let _ = tx.send(last).await;
    });
    let body = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|s| (Ok::<_, std::convert::Infallible>(s), rx))
    });
    (
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        axum::body::Body::from_stream(body),
    )
        .into_response()
}

/// What the pieces of a stream have carried so far.
#[derive(Debug, Default)]
struct Streamed {
    content: String,
    reasoning: String,
}

impl Streamed {
    fn add(&mut self, delta: &Value) {
        if let Some(t) = delta.get("content").and_then(Value::as_str) {
            self.content.push_str(t);
        }
        if let Some(t) = delta.get("reasoning_content").and_then(Value::as_str) {
            self.reasoning.push_str(t);
        }
    }
}

/// The part of `whole` the stream has not shown yet: the rest after what it showed, or
/// nothing when it showed something else (a stream is a preview; the result is the
/// answer).
fn rest<'a>(whole: &'a str, shown: &str) -> Option<&'a str> {
    if shown.is_empty() {
        Some(whole)
    } else {
        whole.strip_prefix(shown).filter(|r| !r.is_empty())
    }
}

/// How long only the preferred device may take a chat request (spec 0027).
const PREFER_FOR: Duration = Duration::from_secs(10);

/// Chain hashes of a request's messages: `[h1, …, hn]`, hᵢ covering the model and the
/// first i messages. A later turn of the same conversation begins with the same ones.
fn conversation_chain(model: &str, request: &Value) -> Vec<String> {
    let mut h: [u8; 32] = Sha256::digest(model.as_bytes()).into();
    let messages = request
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    messages
        .iter()
        .map(|m| {
            let mut next = Sha256::new();
            next.update(h);
            next.update(serde_json::to_vec(m).unwrap_or_default());
            h = next.finalize().into();
            hex::encode(h)
        })
        .collect()
}

/// A device's standing for a new conversation: fewer model units out first, then the
/// faster (unmeasured last), then the device's id, for a stable order.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    device: Uuid,
    busy: i64,
    speed: Option<f64>,
}

/// Who answered this conversation's previous turn: of `earlier` answers (newest first) by
/// connected `devices`, the one to the longest beginning of `chain`; the newest of
/// several, as the same task given twice begins two conversations alike.
fn previous_turn(earlier: &[(String, Uuid)], chain: &[String], devices: &[Uuid]) -> Option<Uuid> {
    let mut best: Option<(usize, Uuid)> = None;
    for (hash, device) in earlier.iter().filter(|(_, d)| devices.contains(d)) {
        if let Some(at) = chain.iter().position(|h| h == hash)
            && best.is_none_or(|(longest, _)| at > longest)
        {
            best = Some((at, *device));
        }
    }
    best.map(|(_, device)| device)
}

/// The least busy; on a tie one not measured yet, so that every device is measured once
/// (last, a fast one would never be, once a slow one had answered); then the fastest.
fn least_busy(candidates: &[Candidate]) -> Option<Uuid> {
    candidates
        .iter()
        .min_by(|a, b| {
            a.busy
                .cmp(&b.busy)
                .then_with(|| match (a.speed, b.speed) {
                    (Some(x), Some(y)) => y.total_cmp(&x),
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (None, None) => std::cmp::Ordering::Equal,
                })
                .then_with(|| a.device.cmp(&b.device))
        })
        .map(|c| c.device)
}

/// The device that should answer: the one that answered this conversation's latest
/// turn, if it is still connected; else the least busy of those connected.
async fn preferred_device(
    state: &AppState,
    network: Uuid,
    needs: &str,
    chain: &[String],
) -> sqlx::Result<Option<Uuid>> {
    let mut connected = state.connected_devices_with(network, needs);
    // Paused devices answer nothing.
    let paused: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM devices WHERE id = ANY($1) AND paused")
            .bind(connected.iter().map(|(_, d)| *d).collect::<Vec<_>>())
            .fetch_all(&state.db)
            .await?;
    connected.retain(|(_, d)| !paused.contains(d));
    if connected.is_empty() {
        return Ok(None);
    }
    let devices: Vec<Uuid> = connected.iter().map(|(_, d)| *d).collect();
    // Earlier turns: requests whose messages this one begins with.
    if chain.len() > 1 {
        let earlier: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT j.conversation, w.device_id FROM jobs j
             JOIN units u ON u.job_id = j.id
             JOIN leases l ON l.unit_id = u.id AND l.completed_at IS NOT NULL
             JOIN workers w ON w.id = l.worker_id
             WHERE j.network_id = $1 AND j.template = 'chat' AND j.status = 'done'
               AND j.conversation = ANY($2) AND j.created_at > now() - interval '1 hour'
               AND w.device_id IS NOT NULL
             ORDER BY j.created_at DESC",
        )
        .bind(network)
        .bind(&chain[..chain.len() - 1])
        .fetch_all(&state.db)
        .await?;
        if let Some(device) = previous_turn(&earlier, chain, &devices) {
            return Ok(Some(device));
        }
    }
    // A new conversation: the least busy device, then the fastest.
    let workers: Vec<Uuid> = connected.iter().map(|(w, _)| *w).collect();
    let busy: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT l.worker_id, count(*) FROM leases l
         JOIN units u ON u.id = l.unit_id JOIN jobs j ON j.id = u.job_id
         WHERE l.worker_id = ANY($1) AND l.completed_at IS NULL AND l.released_at IS NULL
           AND j.needs LIKE 'model:%'
         GROUP BY l.worker_id",
    )
    .bind(&workers)
    .fetch_all(&state.db)
    .await?;
    // Requests already promised to a device and not yet taken count as its work too, so
    // two conversations arriving together go to two devices.
    let promised: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT prefer_device, count(*) FROM jobs
         WHERE network_id = $1 AND template = 'chat' AND status = 'queued'
           AND prefer_device = ANY($2) AND prefer_until > now()
         GROUP BY prefer_device",
    )
    .bind(network)
    .bind(&devices)
    .fetch_all(&state.db)
    .await?;
    let candidates: Vec<Candidate> = connected
        .iter()
        .map(|(worker, device)| Candidate {
            device: *device,
            busy: busy
                .iter()
                .find(|(w, _)| w == worker)
                .map_or(0, |(_, n)| *n)
                + promised
                    .iter()
                    .find(|(d, _)| d == device)
                    .map_or(0, |(_, n)| *n),
            speed: state.chat_speed(*device),
        })
        .collect();
    Ok(least_busy(&candidates))
}

/// How often the endpoint checks that a device can still answer, and how long none may.
const FIT_CHECK: Duration = Duration::from_secs(2);
const NOBODY_FOR: Duration = Duration::from_secs(10);

/// Connected devices of the network that hold the model and are not unfit for the job.
async fn fit_devices(
    state: &AppState,
    network: Uuid,
    needs: &str,
    job_id: Uuid,
) -> sqlx::Result<i64> {
    let connected = state.connected_with(network, needs);
    if connected.is_empty() {
        return Ok(0);
    }
    sqlx::query_scalar(
        "SELECT count(*) FROM workers w JOIN devices d ON d.id = w.device_id
         WHERE w.id = ANY($1) AND NOT ($2 = ANY(w.unfit_jobs)) AND NOT d.paused",
    )
    .bind(&connected)
    .bind(job_id)
    .fetch_one(&state.db)
    .await
}

/// A job a caller is still waiting for (a chat answer, an MCP tool's verdicts);
/// cancelled when dropped armed (the caller hung up, or the wait ended without it).
pub(crate) struct Pending {
    state: AppState,
    job_id: Uuid,
    armed: bool,
}

impl Pending {
    pub(crate) fn new(state: AppState, job_id: Uuid) -> Self {
        Self {
            state,
            job_id,
            armed: true,
        }
    }

    /// The caller has what it waited for: nothing to cancel.
    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if self.armed {
            let (state, job_id) = (self.state.clone(), self.job_id);
            tokio::spawn(async move {
                if let Ok(Some(job)) = db::cancel_job(&state.db, job_id).await {
                    // The device writing the answer stops (spec 0029).
                    crate::ws::stop_job_copies(&state, job_id).await;
                    state.publish(job.network_id, DashboardEvent::JobUpdated { job });
                }
            });
        }
    }
}

/// A whole answer as server-sent events: one chunk with the full message, then `[DONE]`.
fn as_events(answer: &Value, sent: &Streamed) -> String {
    let choices: Vec<Value> = answer
        .get("choices")
        .and_then(Value::as_array)
        .map(|choices| {
            choices
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let message = c.get("message").cloned().unwrap_or(json!({}));
                    let mut delta = json!({ "role": "assistant" });
                    // The first choice's text, less what the pieces already showed.
                    let shown = |key: &str, so_far: &str| {
                        let whole = message.get(key)?;
                        match (whole.as_str(), i) {
                            (Some(text), 0) => rest(text, so_far).map(|r| json!(r)),
                            _ => Some(whole.clone()),
                        }
                    };
                    if let Some(content) = shown("content", &sent.content) {
                        delta["content"] = content;
                    }
                    if let Some(reasoning) = shown("reasoning_content", &sent.reasoning) {
                        delta["reasoning_content"] = reasoning;
                    }
                    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                        // Streamed tool calls carry their index.
                        let calls: Vec<Value> = calls
                            .iter()
                            .enumerate()
                            .map(|(n, call)| {
                                let mut call = call.clone();
                                call["index"] = json!(n);
                                call
                            })
                            .collect();
                        delta["tool_calls"] = json!(calls);
                    }
                    json!({
                        "index": c.get("index").cloned().unwrap_or(json!(i)),
                        "delta": delta,
                        "finish_reason": c.get("finish_reason").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut chunk = json!({
        "id": answer.get("id").cloned().unwrap_or(json!("chatcmpl-swarm")),
        "object": "chat.completion.chunk",
        "created": answer.get("created").cloned().unwrap_or(json!(0)),
        "model": answer.get("model").cloned().unwrap_or(json!("")),
        "choices": choices,
    });
    if let Some(usage) = answer.get("usage") {
        chunk["usage"] = usage.clone();
    }
    // llama-server's speed figures, for callers that show them (the app).
    if let Some(timings) = answer.get("timings") {
        chunk["timings"] = timings.clone();
    }
    format!("data: {chunk}\n\ndata: [DONE]\n\n")
}

/// A chat request of Рояк's own (spec 0034: diagnosing a device's fault, summarising a
/// network's health), answered by a device of `network` with one of the catalog's models:
/// the first model some connected device holds, preferring devices other than `avoid`.
/// The answer as llama-server gives it, or why there is none within `wait`.
pub(crate) async fn ask(
    state: &AppState,
    network: Uuid,
    avoid: Option<Uuid>,
    request: impl Fn(&str) -> Value,
    wait: Duration,
) -> Result<(Value, String), String> {
    crate::flags::require(&state.db, crate::flags::AI_JOBS, "language-model jobs")
        .await
        .map_err(|_| "language-model jobs are turned off".to_owned())?;
    let mut chosen = None;
    for model in templates::chat::models() {
        let needs = protocol::templates::code::needs(model);
        let devices = state.connected_devices_with(network, &needs);
        let others: Vec<Uuid> = devices
            .iter()
            .map(|(_, d)| *d)
            .filter(|d| Some(*d) != avoid)
            .collect();
        if let Some(device) = others.first() {
            chosen = Some((model, needs, *device));
            break;
        }
    }
    let Some((model, needs, device)) = chosen else {
        return Err("no other device of the network has a language model now".into());
    };
    let request = request(model);
    let template = templates::get(chat::ID).expect("the chat template is registered");
    let units = template.template.split(&request)?;
    let mut new = db::NewJob::new(network, template, &units[0], units.clone(), 1);
    new.prefer = Some((device, PREFER_FOR.as_secs_f64()));
    let job = db::create_job(&state.db, new)
        .await
        .map_err(|_| "the request could not be queued".to_owned())?;
    state.publish(network, DashboardEvent::JobUpdated { job: job.clone() });
    let mut pending = Pending {
        state: state.clone(),
        job_id: job.id,
        armed: true,
    };
    let mut waiter = Waiter::new(state.clone(), network, needs, job.id);
    let started = Instant::now();
    let answer = loop {
        if started.elapsed() > wait {
            return Err(format!("no answer in {} s", wait.as_secs()));
        }
        match waiter.poll().await {
            Some(Ok(answer)) => break answer,
            Some(Err((_, message))) => return Err(message),
            None => tokio::time::sleep(POLL).await,
        }
    };
    pending.armed = false;
    if let Some(e) = answer.get("error") {
        return Err(format!("the model refused: {e}"));
    }
    Ok((answer, model.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_turn_begins_with_the_earlier_turns_chain() {
        let first = json!({"messages": [{"role": "system", "content": "s"},
                                         {"role": "user", "content": "u"}]});
        let later = json!({"messages": [{"role": "system", "content": "s"},
                                         {"role": "user", "content": "u"},
                                         {"role": "assistant", "content": "a"},
                                         {"role": "tool", "content": "t"}]});
        let (a, b) = (
            conversation_chain("m", &first),
            conversation_chain("m", &later),
        );
        assert_eq!(b.len(), 4);
        assert_eq!(&b[..2], &a[..]);
        assert_ne!(
            conversation_chain("other", &first),
            a,
            "another model, another chain"
        );
        let edited = json!({"messages": [{"role": "system", "content": "S"},
                                          {"role": "user", "content": "u"}]});
        assert_ne!(conversation_chain("m", &edited)[1], a[1]);
    }

    #[test]
    fn a_new_conversation_goes_to_the_least_busy_then_the_fastest() {
        let d = |n: u128| Uuid::from_u128(n);
        let c = |device, busy, speed| Candidate {
            device: d(device),
            busy,
            speed,
        };
        assert_eq!(
            least_busy(&[c(1, 1, Some(40.0)), c(2, 0, Some(5.0))]),
            Some(d(2))
        );
        assert_eq!(
            least_busy(&[c(1, 0, Some(5.0)), c(2, 0, Some(40.0))]),
            Some(d(2))
        );
        // One not measured yet goes first, but not when it is busier.
        assert_eq!(least_busy(&[c(1, 0, Some(5.0)), c(2, 0, None)]), Some(d(2)));
        assert_eq!(least_busy(&[c(1, 0, Some(5.0)), c(2, 1, None)]), Some(d(1)));
        assert_eq!(least_busy(&[c(2, 0, None), c(1, 0, None)]), Some(d(1)));
        assert_eq!(least_busy(&[]), None);
    }

    #[test]
    fn a_turn_goes_to_the_newest_of_the_longest_earlier_ones() {
        let d = Uuid::from_u128;
        let chain: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
        let e = |h: &str, n| (h.to_owned(), d(n));
        // Two conversations that began alike: the newer answer's device holds this one.
        let earlier = [e("b", 1), e("b", 2)];
        assert_eq!(previous_turn(&earlier, &chain, &[d(1), d(2)]), Some(d(1)));
        // A longer beginning wins, even an older one.
        let earlier = [e("b", 1), e("c", 2)];
        assert_eq!(previous_turn(&earlier, &chain, &[d(1), d(2)]), Some(d(2)));
        // Unless its device has left.
        assert_eq!(previous_turn(&earlier, &chain, &[d(1)]), Some(d(1)));
        assert_eq!(previous_turn(&[e("z", 1)], &chain, &[d(1)]), None);
    }

    #[test]
    fn a_whole_answer_streams_as_one_chunk_and_done() {
        let answer = json!({"id": "x", "created": 1, "model": "m", "choices": [{"index": 0,
            "message": {"role": "assistant", "content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "run", "arguments": "{}"}}]},
            "finish_reason": "tool_calls"}], "usage": {"total_tokens": 9}});
        let events = as_events(&answer, &Streamed::default());
        let lines: Vec<&str> = events.lines().filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], "data: [DONE]");
        let chunk: Value = serde_json::from_str(lines[0].strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(chunk["object"], "chat.completion.chunk");
        assert_eq!(chunk["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(chunk["choices"][0]["delta"]["tool_calls"][0]["index"], 0);
        assert_eq!(
            chunk["choices"][0]["delta"]["tool_calls"][0]["function"]["name"],
            "run"
        );
        assert_eq!(chunk["usage"]["total_tokens"], 9);
    }
}
