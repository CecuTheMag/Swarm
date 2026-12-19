//! The harness's tests on the swarm (spec 0027, layer 2): an MCP server at `POST /v1/mcp`
//! whose tool `run_tests` runs several versions of a solution at once, each on two of the
//! network's sandboxes that must agree. Streamable HTTP with JSON answers and no session:
//! each request stands alone. Same keys and rule as `/v1/chat/completions`: private
//! networks only.

use crate::{auth, db, networks, openai, state::AppState};
use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use protocol::{
    CreateJob, JobStatus,
    api::Role,
    templates::pytest::{self, JobResult},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// MCP versions this server speaks, newest first; a client asking for another gets the
/// newest and decides.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// Versions of a solution one call may try.
pub const MAX_SOLUTIONS: usize = 16;
/// Computers that must agree on each version's verdict, at least.
const MIN_CHECKS: u32 = 2;
/// How long a call waits for its verdicts.
const WAIT: Duration = Duration::from_secs(300);
/// How long a call waits while too few devices with the sandbox are connected.
const FEW_FOR: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(200);

const INSTRUCTIONS: &str = "Рояк runs your tests on the computers of your network, in a \
sandbox. Call run_tests with one or more versions of solution.py and a test file: the \
versions run at the same time on different computers, and every result is computed by two \
of them and compared, so a verdict is not one machine's word.";

fn reply(id: &Value, result: Value) -> Response {
    Json(json!({"jsonrpc": "2.0", "id": id, "result": result})).into_response()
}

fn rpc_error(id: &Value, code: i64, message: impl Into<String>) -> Response {
    Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}}))
        .into_response()
}

/// A tool's failure, for the model to read (MCP's `isError`), not a protocol error.
fn tool_error(id: &Value, message: impl Into<String>) -> Response {
    reply(
        id,
        json!({"content": [{"type": "text", "text": message.into()}], "isError": true}),
    )
}

fn tools() -> Value {
    json!([{
        "name": "run_tests",
        "title": "Run tests on the swarm",
        "description": "Runs a test file against one or more versions of solution.py at the same time, each version on two computers of the network that must agree. The tests see the solution's names (no import needed) and are plain functions named test_*. Returns, per version, the tests passed, whether it is solved and each failing test's message. Use several versions to try alternatives in one call.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "solutions": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 1,
                    "maxItems": MAX_SOLUTIONS,
                    "description": "Versions of solution.py, Python source, standard library only."
                },
                "tests": {
                    "type": "string",
                    "description": "Python source with test_* functions using assert."
                }
            },
            "required": ["solutions", "tests"]
        },
        "annotations": {"readOnlyHint": true, "openWorldHint": false}
    }, {
        "name": "build_module",
        "title": "Build a module with the swarm",
        "description": "Has the network's computers build a Python module together: a model plans it in parts, the parts are written at the same time on different computers, each checked by two others, then merged and tested as a whole (one repair if the whole fails). Give the goal in words and, if you have them, the tests the module must pass. Takes minutes. Returns the module, whether it passes, and which computer wrote and checked each part.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "goal": {"type": "string", "description": "What the module must do, in words."},
                "tests": {"type": "string", "description": "Optional: Python test_* functions the finished module must pass."}
            },
            "required": ["goal"]
        },
        "annotations": {"readOnlyHint": true, "openWorldHint": false}
    }])
}

/// `POST /v1/mcp`: one JSON-RPC message.
#[utoipa::path(
    operation_id = "mcp",
    post,
    path = "/v1/mcp",
    tag = "openai",
    request_body(content = serde_json::Value, description = "One MCP JSON-RPC message: initialize, ping, tools/list or tools/call (run_tests)"),
    responses((status = 200, description = "The JSON-RPC answer"), (status = 202, description = "A notification, acknowledged"), (status = 401, description = "No key, or an unknown one"), (status = 403, description = "The public network, or another site's page")),
    security(("api_key" = []))
)]
pub async fn post(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !same_origin(&headers) {
        return (
            StatusCode::FORBIDDEN,
            "another site's page may not call this",
        )
            .into_response();
    }
    let network = match openai::network(&state, &method, &headers).await {
        Ok(n) => n,
        Err(e) => return e,
    };
    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
        return rpc_error(&Value::Null, -32700, "not JSON");
    };
    if !message.is_object() {
        return rpc_error(&Value::Null, -32600, "one JSON-RPC message per request");
    }
    let id = message.get("id").cloned();
    let Some(name) = message.get("method").and_then(Value::as_str) else {
        // A response or something else from the client: nothing is owed.
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(id) = id.filter(|i| !i.is_null()) else {
        // A notification (`notifications/initialized` and the like).
        return StatusCode::ACCEPTED.into_response();
    };
    let params = message.get("params").cloned().unwrap_or(json!({}));
    match name {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS
                .iter()
                .find(|v| Some(**v) == asked)
                .unwrap_or(&VERSIONS[0]);
            reply(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "swarm", "title": "Рояк", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => reply(&id, json!({})),
        "tools/list" => reply(&id, json!({"tools": tools()})),
        "tools/call" => {
            let tool = params.get("name").and_then(Value::as_str);
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match tool {
                Some("run_tests") => {
                    run_tests(&state, &method, &headers, network, &id, &args).await
                }
                Some("build_module") => build_module(&state, network, &id, &args).await,
                other => rpc_error(&id, -32602, format!("no tool {:?}", other.unwrap_or(""))),
            }
        }
        other => rpc_error(&id, -32601, format!("no method {other:?}")),
    }
}

/// MCP's rule against DNS rebinding: an `Origin`, when there is one, must be this host.
fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let origin_host = origin
        .to_str()
        .ok()
        .and_then(|o| o.split_once("://").map(|(_, rest)| rest));
    matches!((origin_host, host), (Some(o), Some(h)) if o.eq_ignore_ascii_case(h))
}

