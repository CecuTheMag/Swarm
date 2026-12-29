//! The status page (spec 0022): on 127.0.0.1 only, for whoever sits at this computer.
//! It shows what the agent does and pauses or resumes it. No remote access.
//!
//! - Bound to the loopback address, and answers only requests that name it (the `Host`
//!   check stops another site from reaching it through DNS rebinding).
//! - Pause and resume need the `x-swarm-agent` header, which a page of another site
//!   cannot send without a CORS preflight this server never grants.

use crate::activity::Activity;
use crate::rules::Hold;
use crate::sessions::{Report, Sessions};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};
use worker_core::{Finished, Progress};

/// The status page's default port (`--status-port`; 0 turns the page off).
pub const DEFAULT_PORT: u16 = 7710;

/// What does not change while the agent runs.
#[derive(Debug, Clone, Serialize)]
pub struct Setup {
    pub version: &'static str,
    pub url: String,
    /// The network's join code, or None for the public network.
    pub network: Option<String>,
    pub power: u32,
    pub threads: u32,
    pub gpu: Option<String>,
    pub gpu_templates: Vec<&'static str>,
    pub when: String,
    /// Hourly idle telemetry goes to the network (spec 0022).
    pub telemetry: bool,
    /// The options the agent runs with, as `run` takes them: what the app's settings
    /// start from (spec 0030).
    pub args: Vec<String>,
    /// When this process started, Unix seconds.
    pub started_at: i64,
    pub machine: Machine,
    /// The language model's file name, when one is set (`--model`).
    pub model: Option<String>,
}

/// The computer, as the app shows it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Machine {
    pub cpu: Option<String>,
    pub cores: u32,
    pub memory_bytes: u64,
    /// The system's name and version, e.g. "macOS 15.2".
    pub os: Option<String>,
    pub arch: &'static str,
}

impl Machine {
    pub fn probe(cores: u32) -> Self {
        let mut m = Machine {
            cores,
            arch: std::env::consts::ARCH,
            os: sysinfo::System::long_os_version().ok(),
            ..Machine::default()
        };
        if let Ok(mut system) = sysinfo::System::new() {
            system.refresh_memory();
            m.memory_bytes = system.total_memory();
            system.refresh_cpu_all();
            m.cpu = system
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|b| !b.is_empty());
        }
        m
    }
}

/// Shared between the agent's loop, its rules and the page.
pub struct Status {
    pub setup: Setup,
    pub progress: Arc<Progress>,
    pub hold: Mutex<Option<Hold>>,
    paused_here: AtomicBool,
    /// Its existence means paused here; kept across restarts.
    pause_file: PathBuf,
    /// The share of time to compute, in percent, as the worker reads it before each rest:
    /// `setup.power` until the owner changes it (the tray, the page), then that.
    pub power: Arc<AtomicU32>,
    /// Holds the owner's power, kept across restarts and over the install's option.
    power_file: PathBuf,
    /// A newer version the coordinator offers that this installation does not take
    /// itself (installed by a package): for its package manager.
    pub update: Mutex<Option<String>>,
    /// What this computer did, hour by hour.
    pub activity: Option<Arc<Activity>>,
    /// The faults self-healing found and what it did (spec 0034).
    pub heal: Option<Arc<crate::heal::Ledger>>,
    /// What the sessions say, on a computer many people share (spec 0051).
    pub sessions: Option<Arc<Sessions>>,
}

impl Status {
    pub fn new(setup: Setup, progress: Arc<Progress>, state_dir: &std::path::Path) -> Self {
        let pause_file = state_dir.join("paused");
        let power_file = power_file(state_dir);
        let power = std::fs::read_to_string(&power_file)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
            .filter(|p| (1..=100).contains(p))
            .unwrap_or(setup.power);
        Self {
            setup,
            progress,
            hold: Mutex::new(None),
            paused_here: AtomicBool::new(pause_file.exists()),
            pause_file,
            power: Arc::new(AtomicU32::new(power)),
            power_file,
            update: Mutex::new(None),
            activity: None,
            heal: None,
            sessions: None,
        }
    }

    pub fn with_activity(mut self, activity: Arc<Activity>) -> Self {
        self.activity = Some(activity);
        self
    }

    pub fn with_heal(mut self, ledger: Arc<crate::heal::Ledger>) -> Self {
        self.heal = Some(ledger);
        self
    }

    /// The computer is shared: people at it say how they use it, the power is not theirs
    /// to change, and a pause does not outlast them (spec 0051).
    pub fn with_sessions(mut self, sessions: Arc<Sessions>) -> Self {
        self.sessions = Some(sessions);
        self.paused_here.store(false, Ordering::Relaxed);
        self
    }

