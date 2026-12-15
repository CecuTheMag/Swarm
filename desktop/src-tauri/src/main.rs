//! Рояк for the desktop (spec 0030): a window over the swarm agent. The agent runs as a
//! service on its own; this app reads its local API on 127.0.0.1, sends the pause and
//! the power there as the status page does, and changes the service only by running the
//! `swarm-agent` it ships with (`install`, `uninstall`), as a person would.
//!
//! The requests are made here, not from the web view, so the agent's API keeps refusing
//! every page that is not its own: no CORS is granted to anyone.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod stream;
mod workspace;

use serde_json::Value;
use std::{path::PathBuf, process::Command, time::Duration};

/// The agent's status page and API (`--status-port`, default 7710).
const AGENT: &str = "http://127.0.0.1:7710";

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(800))
        .timeout(Duration::from_secs(4))
        .build()
}

fn web() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .user_agent(concat!("swarm-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// An error the interface can show: "offline" when the agent is not running.
fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("status {code}"),
        ureq::Error::Transport(t) if t.kind() == ureq::ErrorKind::ConnectionFailed => {
            "offline".into()
        }
        ureq::Error::Transport(t) => t.to_string(),
    }
}

fn get_json(path: &str) -> Result<Value, String> {
    agent()
        .get(&format!("{AGENT}{path}"))
        .call()
        .map_err(describe)?
        .into_json()
        .map_err(|e| e.to_string())
}

/// What the agent does now (`GET /status`), or "offline".
#[tauri::command]
async fn status() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| get_json("/status"))
        .await
        .map_err(|e| e.to_string())?
}

/// The hourly ledger (`GET /activity`).
#[tauri::command]
async fn activity() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| get_json("/activity"))
        .await
        .map_err(|e| e.to_string())?
}

/// The faults self-healing found and what it did (`GET /heal`, spec 0034); none from an
/// agent too old to heal itself.
#[tauri::command]
async fn heal() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| match get_json("/heal") {
        Err(e) if e == "status 404" => Ok(Value::Array(vec![])),
        other => other,
    })
    .await
    .map_err(|e| e.to_string())?
}

fn post(path: &str, body: Option<Value>) -> Result<(), String> {
    let req = agent()
        .post(&format!("{AGENT}{path}"))
        .set("x-swarm-agent", "1");
    match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    }
    .map(|_| ())
    .map_err(describe)
}

