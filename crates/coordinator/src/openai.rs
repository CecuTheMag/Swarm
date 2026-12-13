//! An OpenAI-compatible door for agent harnesses (spec 0027): `GET /v1/models` and
//! `POST /v1/chat/completions`, answered by the devices of the caller's network that hold
//! the model. Private networks only: a prompt goes to the device that answers it.

use crate::{
    auth::{self, PUBLIC_NETWORK},
    db,
    state::AppState,
    templates,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use protocol::{DashboardEvent, JobStatus, templates::chat};
use serde_json::{Value, json};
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

/// The private network the request's API key belongs to.
async fn network(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| {
            error(
                StatusCode::UNAUTHORIZED,
                "an API key of a network is needed",
            )
        })?;
    let network = auth::key_network(state, key)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the key could not be checked",
            )
        })?
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "unknown API key"))?;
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
pub async fn models(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let network = match network(&state, &headers).await {
        Ok(n) => n,
        Err(e) => return e,
    };
    let held: Vec<String> = match sqlx::query_scalar(
        "SELECT DISTINCT unnest(capabilities) FROM workers
         WHERE network_id = $1 AND disconnected_at IS NULL",
    )
    .bind(network)
    .fetch_all(&state.db)
    .await
    {
        Ok(h) => h,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the devices could not be read",
            );
        }
    };
    let data: Vec<Value> = templates::chat::models()
        .filter(|id| held.contains(&protocol::templates::code::needs(id)))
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
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let network = match network(&state, &headers).await {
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
    let job = match db::create_job(
        &state.db,
        db::NewJob::new(network, template, &units[0], units.clone(), 1),
    )
    .await
    {
        Ok(j) => j,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the request could not be queued",
            );
        }
    };
    state.publish(network, DashboardEvent::JobUpdated { job: job.clone() });

    let started = Instant::now();
    let answer = loop {
        match db::get_job(&state.db, job.id).await {
            Ok(Some(j)) if j.status == JobStatus::Done => match j.result {
                Some(result) => break result,
                None => return error(StatusCode::BAD_GATEWAY, "the device returned nothing"),
            },
            Ok(Some(j)) if j.status == JobStatus::Failed => {
                return error(
                    StatusCode::BAD_GATEWAY,
                    j.error.unwrap_or_else(|| "no device could answer".into()),
                );
            }
            Ok(_) => {}
            Err(_) => {
                return error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the job could not be read",
                );
            }
        }
        if started.elapsed() > Duration::from_secs(chat::WAIT_SECONDS) {
            let _ = db::cancel_job(&state.db, job.id).await;
            return error(
                StatusCode::GATEWAY_TIMEOUT,
                "no device of the network answered in time: is one holding the model connected?",
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    if stream {
        (
            [
                (header::CONTENT_TYPE, "text/event-stream"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            as_events(&answer),
        )
            .into_response()
    } else {
        Json(answer).into_response()
    }
}

/// A whole answer as server-sent events: one chunk with the full message, then `[DONE]`.
fn as_events(answer: &Value) -> String {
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
                    if let Some(content) = message.get("content") {
                        delta["content"] = content.clone();
                    }
                    if let Some(reasoning) = message.get("reasoning_content") {
                        delta["reasoning_content"] = reasoning.clone();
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
    format!("data: {chunk}\n\ndata: [DONE]\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_answer_streams_as_one_chunk_and_done() {
        let answer = json!({"id": "x", "created": 1, "model": "m", "choices": [{"index": 0,
            "message": {"role": "assistant", "content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "run", "arguments": "{}"}}]},
            "finish_reason": "tool_calls"}], "usage": {"total_tokens": 9}});
        let events = as_events(&answer);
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