    /// Changes the share of time to compute, from the next unit on; kept across restarts.
    pub fn set_power(&self, power: u32) -> std::io::Result<()> {
        if !(1..=100).contains(&power) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "power is 1-100",
            ));
        }
        std::fs::write(&self.power_file, format!("{power}\n"))?;
        self.power.store(power, Ordering::Relaxed);
        Ok(())
    }

    pub fn paused_here(&self) -> bool {
        self.paused_here.load(Ordering::Relaxed)
    }

    pub fn set_paused_here(&self, paused: bool) -> std::io::Result<()> {
        if self.sessions.is_some() {
            // Not kept: the next person did not ask for it.
        } else if paused {
            std::fs::write(&self.pause_file, b"paused on the status page\n")?;
        } else if self.pause_file.exists() {
            std::fs::remove_file(&self.pause_file)?;
        }
        self.paused_here.store(paused, Ordering::Relaxed);
        Ok(())
    }

    fn snapshot(&self) -> Snapshot {
        let p = &self.progress;
        let (number, name) = p.called.lock().map(|c| c.clone()).unwrap_or_default();
        Snapshot {
            setup: self.setup.clone(),
            number,
            name,
            connected: p.connected.load(Ordering::Relaxed),
            computing: p.computing.load(Ordering::Relaxed),
            completed: p.completed.load(Ordering::Relaxed),
            accepted: p.accepted.load(Ordering::Relaxed),
            network_power: p.network_power.load(Ordering::Relaxed),
            control: p.control.lock().ok().and_then(|c| {
                c.as_ref()
                    .map(|c| serde_json::to_value(c).unwrap_or_default())
            }),
            hold: self.hold.lock().ok().and_then(|h| *h),
            paused_here: self.paused_here(),
            shared: self.sessions.is_some(),
            power: self.power.load(Ordering::Relaxed),
            update: self.update.lock().ok().and_then(|u| u.clone()),
            recent: p
                .recent
                .lock()
                .map(|r| r.iter().rev().cloned().collect())
                .unwrap_or_default(),
        }
    }
}

#[derive(Serialize)]
struct Snapshot {
    setup: Setup,
    /// What the network calls this computer (spec 0071), once it has connected.
    number: Option<u32>,
    name: Option<String>,
    connected: bool,
    computing: u32,
    completed: u64,
    accepted: u64,
    network_power: u32,
    control: Option<serde_json::Value>,
    hold: Option<Hold>,
    paused_here: bool,
    /// Installed for the whole computer: the power is its administrator's to set.
    shared: bool,
    /// The share of time to compute now, in percent.
    power: u32,
    /// A newer version waiting for the package manager.
    update: Option<String>,
    /// The last units the coordinator acknowledged, newest first.
    recent: Vec<Finished>,
}

#[derive(Clone)]
struct App {
    status: Arc<Status>,
    hosts: Arc<[String]>,
}

/// The page's routes, answering only for `port` on this machine.
pub fn router(status: Arc<Status>, port: u16) -> Router {
    let hosts: Arc<[String]> = ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .map(|h| format!("{h}:{port}"))
        .collect();
    let app = App { status, hosts };
    Router::new()
        .route("/", get(page))
        .route("/app.js", get(script))
        .route("/status", get(snapshot))
        .route("/activity", get(activity))
        .route("/heal", get(heal))
        .route("/pause", post(pause))
        .route("/resume", post(resume))
        .route("/power", post(set_power))
        .route("/session", post(session))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

/// Serves the page on 127.0.0.1:`port` until the process ends.
pub async fn serve(status: Arc<Status>, port: u16) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    tracing::info!("status page on http://127.0.0.1:{port}/");
    axum::serve(listener, router(status, port)).await?;
    Ok(())
}

async fn guard(State(app): State<App>, req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if !app.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return (
            StatusCode::MISDIRECTED_REQUEST,
            "this page answers on 127.0.0.1 only",
        )
            .into_response();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'; base-uri 'none'"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn from_this_page(headers: &HeaderMap) -> bool {
    headers.get("x-swarm-agent").is_some_and(|v| v == "1")
}

async fn page() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("status.html"),
    )
}

async fn script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("status.js"),
    )
}

async fn snapshot(State(app): State<App>) -> impl IntoResponse {
    Json(app.status.snapshot())
}