#[tauri::command]
async fn set_paused(paused: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        post(if paused { "/pause" } else { "/resume" }, None)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_power(power: u32) -> Result<(), String> {
    if !(1..=100).contains(&power) {
        return Err("power is 1-100".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        post("/power", Some(serde_json::json!({ "power": power })))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The coordinator's web address for a worker URL: `wss://host/ws/worker` →
/// `https://host`. Only secure addresses, and loopback for development.
fn server_of(url: &str) -> Result<String, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "not an address".to_string())?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.contains(['@', ' ', '?', '#']) {
        return Err("not an address".into());
    }
    match scheme {
        "wss" | "https" => Ok(format!("https://{host}")),
        "ws" | "http" if host.starts_with("127.0.0.1") || host.starts_with("localhost") => {
            Ok(format!("http://{host}"))
        }
        _ => Err("only secure addresses".into()),
    }
}

/// A join code as networks hand them out: letters and digits.
fn valid_code(code: &str) -> bool {
    (4..=64).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The network a join code belongs to (`GET /api/join/{code}`): its name and whether
/// its owner approves each device. "unknown" when the coordinator knows no such code.
#[tauri::command]
async fn join_info(url: String, code: String) -> Result<Value, String> {
    let server = server_of(&url)?;
    if !valid_code(&code) {
        return Err("unknown".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        match web().get(&format!("{server}/api/join/{code}")).call() {
            Ok(r) => r.into_json().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(404, _)) => Err("unknown".into()),
            Err(e) => Err(describe(e)),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The public network's numbers (`GET /api/stats`).
#[tauri::command]
async fn network_stats(url: String) -> Result<Value, String> {
    let server = server_of(&url)?;
    tauri::async_runtime::spawn_blocking(move || {
        web()
            .get(&format!("{server}/api/stats"))
            .call()
            .map_err(describe)?
            .into_json()
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where the agent keeps its state, as `swarm-agent` decides it (agent::state_dir).
fn state_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(dir) = var("SWARM_AGENT_STATE") {
        return Some(dir.into());
    }
    let base = if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/state")))
    };
    base.map(|b| b.join("swarm-agent"))
}

/// Whether a service is installed: `install` copies the agent into its state.
#[tauri::command]
fn installed() -> bool {
    let exe = if cfg!(windows) {
        "swarm-agent.exe"
    } else {
        "swarm-agent"
    };
    state_dir().is_some_and(|d| d.join("bin").join(exe).exists())
}

/// The `swarm-agent` shipped beside this app (Tauri's external binaries).
fn bundled_agent() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = me.with_file_name(if cfg!(windows) {
        "swarm-agent.exe"
    } else {
        "swarm-agent"
    });
    if exe.exists() {
        Ok(exe)
    } else {
        Err(format!("no swarm-agent beside {}", me.display()))
    }
}

/// The options `install` may be given from the app: the ones `run` takes, without the
/// hidden test switches and without a different status port (the app reads 7710).
fn allowed(args: &[String]) -> Result<(), String> {
    const FLAGS: &[&str] = &[
        "--url",
        "--join",
        "--power",
        "--threads",
        "--when",
        "--idle-minutes",
        "--battery-min",
        "--cpu-only",
        "--no-community",
        "--no-python",
        "--model",
        "--llama-server",
        "--llama-arg",
        "--context",
        "--ca",
        "--telemetry",
        "--no-tray",
        "--ignore-metered",
        "--ignore-screen",
        "--no-updates",
    ];
    for a in args {
        if a.starts_with("--") {
            let flag = a.split('=').next().unwrap_or_default();
            if !FLAGS.contains(&flag) {
                return Err(format!("not an option the app sets: {flag}"));
            }
        }
        if a.contains(['\n', '\r', '\0']) {
            return Err("an option with a line break".into());
        }
    }
    Ok(())
}

fn run_agent(args: Vec<String>) -> Result<String, String> {
    let exe = bundled_agent()?;
    let mut cmd = Command::new(exe);
    cmd.args(&args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A window app's child would open a console window of its own.
        cmd.creation_flags(workspace::CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(text.trim().to_string())
    }
}

/// Installs the service (or installs it again with other options): `swarm-agent install`.
#[tauri::command]
async fn install(args: Vec<String>) -> Result<String, String> {
    allowed(&args)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut a = vec!["install".to_string()];
        a.extend(args);
        run_agent(a)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stops and removes the service and everything it keeps: `swarm-agent uninstall`.
#[tauri::command]
async fn uninstall() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| run_agent(vec!["uninstall".into()]))
        .await
        .map_err(|e| e.to_string())?
}

/// Opens a web page in the system browser: only the project's own https pages and the
/// agent's status page.
#[tauri::command]
fn open_page(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1:7710/")) {
        return Err("not a page the app opens".into());
    }
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(&url).spawn();
    #[cfg(target_os = "windows")]
    let r = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            account::sign_in,
            account::session,
            account::sign_out,
            account::api,
            account::api_image,
            account::chat,
            account::models,
            account::chat_cancel,
            workspace::project_list,
            workspace::project_add,
            workspace::project_remove,
            workspace::tool,
            workspace::tool_stop,
            workspace::undo,
            workspace::conversation_save,
            workspace::conversation_load,
            workspace::conversation_delete,
            workspace::conversation_list,
            status,
            activity,
            heal,
            set_paused,
            set_power,
            join_info,
            network_stats,
            installed,
            install,
            uninstall,
            open_page
        ])
        .run(tauri::generate_context!())
        .expect("starting the window");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_of_a_worker_url() {
        assert_eq!(
            server_of("wss://swarmrelay.duckdns.org/ws/worker").unwrap(),
            "https://swarmrelay.duckdns.org"
        );
        assert_eq!(
            server_of("ws://127.0.0.1:7700/ws/worker").unwrap(),
            "http://127.0.0.1:7700"
        );
        assert!(server_of("ws://evil.example/ws/worker").is_err());
        assert!(server_of("wss://user@evil.example/").is_err());
        assert!(server_of("file:///etc/passwd").is_err());
    }

    #[test]
    fn join_codes_are_letters_and_digits() {
        assert!(valid_code("344tbkag7c"));
        assert!(!valid_code("../admin"));
        assert!(!valid_code("ab"));
    }

    #[test]
    fn install_takes_only_the_options_run_knows() {
        let ok: Vec<String> = ["--join", "abc123", "--when", "always", "--power", "50"]
            .map(String::from)
            .into();
        assert!(allowed(&ok).is_ok());
        assert!(allowed(&["--status-port".into(), "9".into()]).is_err());
        assert!(allowed(&["--update-every=1".into()]).is_err());
        assert!(allowed(&["--join".into(), "a\nb".into()]).is_err());
    }
}
