//! The account the app is signed in with (spec 0031): the site's own sessions, with this
//! side of the app as the HTTP client. It sends the coordinator's own `Origin`, as the
//! site's pages do (the CSRF check asks it of changes made on a session), and keeps the
//! session token in the system's credential store, never in the web view or a file.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::task::AbortHandle;

const KEYCHAIN_SERVICE: &str = "org.swarmrelay.desktop";
const KEYCHAIN_USER: &str = "session";
const COOKIE: &str = "swarm_session";

/// How long one chat turn may take: the coordinator waits up to 600 s for a device.
const CHAT_TIMEOUT: Duration = Duration::from_secs(660);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Saved {
    server: String,
    token: String,
}

/// Where the app is signed in, for the interface.
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub server: String,
    pub me: Value,
}

fn saved() -> &'static Mutex<Option<Saved>> {
    static S: OnceLock<Mutex<Option<Saved>>> = OnceLock::new();
    S.get_or_init(|| {
        let loaded = keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER)
            .ok()
            .and_then(|e| e.get_password().ok())
            .and_then(|s| serde_json::from_str(&s).ok());
        Mutex::new(loaded)
    })
}

fn keep(s: Option<&Saved>) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER).map_err(|e| e.to_string())?;
    match s {
        Some(s) => entry
            .set_password(&serde_json::to_string(s).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string()),
        None => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

fn client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("swarm-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("a TLS client")
}

/// A coordinator's address as typed: `https://host[:port]`, or plain `http` on this
/// machine (development). Nothing after the host.
/// Whether an address's host (and port) is this computer itself, where `http` is safe.
pub fn this_computer(host: &str) -> bool {
    let name = host.split_once(':').map_or(host, |(name, _)| name);
    name == "127.0.0.1" || name == "localhost"
}

pub fn server_origin(text: &str) -> Result<String, String> {
    let t = text.trim().trim_end_matches('/');
    let (scheme, host) = t
        .split_once("://")
        .ok_or_else(|| "the address starts with https://".to_string())?;
    if host.is_empty() || host.contains(['/', '@', ' ', '?', '#']) {
        return Err("only the address of the server, e.g. https://swarmrelay.duckdns.org".into());
    }
    let local = this_computer(host);
    match scheme {
        "https" => Ok(format!("https://{host}")),
        "http" if local => Ok(format!("http://{host}")),
        _ => Err("only https:// addresses".into()),
    }
}

/// What the coordinator said, as the interface shows it.
async fn answer(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if status.is_success() {
        if text.is_empty() {
            return Ok(Value::Null);
        }
        return serde_json::from_str(&text).map_err(|e| e.to_string());
    }
    let message = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .and_then(|m| m.as_str().map(str::to_owned))
        })
        .unwrap_or(text);
    Err(format!("{}: {message}", status.as_u16()))
}

fn current() -> Result<Saved, String> {
    saved()
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "401: signed out".to_string())
}

fn signed(req: reqwest::RequestBuilder, s: &Saved) -> reqwest::RequestBuilder {
    req.header("cookie", format!("{COOKIE}={}", s.token))
        .header("origin", &s.server)
}