async fn activity(State(app): State<App>) -> Response {
    match &app.status.activity {
        Some(a) => Json(a.report()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// This computer's incidents, newest first (spec 0034).
async fn heal(State(app): State<App>) -> Response {
    match &app.status.heal {
        Some(l) => Json(l.recent()).into_response(),
        None => Json(Vec::<protocol::heal::Incident>::new()).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct PowerBody {
    power: u32,
}

/// Where the power set from the tray or the page is kept. `install` removes it: the
/// `--power` given there is the new starting value.
pub fn power_file(state_dir: &std::path::Path) -> PathBuf {
    state_dir.join("power")
}

/// `POST /power {"power": 1-100}`, from this machine's tray or page only.
async fn set_power(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<PowerBody>,
) -> StatusCode {
    if !from_this_page(&headers) || app.status.sessions.is_some() {
        return StatusCode::FORBIDDEN;
    }
    match app.status.set_power(body.power) {
        Ok(()) => {
            tracing::info!(power = body.power, "power set on this computer");
            StatusCode::NO_CONTENT
        }
        Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => StatusCode::BAD_REQUEST,
        Err(e) => {
            tracing::warn!("keeping the power: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

/// `POST /session`: the tray icon in each session of a shared computer says how long ago
/// its person did something (spec 0051).
async fn session(
    State(app): State<App>,
    headers: HeaderMap,
    Json(report): Json<Report>,
) -> StatusCode {
    if !from_this_page(&headers) {
        return StatusCode::FORBIDDEN;
    }
    match &app.status.sessions {
        Some(s) => {
            s.report(report, std::time::Instant::now());
            StatusCode::NO_CONTENT
        }
        None => StatusCode::NOT_FOUND,
    }
}

async fn pause(State(app): State<App>, headers: HeaderMap) -> StatusCode {
    set(&app, &headers, true)
}

async fn resume(State(app): State<App>, headers: HeaderMap) -> StatusCode {
    set(&app, &headers, false)
}

fn set(app: &App, headers: &HeaderMap, paused: bool) -> StatusCode {
    if !from_this_page(headers) {
        return StatusCode::FORBIDDEN;
    }
    match app.status.set_paused_here(paused) {
        Ok(()) => {
            tracing::info!(paused, "set on the status page");
            StatusCode::NO_CONTENT
        }
        Err(e) => {
            tracing::warn!("keeping the pause: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    fn status(dir: &std::path::Path) -> Arc<Status> {
        Arc::new(Status::new(
            Setup {
                version: "test",
                url: "wss://swarm.example/ws/worker".into(),
                network: None,
                power: 75,
                threads: 4,
                gpu: None,
                gpu_templates: vec![],
                when: "idle 5 min".into(),
                telemetry: false,
                args: vec!["--power".into(), "75".into()],
                started_at: 0,
                machine: Machine::default(),
                model: None,
            },
            Arc::default(),
            dir,
        ))
    }

    fn req(method: &str, path: &str, host: &str, header: bool) -> Request {
        let mut b = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, host);
        if header {
            b = b.header("x-swarm-agent", "1");
        }
        b.body(Body::empty()).unwrap()
    }

    async fn json(app: &Router, path: &str) -> serde_json::Value {
        let res = app
            .clone()
            .oneshot(req("GET", path, "127.0.0.1:7710", false))
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "{path}");
        let body = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn shows_recent_units_and_the_activity_ledger() {
        let dir = std::env::temp_dir().join(format!("swarm-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let progress: Arc<Progress> = Arc::default();
        let activity = Arc::new(Activity::open(&dir));
        let s = Arc::new(
            Status::new(status(&dir).setup.clone(), progress.clone(), &dir)
                .with_activity(activity.clone()),
        );
        for (t, accepted) in [("pi", true), ("code", false)] {
            progress.finished(Finished {
                template: t.into(),
                at_ms: 1,
                compute_ms: 20,
                accepted,
            });
        }
        activity.absorb(&progress, 1_765_000_000).unwrap();
        *progress.called.lock().unwrap() = (Some(7), None);
        let app = router(s, 7710);
        let st = json(&app, "/status").await;
        assert_eq!(st["number"], 7, "found in the room by its number");
        assert!(st["name"].is_null());
        assert_eq!(st["recent"][0]["template"], "code", "newest first");
        assert_eq!(st["recent"][1]["accepted"], true);
        assert_eq!(st["setup"]["args"][0], "--power");
        let a = json(&app, "/activity").await;
        assert_eq!(a["total"]["units"], 2);
        assert_eq!(a["hours"][0]["accepted"], 1);
    }

    #[tokio::test]
    async fn answers_this_machine_only_and_pauses_from_its_own_page() {
        let dir = std::env::temp_dir().join(format!("swarm-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = status(&dir);
        let app = router(s.clone(), 7710);
        let call = |r| app.clone().oneshot(r);

        assert_eq!(
            call(req("GET", "/status", "127.0.0.1:7710", false))
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            call(req("GET", "/", "localhost:7710", false))
                .await
                .unwrap()
                .status(),
            200
        );
        // Another name for this address (DNS rebinding), or another port: refused.
        assert_eq!(
            call(req("GET", "/status", "evil.example:7710", false))
                .await
                .unwrap()
                .status(),
            421
        );
        assert_eq!(
            call(req("GET", "/status", "127.0.0.1:80", false))
                .await
                .unwrap()
                .status(),
            421
        );

        // A form of another site cannot send the header.
        assert_eq!(
            call(req("POST", "/pause", "127.0.0.1:7710", false))
                .await
                .unwrap()
                .status(),
            403
        );
        assert!(!s.paused_here());
        assert_eq!(
            call(req("POST", "/pause", "127.0.0.1:7710", true))
                .await
                .unwrap()
                .status(),
            204
        );
        assert!(s.paused_here());
        // Kept across a restart.
        assert!(status(&dir).paused_here());
        assert_eq!(
            call(req("POST", "/resume", "127.0.0.1:7710", true))
                .await
                .unwrap()
                .status(),
            204
        );
        assert!(!status(&dir).paused_here());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn on_a_shared_computer_people_say_they_are_there_and_change_little() {
        let dir = std::env::temp_dir().join(format!("swarm-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let post = |path: &str, body: &str, header: bool| {
            let mut r = req("POST", path, "127.0.0.1:7710", header);
            r.headers_mut()
                .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
            *r.body_mut() = Body::from(body.to_owned());
            r
        };
        // What the tray sends (crates/tray/src/client.rs).
        let report = r#"{"idle_ms":1500,"screen_busy":false,"session":2}"#;

        // A computer of one person has no use for it.
        let own = router(status(&dir), 7710);
        let res = own.oneshot(post("/session", report, true)).await.unwrap();
        assert_eq!(res.status(), 404);

        let sessions = Arc::new(Sessions::default());
        let s = Arc::new(
            Status::new(status(&dir).setup.clone(), Arc::default(), &dir)
                .with_sessions(sessions.clone()),
        );
        let app = router(s.clone(), 7710);
        let call = |r| app.clone().oneshot(r);
        let res = call(post("/session", report, false)).await.unwrap();
        assert_eq!(res.status(), 403, "another site");
        let res = call(post("/session", report, true)).await.unwrap();
        assert_eq!(res.status(), 204);
        let idle = sessions.in_use(&[2], std::time::Instant::now()).idle;
        assert!((1500..5000).contains(&idle.as_millis()), "{idle:?}");
        assert_eq!(json(&app, "/status").await["shared"], true);

        let res = call(post("/power", r#"{"power":100}"#, true))
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "the administrator's to set");
        // A pause holds, but not for the next person.
        let res = call(post("/pause", "", true)).await.unwrap();
        assert_eq!(res.status(), 204);
        assert!(s.paused_here());
        assert!(!status(&dir).paused_here(), "kept for the next start");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn power_changes_from_this_machine_only_and_is_kept() {
        let dir = std::env::temp_dir().join(format!("swarm-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = status(&dir);
        assert_eq!(
            s.power.load(Ordering::Relaxed),
            75,
            "the install's option first"
        );
        let app = router(s.clone(), 7710);
        let power = |p: i64, header: bool| {
            let mut b = Request::builder()
                .method("POST")
                .uri("/power")
                .header(header::HOST, "127.0.0.1:7710")
                .header(header::CONTENT_TYPE, "application/json");
            if header {
                b = b.header("x-swarm-agent", "1");
            }
            app.clone()
                .oneshot(b.body(Body::from(format!(r#"{{"power":{p}}}"#))).unwrap())
        };
        assert_eq!(power(50, false).await.unwrap().status(), 403);
        assert_eq!(power(0, true).await.unwrap().status(), 400);
        assert_eq!(power(150, true).await.unwrap().status(), 400);
        assert_eq!(s.power.load(Ordering::Relaxed), 75);
        assert_eq!(power(25, true).await.unwrap().status(), 204);
        assert_eq!(
            s.power.load(Ordering::Relaxed),
            25,
            "the worker reads it at once"
        );
        // The owner's choice outlives a restart, over the install's 75.
        assert_eq!(status(&dir).power.load(Ordering::Relaxed), 25);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