/// `run_tests`: a `pytest` job of the caller's network, one task per version, waited for.
async fn run_tests(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    network: Uuid,
    id: &Value,
    args: &Value,
) -> Response {
    let solutions: Vec<String> = match args.get("solutions") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect(),
        // One version given as a string is one version.
        Some(Value::String(one)) => vec![one.clone()],
        _ => Vec::new(),
    };
    let tests = args.get("tests").and_then(Value::as_str).unwrap_or("");
    if solutions.is_empty() || solutions.len() > MAX_SOLUTIONS {
        return tool_error(
            id,
            format!("give solutions: 1 to {MAX_SOLUTIONS} versions of solution.py as strings"),
        );
    }
    if tests.trim().is_empty() {
        return tool_error(id, "give tests: Python source with test_* functions");
    }
    let tasks: Vec<Value> = solutions
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"id": format!("{}", i + 1), "solution": s, "tests": tests}))
        .collect();
    // The same access as starting a job from the console with this key or session.
    let access = match auth::network_access(state, method, headers, network, Role::Admin).await {
        Ok(a) => a,
        Err(_) => return tool_error(id, "this key may not start jobs in its network"),
    };
    let body = CreateJob {
        template: pytest::ID.into(),
        params: json!({ "tasks": tasks }),
        // Two computers that agree at least, whatever this coordinator's own setting:
        // the tool says so to the model.
        quorum: Some(
            state
                .config
                .redundancy
                .clamp(MIN_CHECKS, crate::catalog::MAX_QUORUM),
        ),
        public: None,
    };
    let job = match networks::start_job(state, &access, &body).await {
        Ok(j) => j,
        Err(e) => return tool_error(id, format!("the tests could not be queued: {e}")),
    };
    let mut pending = openai::Pending::new(state.clone(), job.id);
    let started = Instant::now();
    let mut few_since: Option<Instant> = None;
    loop {
        match db::get_job(&state.db, job.id).await {
            Ok(Some(j)) if j.status == JobStatus::Done => {
                pending.disarm();
                let Some(result) = j.result else {
                    return tool_error(id, "the job finished without a result");
                };
                return verdicts(id, &result, j.quorum);
            }
            Ok(Some(j)) if j.status == JobStatus::Failed => {
                pending.disarm();
                return tool_error(
                    id,
                    format!(
                        "the tests could not be run: {}",
                        j.error.unwrap_or_default()
                    ),
                );
            }
            Ok(_) => {}
            Err(_) => return tool_error(id, "the job could not be read"),
        }
        if started.elapsed() > WAIT {
            return tool_error(
                id,
                "the network's computers did not finish the tests in time",
            );
        }
        let able = sandboxes(state, network).await.unwrap_or(0);
        if able < i64::from(job.quorum) {
            let since = *few_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= FEW_FOR {
                return tool_error(
                    id,
                    format!(
                        "each result needs {} computers with the Python sandbox, and {able} of the network's are connected now",
                        job.quorum
                    ),
                );
            }
        } else {
            few_since = None;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Connected devices of the network with the sandbox that are not paused.
async fn sandboxes(state: &AppState, network: Uuid) -> sqlx::Result<i64> {
    let connected = state.connected_with(network, pytest::NEEDS);
    if connected.is_empty() {
        return Ok(0);
    }
    sqlx::query_scalar(
        "SELECT count(*) FROM workers w JOIN devices d ON d.id = w.device_id
         WHERE w.id = ANY($1) AND NOT d.paused",
    )
    .bind(&connected)
    .fetch_one(&state.db)
    .await
}

/// The verdicts as text for the model and as structured content.
fn verdicts(id: &Value, result: &Value, quorum: u32) -> Response {
    let Ok(r) = serde_json::from_value::<JobResult>(result.clone()) else {
        return tool_error(id, "the job's result could not be read");
    };
    let mut text = format!(
        "{} of {} versions pass every test (each checked by {quorum} computers that agreed).\n",
        r.solved,
        r.tasks.len()
    );
    for t in &r.tasks {
        text.push_str(&format!(
            "\nVersion {}: {}/{} tests passed{}",
            t.id,
            t.passed,
            t.total,
            if t.solved { ", solved" } else { "" }
        ));
        if t.ended != "exited" {
            text.push_str(&format!(" (the run ended: {})", t.ended));
        }
        text.push('\n');
        for o in t.results.iter().filter(|o| o.outcome != "pass") {
            let message: String = o.message.chars().take(600).collect();
            text.push_str(&format!("  {} {}: {}\n", o.outcome, o.name, message.trim()));
        }
    }
    reply(
        id,
        json!({
            "content": [{"type": "text", "text": text}],
            "structuredContent": {"solved": r.solved, "checked_by": quorum, "versions": r.tasks},
            "isError": false,
        }),
    )
}

/// How long `build_module` waits for its run.
const BUILD_WAIT: Duration = Duration::from_secs(900);

/// Cancels a team run when dropped armed: the caller hung up or the wait ended.
struct PendingRun {
    state: AppState,
    run: Uuid,
    armed: bool,
}

impl Drop for PendingRun {
    fn drop(&mut self) {
        if self.armed {
            let (state, run) = (self.state.clone(), self.run);
            tokio::spawn(async move {
                let _ = crate::team::cancel(&state, run).await;
            });
        }
    }
}

/// `build_module`: a team run (spec 0035) with a model the network's computers hold.
async fn build_module(state: &AppState, network: Uuid, id: &Value, args: &Value) -> Response {
    let goal = args.get("goal").and_then(Value::as_str).unwrap_or("");
    let tests = args
        .get("tests")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
        .map(str::to_owned);
    let model = crate::templates::chat::models().find(|m| {
        !state
            .connected_with(network, &protocol::templates::code::needs(m))
            .is_empty()
    });
    let Some(model) = model else {
        return tool_error(
            id,
            "no connected computer of the network holds a model to plan and write with",
        );
    };
    let body = protocol::api::CreateTeam {
        model: model.to_owned(),
        goal: goal.to_owned(),
        tests,
    };
    let run = match crate::team::start(state, network, body).await {
        Ok(r) => r,
        Err(e) => return tool_error(id, format!("the build could not start: {e}")),
    };
    let mut pending = PendingRun {
        state: state.clone(),
        run: run.id,
        armed: true,
    };
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(Some(now)) = crate::team::get(&state.db, run.id).await else {
            return tool_error(id, "the build could not be read");
        };
        match (now.status, now.result) {
            (protocol::api::TeamStatus::Done, Some(result)) => {
                pending.armed = false;
                return built(id, &result);
            }
            (protocol::api::TeamStatus::Failed, _) => {
                pending.armed = false;
                return tool_error(
                    id,
                    format!("the build failed: {}", now.error.unwrap_or_default()),
                );
            }
            _ => {}
        }
        if started.elapsed() > BUILD_WAIT {
            return tool_error(id, "the build did not finish in time; it was cancelled");
        }
    }
}

/// A team run's result as text for the model and as structured content.
fn built(id: &Value, r: &protocol::api::TeamResult) -> Response {
    let mut text = format!(
        "{} {} of {} tests of the whole module pass{}. {} computers took part.\n\nParts:\n",
        if r.solved { "Done:" } else { "Not solved:" },
        r.passed,
        r.total,
        if r.repaired { " after one repair" } else { "" },
        r.computers
    );
    for p in &r.parts {
        text.push_str(&format!(
            "- {} (wave {}): written by {}, checked by {}; {}/{} checks passed{}\n",
            p.name,
            p.wave,
            if p.written_by.is_empty() {
                "?"
            } else {
                &p.written_by
            },
            if p.checked_by.is_empty() {
                "?".to_owned()
            } else {
                p.checked_by.join(" and ")
            },
            p.passed,
            p.total,
            if p.rewritten { ", written twice" } else { "" }
        ));
    }
    for f in &r.failures {
        let m: String = f.message.chars().take(400).collect();
        text.push_str(&format!("  {} {}: {}\n", f.outcome, f.name, m.trim()));
    }
    text.push_str(&format!(
        "\nThe module (solution.py):\n```python\n{}```\n",
        r.module
    ));
    reply(
        id,
        json!({
            "content": [{"type": "text", "text": text}],
            "structuredContent": r,
            "isError": false,
        }),
    )
}