/// Signs in to `server` (with a code when the account has the second step on, spec 0052;
/// the server answers 428 when it is missing), keeping the session in the credential store.
#[tauri::command]
pub async fn sign_in(
    server: String,
    email: String,
    password: String,
    code: Option<String>,
) -> Result<Session, String> {
    let server = server_origin(&server)?;
    let res = client(Duration::from_secs(20))
        .post(format!("{server}/api/auth/login"))
        .header("origin", &server)
        .json(&serde_json::json!({ "email": email, "password": password, "code": code }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let token = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| {
            c.split(';')
                .next()
                .and_then(|kv| kv.trim().strip_prefix(&format!("{COOKIE}=")))
                .map(str::to_owned)
        });
    let me = answer(res).await?;
    let token = token.ok_or("the server gave no session")?;
    let s = Saved {
        server: server.clone(),
        token,
    };
    keep(Some(&s))?;
    *saved().lock().map_err(|e| e.to_string())? = Some(s);
    Ok(Session { server, me })
}

/// The session kept from before, if the coordinator still knows it.
#[tauri::command]
pub async fn session() -> Result<Option<Session>, String> {
    let Ok(s) = current() else {
        return Ok(None);
    };
    match api("GET".into(), "/api/me".into(), None).await {
        Ok(me) => Ok(Some(Session {
            server: s.server,
            me,
        })),
        Err(e) if e.starts_with("401") => {
            forget()?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn forget() -> Result<(), String> {
    keep(None)?;
    *saved().lock().map_err(|e| e.to_string())? = None;
    Ok(())
}

/// Ends the session on the coordinator and forgets it here.
#[tauri::command]
pub async fn sign_out() -> Result<(), String> {
    if let Ok(s) = current() {
        let _ = signed(
            client(Duration::from_secs(10)).post(format!("{}/api/auth/logout", s.server)),
            &s,
        )
        .send()
        .await;
    }
    forget()
}

/// Only the coordinator's own API, and no way out of it.
fn api_path(path: &str) -> Result<(), String> {
    let ok = (path.starts_with("/api/") || path.starts_with("/v1/"))
        && !path.contains("..")
        && !path.contains("://")
        && !path.contains(['\r', '\n', '#']);
    if ok {
        Ok(())
    } else {
        Err(format!("not a path of the API: {path}"))
    }
}

/// A request to the coordinator's API with the session: what the site's console does.
#[tauri::command]
pub async fn api(method: String, path: String, body: Option<Value>) -> Result<Value, String> {
    api_path(&path)?;
    let s = current()?;
    let method = match method.as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PATCH" => reqwest::Method::PATCH,
        "PUT" => reqwest::Method::PUT,
        "DELETE" => reqwest::Method::DELETE,
        m => return Err(format!("no method {m}")),
    };
    let mut req = signed(
        client(Duration::from_secs(60)).request(method, format!("{}{path}", s.server)),
        &s,
    );
    if let Some(b) = body {
        req = req.json(&b);
    }
    answer(req.send().await.map_err(|e| e.to_string())?).await
}

/// A picture from the API (a render's PNG) as a data URL for an `<img>`.
#[tauri::command]
pub async fn api_image(path: String) -> Result<String, String> {
    use base64::Engine;
    api_path(&path)?;
    let s = current()?;
    let res = signed(
        client(Duration::from_secs(60)).get(format!("{}{path}", s.server)),
        &s,
    )
    .send()
    .await
    .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("{}", res.status().as_u16()));
    }
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn chats() -> &'static Mutex<HashMap<String, AbortHandle>> {
    static C: OnceLock<Mutex<HashMap<String, AbortHandle>>> = OnceLock::new();
    C.get_or_init(Mutex::default)
}

/// A piece of a turn's answer for the window (spec 0033): `{ id, delta }`.
#[derive(Clone, Serialize)]
struct Piece {
    id: String,
    delta: Value,
}

/// One turn of a conversation through the network's devices (`/v1/chat/completions`
/// with the session and `x-swarm-network`), streamed: each piece goes to the window as a
/// `chat-piece` event while the device writes, and the whole answer comes back at the
/// end, as without streaming. `id` names the turn for the events and [`chat_cancel`].
#[tauri::command]
pub async fn chat(
    app: tauri::AppHandle,
    id: String,
    network: String,
    body: Value,
) -> Result<Value, String> {
    use tauri::Emitter;
    let turn = id.clone();
    stream_chat(id, network, body, move |delta| {
        let _ = app.emit(
            "chat-piece",
            Piece {
                id: turn.clone(),
                delta,
            },
        );
    })
    .await
}

/// [`chat`] without the window: each piece goes to `piece`.
pub async fn stream_chat(
    id: String,
    network: String,
    mut body: Value,
    piece: impl Fn(Value) + Send + 'static,
) -> Result<Value, String> {
    let s = current()?;
    uuid::Uuid::parse_str(&network).map_err(|_| "not a network id")?;
    body["stream"] = Value::Bool(true);
    let req = signed(
        client(CHAT_TIMEOUT).post(format!("{}/v1/chat/completions", s.server)),
        &s,
    )
    .header("x-swarm-network", network)
    .json(&body);
    let task = tokio::spawn(async move {
        let mut res = req.send().await.map_err(|e| e.to_string())?;
        let streamed = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.starts_with("text/event-stream"));
        if !res.status().is_success() || !streamed {
            return answer(res).await;
        }
        let mut lines = crate::stream::Lines::default();
        let mut whole = crate::stream::Answer::default();
        while let Some(bytes) = res.chunk().await.map_err(|e| e.to_string())? {
            for data in lines.push(&bytes) {
                if data == "[DONE]" {
                    return Ok(whole.finish());
                }
                let chunk: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
                for delta in whole.add(&chunk)? {
                    piece(delta);
                }
            }
        }
        Ok(whole.finish())
    });
    chats()
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id.clone(), task.abort_handle());
    let out = task.await;
    if let Ok(mut c) = chats().lock() {
        c.remove(&id);
    }
    match out {
        Ok(r) => r,
        Err(e) if e.is_cancelled() => Err("stopped".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// The models the network's connected devices hold (`/v1/models` with the session).
#[tauri::command]
pub async fn models(network: String) -> Result<Value, String> {
    let s = current()?;
    uuid::Uuid::parse_str(&network).map_err(|_| "not a network id")?;
    let res = signed(
        client(Duration::from_secs(20)).get(format!("{}/v1/models", s.server)),
        &s,
    )
    .header("x-swarm-network", network)
    .send()
    .await
    .map_err(|e| e.to_string())?;
    answer(res).await
}

/// Stops a turn: the connection closes, and the coordinator cancels its job.
#[tauri::command]
pub fn chat_cancel(id: String) {
    if let Some(h) = chats().lock().ok().and_then(|mut c| c.remove(&id)) {
        h.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_https_or_this_machine() {
        assert_eq!(
            server_origin(" https://swarmrelay.duckdns.org/ ").unwrap(),
            "https://swarmrelay.duckdns.org"
        );
        assert_eq!(
            server_origin("http://127.0.0.1:7700").unwrap(),
            "http://127.0.0.1:7700"
        );
        assert!(server_origin("http://evil.example").is_err());
        assert!(server_origin("http://127.0.0.1.evil.example").is_err());
        assert!(server_origin("http://localhost.evil.example:7700").is_err());
        assert!(server_origin("https://a.example/path").is_err());
        assert!(server_origin("swarmrelay.duckdns.org").is_err());
    }

    /// Against a running coordinator (spec 0031): `SWARM_TEST_SERVER`, `SWARM_TEST_EMAIL`,
    /// `SWARM_TEST_PASSWORD` and `SWARM_TEST_NETWORK` (a private network whose device
    /// holds a model), and `SWARM_TEST_CODE` if the account has a second step. Keeps a session in the credential store until it signs out.
    #[tokio::test]
    #[ignore = "needs a running coordinator"]
    async fn signs_in_and_chats_through_a_coordinator() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let signed_in = sign_in(
            env("SWARM_TEST_SERVER"),
            env("SWARM_TEST_EMAIL"),
            env("SWARM_TEST_PASSWORD"),
            std::env::var("SWARM_TEST_CODE").ok(),
        )
        .await
        .unwrap();
        assert_eq!(signed_in.me["email"], env("SWARM_TEST_EMAIL"));
        assert!(session().await.unwrap().is_some(), "kept");
        let networks = api("GET".into(), "/api/networks".into(), None)
            .await
            .unwrap();
        let net = env("SWARM_TEST_NETWORK");
        assert!(networks.as_array().unwrap().iter().any(|n| n["id"] == net));
        let listed = models(net.clone()).await.unwrap();
        let model = listed["data"][0]["id"].as_str().unwrap().to_owned();
        let body = serde_json::json!({
            "model": model,
            "messages": [{"role": "user", "content": "Call the list_files tool to see the files of this project."}],
            "tools": [{"type": "function", "function": {"name": "list_files", "parameters": {}}}]
        });
        let first = stream_chat("t1".into(), net.clone(), body, |_| {})
            .await
            .unwrap();
        assert_eq!(
            first["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
            "list_files"
        );
        assert!(
            stream_chat("t2".into(), "not-a-network".into(), Value::Null, |_| {})
                .await
                .is_err()
        );
        sign_out().await.unwrap();
        assert!(session().await.unwrap().is_none(), "forgotten");
        assert!(
            api("GET".into(), "/api/networks".into(), None)
                .await
                .is_err()
        );
    }

    #[test]
    fn only_the_api_is_reachable() {
        assert!(api_path("/api/networks").is_ok());
        assert!(api_path("/v1/models").is_ok());
        assert!(api_path("/api/../admin").is_err());
        assert!(api_path("https://evil.example/api/").is_err());
        assert!(api_path("/static/x").is_err());
    }
}
