//! Networks that clients own and operate (spec 0010), end to end: accounts and
//! invitations, roles, isolation between networks, lending, the owner's controls as a
//! connected device sees them, and the live streams.

use coordinator::seal::Kept;
use coordinator::{
    AppState, Config, State, accounts,
    auth::{self, PUBLIC_NETWORK},
};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    CoordinatorMessage, DashboardEvent, DeviceControl, JobSummary, NetworkSummary,
    PROTOCOL_VERSION,
    api::{
        AccessKind, AccessRequestView, CreatedApiKey, CreatedInvite, DeviceView, FeatureFlag, Me,
        NetworkView, Obstacle, OneTimeLink, PasswordLinkInfo, Ready,
    },
};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use uuid::Uuid;

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");

/// One result decides a unit and there are no honeypots: these tests are about who
/// gets which unit, not about verification.
fn config() -> Config {
    Config {
        redundancy: 1,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        no_work_retry: Duration::from_millis(100),
        // tests/accounts.rs has it on.
        admins_need_second_step: false,
        ..Config::default()
    }
}

async fn serve(db: PgPool, config: Config) -> String {
    accounts::ensure_admin(&db, ADMIN.0, ADMIN.1).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    // As on a development machine (SWARM_OPEN_PUBLIC=1): the public network takes jobs
    // from anyone, unless a test sets a submit token.
    let state = State::new(
        db,
        Config {
            open_public: true,
            ..config
        },
    );
    coordinator::spawn_reaper(state.clone());
    coordinator::spawn_progress(state.clone());
    let app = coordinator::router(state);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

/// A browser: keeps cookies and sends this site's Origin, as pages do.
struct Browser {
    http: Client,
    addr: String,
}

impl Browser {
    fn new(addr: &str) -> Self {
        Self {
            http: Client::builder().cookie_store(true).build().unwrap(),
            addr: addr.to_owned(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        self.http.get(self.url(path)).send().await.unwrap()
    }

    async fn send(&self, method: reqwest::Method, path: &str, body: Value) -> reqwest::Response {
        self.http
            .request(method, self.url(path))
            .header("origin", self.origin())
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        self.send(reqwest::Method::POST, path, body).await
    }

    async fn patch(&self, path: &str, body: Value) -> reqwest::Response {
        self.send(reqwest::Method::PATCH, path, body).await
    }

    async fn put(&self, path: &str, body: Value) -> reqwest::Response {
        self.send(reqwest::Method::PUT, path, body).await
    }

    async fn login(&self, email: &str, password: &str) -> reqwest::Response {
        self.post(
            "/api/auth/login",
            json!({ "email": email, "password": password }),
        )
        .await
    }

    /// Signs in as the platform admin.
    async fn admin(addr: &str) -> Self {
        let b = Self::new(addr);
        assert_eq!(b.login(ADMIN.0, ADMIN.1).await.status(), StatusCode::OK);
        b
    }

    async fn create_network(&self, name: &str) -> NetworkView {
        let res = self.post("/api/networks", json!({ "name": name })).await;
        assert_eq!(res.status(), StatusCode::CREATED);
        res.json().await.unwrap()
    }

    /// Invites someone with a new account into `network` with `role`; returns their
    /// signed-in browser.
    async fn invite_member(&self, network: Uuid, role: &str, email: &str) -> Browser {
        let res = self
            .post(
                &format!("/api/networks/{network}/invites"),
                json!({ "role": role }),
            )
            .await;
        assert_eq!(res.status(), StatusCode::CREATED, "{:?}", res.text().await);
        let invite: CreatedInvite = res.json().await.unwrap();
        let them = Browser::new(&self.addr);
        let res = them
            .post(
                &format!("/api/invites/{}", invite.token),
                json!({ "email": email, "name": "Member", "password": "member password" }),
            )
            .await;
        assert_eq!(res.status(), StatusCode::OK);
        them
    }

    async fn pi_job(&self, network: Uuid, units: u32) -> JobSummary {
        let res = self
            .post(
                &format!("/api/networks/{network}/jobs"),
                sim_worker::pi_job(units, 1000, 7),
            )
            .await;
        assert_eq!(res.status(), StatusCode::CREATED, "{:?}", res.text().await);
        res.json().await.unwrap()
    }

    async fn job(&self, network: Uuid, job: Uuid) -> JobSummary {
        self.get(&format!("/api/networks/{network}/jobs/{job}"))
            .await
            .json()
            .await
            .unwrap()
    }
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn next_text(ws: &mut Ws) -> String {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timed out waiting for a message")
            .expect("connection closed")
            .unwrap();
        if let Message::Text(t) = frame {
            return t.to_string();
        }
    }
}

async fn next(ws: &mut Ws) -> CoordinatorMessage {
    serde_json::from_str(&next_text(ws).await).unwrap()
}

/// A raw device that joins with `join_code` and returns what the network allows it.
async fn device(addr: &str, join_code: Option<&str>, client: Uuid) -> (Ws, DeviceControl) {
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    let mut hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
        "device":{"backend":"native","vendor":"x","architecture":"x"},"client_id":client});
    if let Some(code) = join_code {
        hello["join_code"] = json!(code);
    }
    ws.send(Message::text(hello.to_string())).await.unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Welcome { .. }
    ));
    match next(&mut ws).await {
        CoordinatorMessage::Control { control, .. } => (ws, control),
        other => panic!("expected control, got {other:?}"),
    }
}

/// The live view of `network` as the platform admin sees it.
async fn live_view(addr: &str, network: Uuid) -> Ws {
    let login = Browser::new(addr).login(ADMIN.0, ADMIN.1).await;
    let cookie = login.headers()["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().parse().unwrap();
    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
            "ws://{addr}/ws/networks/{network}/live"
        ))
        .unwrap();
    request.headers_mut().insert("cookie", cookie);
    connect_async(request).await.unwrap().0
}

async fn request_work(ws: &mut Ws) -> CoordinatorMessage {
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    next(ws).await
}

fn sim(addr: &str, join_code: Option<&str>) -> sim_worker::Options {
    sim_worker::Options {
        url: format!("ws://{addr}/ws/worker"),
        exit_when_idle: true,
        join_code: join_code.map(str::to_owned),
        ..Default::default()
    }
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn accounts_exist_only_by_invitation_and_sessions_are_cookies(db: PgPool) {
    let addr = serve(db, config()).await;
    let anon = Browser::new(&addr);
    assert_eq!(anon.get("/api/me").await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        anon.login(ADMIN.0, "wrong password").await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        anon.login("nobody@swarm.test", "whatever 123")
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );

    let admin = Browser::admin(&addr).await;
    let me: Me = admin.get("/api/me").await.json().await.unwrap();
    assert!(me.is_admin);

    // A request from another site is refused even with the cookie.
    let forged = admin
        .http
        .post(admin.url("/api/networks"))
        .header("origin", "https://evil.example")
        .json(&json!({ "name": "x" }))
        .send()
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);

    // Only the platform admin invites new accounts.
    let res = admin.post("/api/admin/invites", json!({})).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let invite: CreatedInvite = res.json().await.unwrap();
    let info: Value = anon
        .get(&format!("/api/invites/{}", invite.token))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(info["network_name"], Value::Null);

    let new = Browser::new(&addr);
    let weak = new
        .post(
            &format!("/api/invites/{}", invite.token),
            json!({ "email": "ana@school.bg", "name": "Ана", "password": "short" }),
        )
        .await;
    assert_eq!(weak.status(), StatusCode::BAD_REQUEST);
    let ok = new
        .post(
            &format!("/api/invites/{}", invite.token),
            json!({ "email": "ana@school.bg", "name": "Ана", "password": "a good long password" }),
        )
        .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let me: Me = new.get("/api/me").await.json().await.unwrap();
    assert_eq!((me.name.as_str(), me.is_admin), ("Ана", false));
    // Used once.
    let again = Browser::new(&addr)
        .post(
            &format!("/api/invites/{}", invite.token),
            json!({ "email": "eve@school.bg", "name": "Eve", "password": "another password" }),
        )
        .await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    // Not an admin.
    assert_eq!(
        new.post("/api/admin/invites", json!({})).await.status(),
        StatusCode::FORBIDDEN
    );

    // Signing out ends the session.
    assert_eq!(
        new.post("/api/auth/logout", json!({})).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(new.get("/api/me").await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        new.login("ANA@school.bg", "a good long password")
            .await
            .status(),
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn roles_decide_who_may_do_what(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Кабинет 12").await;
    let viewer = owner.invite_member(lab.id, "viewer", "v@school.bg").await;
    let admin = owner.invite_member(lab.id, "admin", "a@school.bg").await;
    let outsider = owner
        .invite_member(owner.create_network("Other").await.id, "owner", "o@x.bg")
        .await;

    let path = format!("/api/networks/{}", lab.id);
    assert_eq!(viewer.get(&path).await.status(), StatusCode::OK);
    assert_eq!(
        viewer
            .patch(&path, json!({ "paused": true }))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    // A network one cannot see does not exist.
    assert_eq!(outsider.get(&path).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        outsider
            .patch(&path, json!({ "paused": true }))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    // Admins run the network but cannot hand out more power than they have.
    assert_eq!(
        admin
            .patch(&path, json!({ "max_power": 50 }))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        admin
            .post(&format!("{path}/invites"), json!({ "role": "owner" }))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        admin
            .send(reqwest::Method::DELETE, &path, json!({}))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    // The last owner stays.
    let me: Me = owner.get("/api/me").await.json().await.unwrap();
    assert_eq!(
        owner
            .patch(
                &format!("{path}/members/{}", me.id),
                json!({ "role": "admin" })
            )
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );

    // An API key submits jobs to its own network only.
    let res = admin
        .post(
            &format!("{path}/keys"),
            json!({ "label": "research script" }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let key: CreatedApiKey = res.json().await.unwrap();
    assert!(key.key.starts_with("swk_"));
    let http = Client::new();
    let ok = http
        .post(owner.url(&format!("{path}/jobs")))
        .bearer_auth(&key.key)
        .json(&sim_worker::pi_job(2, 1000, 1))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::CREATED);
    let elsewhere = http
        .post(owner.url("/api/jobs"))
        .bearer_auth(&key.key)
        .json(&sim_worker::pi_job(2, 1000, 1))
        .send()
        .await
        .unwrap();
    assert_eq!(elsewhere.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_networks_devices_work_only_for_it_unless_it_lends_them(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let (a, b) = (
        owner.create_network("A").await,
        owner.create_network("B").await,
    );
    let job_a = owner.pi_job(a.id, 4).await;
    let job_b = owner.pi_job(b.id, 4).await;
    let public = owner.pi_job(PUBLIC_NETWORK, 4).await;

    // A's worker finishes A's job and nothing else.
    sim_worker::run(sim(&addr, Some(&a.join_code)))
        .await
        .unwrap();
    assert_eq!(owner.job(a.id, job_a.id).await.units_done, 4);
    assert_eq!(owner.job(b.id, job_b.id).await.units_done, 0);
    let p: JobSummary = owner
        .get(&format!(
            "/api/networks/{PUBLIC_NETWORK}/jobs/{}",
            public.id
        ))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(p.units_done, 0);
    // Another network's job is invisible from here.
    assert_eq!(
        owner
            .get(&format!("/api/networks/{}/jobs/{}", a.id, job_b.id))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    // Lending: idle A devices help the public network.
    owner
        .patch(
            &format!("/api/networks/{}", a.id),
            json!({ "lend_idle": true }),
        )
        .await;
    sim_worker::run(sim(&addr, Some(&a.join_code)))
        .await
        .unwrap();
    let p: JobSummary = owner
        .get(&format!(
            "/api/networks/{PUBLIC_NETWORK}/jobs/{}",
            public.id
        ))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(p.units_done, 4);
    assert_eq!(owner.job(b.id, job_b.id).await.units_done, 0, "never B");

    // What each took (spec 0066): a network's own computers by name, volunteers only
    // counted, another network's job not at all.
    let effort = async |network: Uuid, job: Uuid| {
        owner
            .get(&format!("/api/networks/{network}/jobs/{job}/effort"))
            .await
    };
    let own: protocol::api::Effort = effort(a.id, job_a.id).await.json().await.unwrap();
    assert_eq!((own.parts, own.computers, own.by_computer.len()), (4, 1, 1));
    assert!(!own.by_computer[0].name.is_empty());
    let lent: protocol::api::Effort = effort(PUBLIC_NETWORK, public.id)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!((lent.computers, lent.answers), (1, 4));
    assert!(lent.by_computer.is_empty(), "{lent:?}");
    assert_eq!(effort(a.id, job_b.id).await.status(), StatusCode::NOT_FOUND);

    // A device with an unknown join code is turned away.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"t",
            "device":{"backend":"native","vendor":"x","architecture":"x"},"join_code":"nope"})
        .to_string(),
    ))
    .await
    .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));
}

/// Spec 0051: a room's computers show under their own names and versions, until somebody
/// calls one something else; the public network is told no names.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_rooms_computers_are_listed_by_their_names(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let network = owner.create_network("Кабинет 12").await;
    let connect = async |client: Uuid, code: Option<&str>, version: &str| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        let mut hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,
            "client_version":version,"client_id":client,"device_name":" LAB-07 ",
            "device":{"backend":"native","vendor":"cpu","architecture":"x86_64"}});
        if let Some(code) = code {
            hello["join_code"] = json!(code);
        }
        ws.send(Message::text(hello.to_string())).await.unwrap();
        assert!(matches!(
            next(&mut ws).await,
            CoordinatorMessage::Welcome { .. }
        ));
        ws
    };
    let path = format!("/api/networks/{}/devices", network.id);
    let client = Uuid::new_v4();
    let code = Some(network.join_code.as_str());

    let ws = connect(client, code, "swarm-agent-0.1.1").await;
    let seen: Vec<DeviceView> = owner.get(&path).await.json().await.unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].name.as_deref(), Some("LAB-07"));
    assert_eq!(seen[0].client_version.as_deref(), Some("swarm-agent-0.1.1"));
    drop(ws);

    // Renamed by a person: the computer's own name does not come back.
    let device = format!("{path}/{}", seen[0].id);
    owner.patch(&device, json!({ "name": "До вратата" })).await;
    let _ws = connect(client, code, "swarm-agent-0.1.2").await;
    let seen: Vec<DeviceView> = owner.get(&path).await.json().await.unwrap();
    assert_eq!(seen[0].name.as_deref(), Some("До вратата"));
    assert_eq!(seen[0].client_version.as_deref(), Some("swarm-agent-0.1.2"));
    assert!(!seen[0].blocked);

    // Blocked for wrong results: the list says so.
    sqlx::query("UPDATE clients SET banned_at = now() WHERE id = $1")
        .bind(client)
        .execute(&db)
        .await
        .unwrap();
    let seen: Vec<DeviceView> = owner.get(&path).await.json().await.unwrap();
    assert!(seen[0].blocked);

    let _ws = connect(Uuid::new_v4(), None, "swarm-agent-0.1.2").await;
    let named: i64 =
        sqlx::query_scalar("SELECT count(*) FROM devices WHERE network_id = $1 AND name <> ''")
            .bind(PUBLIC_NETWORK)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(named, 0);
}

/// Spec 0071: computers with the app have numbers of their own in a private network. They
/// keep them, a name wins over them, and a removed computer's is not given again.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn computers_with_the_app_are_numbered(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let room = owner.create_network("Кабинет 12").await;
    let other = owner.create_network("Кабинет 13").await;
    // Joins and returns the number and the name it was told.
    let join = async |client: Uuid, code: Option<&str>, backend: &str| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        let mut hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,
            "client_version":"t","client_id":client,
            "device":{"backend":backend,"vendor":"cpu","architecture":"x86_64"}});
        if let Some(code) = code {
            hello["join_code"] = json!(code);
        }
        ws.send(Message::text(hello.to_string())).await.unwrap();
        match next(&mut ws).await {
            CoordinatorMessage::Welcome { number, name, .. } => (number, name),
            m => panic!("not welcomed: {m:?}"),
        }
    };
    let code = Some(room.join_code.as_str());
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(join(first, code, "native").await, (Some(1), None));
    // A browser uses up no number.
    assert_eq!(join(Uuid::new_v4(), code, "webgpu").await, (None, None));
    assert_eq!(join(second, code, "native").await, (Some(2), None));
    assert_eq!(join(first, code, "native").await, (Some(1), None));
    // Another network counts its own; the public one does not count.
    let elsewhere = Some(other.join_code.as_str());
    assert_eq!(join(second, elsewhere, "native").await, (Some(1), None));
    assert_eq!(join(first, None, "native").await, (None, None));

    let path = format!("/api/networks/{}/devices", room.id);
    let seen: Vec<DeviceView> = owner.get(&path).await.json().await.unwrap();
    let id = |n: u32| seen.iter().find(|d| d.number == Some(n)).unwrap().id;
    let named = json!({ "name": "До вратата" });
    owner.patch(&format!("{path}/{}", id(1)), named).await;
    assert_eq!(
        join(first, code, "native").await,
        (Some(1), Some("До вратата".into()))
    );
    let gone = format!("{path}/{}", id(2));
    owner.send(reqwest::Method::DELETE, &gone, json!({})).await;
    assert_eq!(join(Uuid::new_v4(), code, "native").await, (Some(3), None));
    let removed: Option<String> = sqlx::query_scalar(
        "SELECT thing FROM journal WHERE network_id = $1 AND action = 'device_removed'",
    )
    .bind(room.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(removed.as_deref(), Some("Компютър 2"));
}

/// A whole room is switched on at once.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn computers_that_join_at_once_get_different_numbers(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let room = owner.create_network("Кабинет 12").await;
    let joins = (0..30).map(|_| {
        let url = format!("ws://{addr}/ws/worker");
        let hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,
            "client_version":"t","client_id":Uuid::new_v4(),"join_code":room.join_code,
            "device":{"backend":"native","vendor":"cpu","architecture":"x86_64"}});
        async move {
            let (mut ws, _) = connect_async(url).await.unwrap();
            ws.send(Message::text(hello.to_string())).await.unwrap();
            match next(&mut ws).await {
                CoordinatorMessage::Welcome { number, .. } => number.unwrap(),
                m => panic!("not welcomed: {m:?}"),
            }
        }
    });
    let mut numbers = futures_util::future::join_all(joins).await;
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=30).collect::<Vec<u32>>());
}

/// Spec 0051: a computer somebody uses is on the page, and is given nothing to compute.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_computer_in_use_says_it_is_there_and_gets_no_work(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let network = owner.create_network("Кабинет 12").await;
    let job = owner.pi_job(network.id, 4).await;
    let list = async || -> Vec<DeviceView> {
        let path = format!("/api/networks/{}/devices", network.id);
        owner.get(&path).await.json().await.unwrap()
    };
    let (key, _) = worker_core::DeviceKey::generate().unwrap();
    let options = |code: &str, resting: bool| {
        let device = protocol::DeviceInfo {
            backend: protocol::Backend::Native,
            vendor: "cpu".into(),
            architecture: "x86_64".into(),
            max_buffer_size: None,
            capabilities: Vec::new(),
        };
        let url = format!("ws://{addr}/ws/worker");
        let mut o = worker_core::Options::new(url, "swarm-agent-0.1.2", device);
        o.join_code = Some(code.to_owned());
        o.exit_when_idle = true;
        o.resting = resting;
        o
    };
    let engine = || {
        std::sync::Arc::new(worker_core::Reference {
            fuel: worker_core::DEFAULT_FUEL,
        })
    };

    let mut here = options(&network.join_code, true);
    here.device_key = Some(std::sync::Arc::new(key));
    here.device_name = Some("LAB-07".into());
    worker_core::run(here.clone(), engine()).await.unwrap();
    let seen = list().await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].name.as_deref(), Some("LAB-07"));
    assert!(seen[0].resting && !seen[0].online);
    assert_eq!(owner.job(network.id, job.id).await.units_done, 0);
    let workers: i64 = sqlx::query_scalar("SELECT count(*) FROM workers")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(workers, 0, "a check-in is not a connection to give work to");

    // Silent for too long: no longer known to be there.
    sqlx::query("UPDATE devices SET resting_at = now() - interval '1 hour'")
        .execute(&db)
        .await
        .unwrap();
    assert!(!list().await[0].resting);

    // Free again: the same device, computing.
    worker_core::run(here.clone(), engine()).await.unwrap();
    here.resting = false;
    worker_core::run(here, engine()).await.unwrap();
    let seen = list().await;
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].resting);
    assert_eq!(owner.job(network.id, job.id).await.units_done, 4);

    // The answer to a wrong code is the same as for one that computes.
    let refused = worker_core::run(options("nope", true), engine()).await;
    let error = format!("{:#}", refused.unwrap_err());
    assert!(error.contains("this network does not exist"), "{error}");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn known_answers_never_come_from_another_clients_network(db: PgPool) {
    let addr = serve(
        db.clone(),
        Config {
            new_client_honeypot_rate: 1.0,
            ..config()
        },
    )
    .await;
    let owner = Browser::admin(&addr).await;
    let (a, b) = (
        owner.create_network("A").await,
        owner.create_network("B").await,
    );
    // B has a finished, verified job: candidate known answers.
    let job_b = owner.pi_job(b.id, 6).await;
    sim_worker::run(sim(&addr, Some(&b.join_code)))
        .await
        .unwrap();
    assert_eq!(owner.job(b.id, job_b.id).await.units_done, 6);

    // A device of A asking for work is never handed one of B's units.
    for _ in 0..10 {
        let (mut ws, _) = device(&addr, Some(&a.join_code), Uuid::now_v7()).await;
        assert!(matches!(
            request_work(&mut ws).await,
            CoordinatorMessage::NoWork { .. }
        ));
    }
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_owners_controls_reach_a_connected_device(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Lab").await;
    owner.pi_job(lab.id, 50).await;
    let client = Uuid::now_v7();
    let (mut ws, control) = device(&addr, Some(&lab.join_code), client).await;
    assert_eq!(control, DeviceControl::Running);
    assert!(matches!(
        request_work(&mut ws).await,
        CoordinatorMessage::Assign { .. }
    ));

    let devices: Vec<DeviceView> = owner
        .get(&format!("/api/networks/{}/devices", lab.id))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(devices.len(), 1);
    assert!(devices[0].online);
    let dev = format!("/api/networks/{}/devices/{}", lab.id, devices[0].id);

    // Paused: told at once, and no work.
    assert_eq!(
        owner
            .patch(&dev, json!({ "paused": true, "name": "PC 5" }))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::PausedByOwner,
            ..
        }
    ));
    assert!(matches!(
        request_work(&mut ws).await,
        CoordinatorMessage::NoWork { .. }
    ));
    owner.patch(&dev, json!({ "paused": false })).await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::Running,
            ..
        }
    ));

    // The whole network, and a lower power limit.
    let net = format!("/api/networks/{}", lab.id);
    owner
        .patch(&net, json!({ "paused": true, "max_power": 25 }))
        .await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::NetworkPaused,
            max_power: 25
        }
    ));
    owner.patch(&net, json!({ "paused": false })).await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::Running,
            ..
        }
    ));

    // Hours that never open: outside hours.
    owner
        .patch(
            &net,
            json!({ "hours": { "timezone": "Europe/Sofia", "windows": [] } }),
        )
        .await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::OutsideHours { resumes_at: None },
            ..
        }
    ));
    owner.patch(&net, json!({ "hours": null })).await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::Running,
            ..
        }
    ));

    // Approval: a new device waits until admitted.
    owner.patch(&net, json!({ "join_mode": "approval" })).await;
    let (mut newcomer, control) = device(&addr, Some(&lab.join_code), Uuid::now_v7()).await;
    assert_eq!(control, DeviceControl::PendingApproval);
    assert!(matches!(
        request_work(&mut newcomer).await,
        CoordinatorMessage::NoWork { .. }
    ));
    let devices: Vec<DeviceView> = owner
        .get(&format!("/api/networks/{}/devices", lab.id))
        .await
        .json()
        .await
        .unwrap();
    let pending = devices
        .iter()
        .find(|d| d.status == protocol::api::DeviceStatus::Pending)
        .unwrap();
    owner
        .patch(
            &format!("/api/networks/{}/devices/{}", lab.id, pending.id),
            json!({ "approve": true }),
        )
        .await;
    assert!(matches!(
        next(&mut newcomer).await,
        CoordinatorMessage::Control {
            control: DeviceControl::Running,
            ..
        }
    ));

    // Removed: told, disconnected, and kept out.
    assert_eq!(
        owner
            .send(reqwest::Method::DELETE, &dev, json!({}))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control {
            control: DeviceControl::Removed,
            ..
        }
    ));
    let (mut again, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    again
        .send(Message::text(
            json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"t",
                "device":{"backend":"native","vendor":"x","architecture":"x"},
                "client_id": client, "join_code": lab.join_code})
            .to_string(),
        ))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut again).await,
        CoordinatorMessage::Error { .. }
    ));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn live_streams_carry_only_their_network(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let (a, b) = (
        owner.create_network("A").await,
        owner.create_network("B").await,
    );
    let viewer = owner.invite_member(a.id, "viewer", "v@school.bg").await;

    // The members-only stream needs a session.
    let anonymous = connect_async(format!("ws://{addr}/ws/networks/{}/live", a.id)).await;
    assert!(anonymous.is_err(), "no session, no stream");
    let login = Client::new()
        .post(format!("http://{addr}/api/auth/login"))
        .header("origin", format!("http://{addr}"))
        .json(&json!({ "email": "v@school.bg", "password": "member password" }))
        .send()
        .await
        .unwrap();
    let cookie = login.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let request = |network: Uuid| {
        let mut r = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
            format!("ws://{addr}/ws/networks/{network}/live"),
        )
        .unwrap();
        r.headers_mut().insert("cookie", cookie.parse().unwrap());
        r
    };
    assert!(
        connect_async(request(b.id)).await.is_err(),
        "not a member of B"
    );
    let (mut live, _) = connect_async(request(a.id)).await.unwrap();
    let snapshot: DashboardEvent = serde_json::from_str(&next_text(&mut live).await).unwrap();
    assert!(matches!(snapshot, DashboardEvent::Snapshot { .. }));

    // A device of B, then one of A: A's stream and summary see only A's.
    let summary_url = format!("ws://{addr}/ws/join/{}/summary", a.join_code);
    let (mut summary, _) = connect_async(&summary_url).await.unwrap();
    let (_in_b, _) = device(&addr, Some(&b.join_code), Uuid::now_v7()).await;
    let (_in_a, _) = device(&addr, Some(&a.join_code), Uuid::now_v7()).await;
    let joined: DashboardEvent = serde_json::from_str(&next_text(&mut live).await).unwrap();
    assert!(
        matches!(joined, DashboardEvent::WorkerJoined { .. }),
        "the first event is A's device, not B's: {joined:?}"
    );
    let mut last = None;
    for _ in 0..4 {
        let s: NetworkSummary = serde_json::from_str(&next_text(&mut summary).await).unwrap();
        let done = s.devices_server == 1;
        last = Some(s);
        if done {
            break;
        }
    }
    let last = last.unwrap();
    assert_eq!((last.name.as_str(), last.devices_server), ("A", 1));
    drop(viewer);

    // The public dashboard stream never shows other networks' devices.
    let (mut public, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    let snapshot: DashboardEvent = serde_json::from_str(&next_text(&mut public).await).unwrap();
    assert!(matches!(snapshot, DashboardEvent::Snapshot { workers, .. } if workers.is_empty()));
    assert_eq!(
        reqwest::get(format!("http://{addr}/api/join/{}", a.join_code))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        reqwest::get(format!("http://{addr}/api/join/unknown"))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
}

/// Like [`serve`], with the configuration exactly as given (the public network open only
/// if it says so), and the coordinator's state at hand.
async fn serve_as_given(db: PgPool, config: Config) -> (String, AppState) {
    accounts::ensure_admin(&db, ADMIN.0, ADMIN.1).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let state = State::new(db, config);
    let app = coordinator::router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, state)
}

/// A coordinator that lacks its submit token keeps the public network closed to anyone
/// who does not sign in; its admins still run it. Open only on a development machine
/// that asks for it, and never once a token is set (spec 0016).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_public_network_stays_closed_without_its_token(db: PgPool) {
    let job =
        json!({ "template": "pi", "params": { "units": 2, "samples_per_unit": 1024, "seed": 1 } });
    let public = format!("/api/networks/{PUBLIC_NETWORK}");

    let (addr, _) = serve_as_given(db.clone(), config()).await;
    let stranger = Browser::new(&addr);
    assert_eq!(
        stranger.post("/api/jobs", job.clone()).await.status(),
        StatusCode::UNAUTHORIZED
    );
    for path in ["devices", "keys", "members"] {
        let res = stranger.get(&format!("{public}/{path}")).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    let cheaters = json!({ "count": 1, "collude": false });
    assert_eq!(
        stranger
            .post(&format!("{public}/chaos/cheaters"), cheaters)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let admin = Browser::admin(&addr).await;
    assert_eq!(
        admin.post("/api/jobs", job.clone()).await.status(),
        StatusCode::CREATED
    );

    let open = Config {
        open_public: true,
        ..config()
    };
    let (dev, _) = serve_as_given(db.clone(), open).await;
    assert_eq!(
        Browser::new(&dev)
            .post("/api/jobs", job.clone())
            .await
            .status(),
        StatusCode::CREATED
    );

    let with_token = Config {
        open_public: true,
        submit_token: Some("organiser password".into()),
        ..config()
    };
    let (prod, _) = serve_as_given(db, with_token).await;
    assert_eq!(
        Browser::new(&prod).post("/api/jobs", job).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

/// Sign-ins check passwords a few at a time. While every check is taken, a sign-in
/// waits, then is told to try again, and that never counts as a wrong password against
/// the account (spec 0016).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn sign_ins_wait_for_a_free_password_check(db: PgPool) {
    let config = Config {
        sign_in_wait: Duration::from_millis(200),
        ..config()
    };
    let (addr, state) = serve_as_given(db, config).await;
    let browser = Browser::new(&addr);

    let every_check = state
        .sign_ins
        .acquire_many(auth::SIGN_IN_CHECKS as u32)
        .await
        .unwrap();
    // More than the eight wrong passwords that lock an email for a while.
    for _ in 0..10 {
        assert_eq!(
            browser.login(ADMIN.0, ADMIN.1).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }
    drop(every_check);
    assert_eq!(
        browser.login(ADMIN.0, ADMIN.1).await.status(),
        StatusCode::OK
    );
}

/// Every coordinator response, errors included, says it is no page: not to be framed,
/// sniffed into a script, or followed with a Referer (spec 0016).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn responses_carry_security_headers(db: PgPool) {
    let (addr, _) = serve_as_given(db, config()).await;
    let browser = Browser::new(&addr);
    for path in [
        "/healthz",
        "/api/me",
        "/api/jobs/not-a-job",
        "/api/no-such-route",
    ] {
        let res = browser.get(path).await;
        let headers = res.headers();
        assert_eq!(
            headers["content-security-policy"], "default-src 'none'; frame-ancestors 'none'",
            "{path}"
        );
        assert_eq!(headers["x-content-type-options"], "nosniff", "{path}");
        assert_eq!(headers["x-frame-options"], "DENY", "{path}");
        assert_eq!(headers["referrer-policy"], "no-referrer", "{path}");
    }
}

/// A sign-in given up halfway (the client hung up and its request was dropped) keeps its
/// password check's slot until the check is done, so clients that hang up at once
/// cannot run more checks than the limit (spec 0016).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_abandoned_sign_in_keeps_its_slot_until_its_check_ends(db: PgPool) {
    let state = State::new(db, config());
    let sign_ins: Vec<_> = (0..auth::SIGN_IN_CHECKS)
        .map(|_| {
            let state = state.clone();
            tokio::spawn(async move { auth::check_sign_in(&state, "a guess".into(), None).await })
        })
        .collect();
    while state.sign_ins.available_permits() > 0 {
        tokio::task::yield_now().await;
    }
    for sign_in in &sign_ins {
        sign_in.abort();
    }
    for sign_in in sign_ins {
        assert!(sign_in.await.unwrap_err().is_cancelled());
    }
    assert_eq!(
        state.sign_ins.available_permits(),
        0,
        "the checks still run"
    );

    let all_free = async {
        while state.sign_ins.available_permits() < auth::SIGN_IN_CHECKS {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), all_free)
        .await
        .expect("every slot is free once the checks end");
}

/// Spec 0018: a job that asks for two agreeing results stalls when only one device is
/// online. The owner can accept what that device answered; nobody else can.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_owner_accepts_the_results_a_lone_device_gave(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Кабинет").await;
    let viewer = owner.invite_member(lab.id, "viewer", "v@school.bg").await;

    let mut body = sim_worker::pi_job(2, 1000, 7);
    body["quorum"] = json!(2);
    let res = owner
        .post(&format!("/api/networks/{}/jobs", lab.id), body)
        .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let job: JobSummary = res.json().await.unwrap();

    // The one device answers both units.
    let (mut ws, _) = device(&addr, Some(&lab.join_code), Uuid::now_v7()).await;
    for _ in 0..2 {
        let CoordinatorMessage::Assign {
            lease_id,
            template,
            params,
            ..
        } = request_work(&mut ws).await
        else {
            panic!("expected a unit");
        };
        let output = sim_worker::compute(&template.id, template.version, &params).unwrap();
        ws.send(Message::text(
            json!({"type":"result","lease_id":lease_id,"output":output,"elapsed_ms":1}).to_string(),
        ))
        .await
        .unwrap();
        assert!(matches!(
            next(&mut ws).await,
            CoordinatorMessage::Ack { accepted: true, .. }
        ));
    }
    // It cannot check itself: nothing more for it, and the job waits.
    assert!(matches!(
        request_work(&mut ws).await,
        CoordinatorMessage::NoWork { .. }
    ));
    assert_eq!(owner.job(lab.id, job.id).await.units_done, 0);

    let path = format!("/api/networks/{}/jobs/{}/accept-unchecked", lab.id, job.id);
    assert_eq!(
        viewer.post(&path, json!({})).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(owner.job(lab.id, job.id).await.units_done, 0);

    let res = owner.post(&path, json!({})).await;
    assert_eq!(res.status(), StatusCode::OK, "{:?}", res.text().await);
    let done: JobSummary = res.json().await.unwrap();
    assert_eq!(done.units_done, 2);
    assert_eq!(done.status, protocol::JobStatus::Done);
    assert!(done.result.is_some());
}

/// Feature flags (spec 0020): only the platform admin switches them, everyone reads
/// them, and the server refuses a feature that is off whatever the client sends.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn feature_flags_switch_features_off_on_the_server(db: PgPool) {
    let addr = serve(db, config()).await;
    let anyone = Browser::new(&addr);
    let states: Value = anyone.get("/api/flags").await.json().await.unwrap();
    assert_eq!(
        states,
        json!({ "access_requests": true, "ai_images": true, "ai_jobs": true, "chaos_panel": true, "public_programs": true })
    );

    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Кабинет 12").await;
    let member = admin
        .invite_member(network.id, "admin", "teacher@swarm.test")
        .await;
    let off = json!({ "enabled": false });
    assert_eq!(
        anyone
            .patch("/api/admin/flags/ai_jobs", off.clone())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        member
            .patch("/api/admin/flags/ai_jobs", off.clone())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        member.get("/api/admin/flags").await.status(),
        StatusCode::FORBIDDEN
    );

    let flags: Vec<FeatureFlag> = admin.get("/api/admin/flags").await.json().await.unwrap();
    assert_eq!(flags.len(), 5);
    assert!(flags.iter().all(|f| f.enabled && !f.description.is_empty()));

    let res = admin.patch("/api/admin/flags/ai_jobs", off.clone()).await;
    assert_eq!(res.status(), StatusCode::OK);
    let flag: FeatureFlag = res.json().await.unwrap();
    assert!(!flag.enabled);
    assert!(flag.updated_by.is_some());
    let states: Value = anyone.get("/api/flags").await.json().await.unwrap();
    assert_eq!(states["ai_jobs"], false);

    // Refused before anything else is looked at, for the network's own admin too.
    let ai_job = json!({ "template": "ai", "params": {} });
    let jobs = format!("/api/networks/{}/jobs", network.id);
    let res = member.post(&jobs, ai_job.clone()).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let error: Value = res.json().await.unwrap();
    assert!(error["error"].as_str().unwrap().contains("switched off"));
    let texts = json!({ "template": "chat", "params": { "prompts": ["x"] } });
    assert_eq!(
        member.post(&jobs, texts).await.status(),
        StatusCode::CONFLICT
    );

    admin
        .patch("/api/admin/flags/public_programs", off.clone())
        .await;
    let res = member
        .post(
            &jobs,
            json!({ "template": "program", "params": {}, "public": true }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    admin
        .patch("/api/admin/flags/chaos_panel", off.clone())
        .await;
    let res = member
        .post(
            &format!("/api/networks/{}/chaos/cheaters", network.id),
            json!({ "count": 1, "collude": false }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    assert_eq!(
        admin
            .patch("/api/admin/flags/no_such_flag", off)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    // Switched on again, the same request reaches the template's own checks.
    admin
        .patch("/api/admin/flags/ai_jobs", json!({ "enabled": true }))
        .await;
    assert_eq!(
        member.post(&jobs, ai_job).await.status(),
        StatusCode::BAD_REQUEST
    );

    // Pictures have a switch of their own.
    let picture = json!({ "template": "img", "params": {} });
    assert_eq!(
        member.post(&jobs, picture.clone()).await.status(),
        StatusCode::BAD_REQUEST
    );
    admin
        .patch("/api/admin/flags/ai_images", json!({ "enabled": false }))
        .await;
    assert_eq!(
        member.post(&jobs, picture).await.status(),
        StatusCode::CONFLICT
    );
}

/// `coordinator password-reset EMAIL`: a leaked or forgotten password is replaced, every
/// session of the account ends, and the account keeps its role.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_password_reset_ends_the_sessions_and_keeps_the_role(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Кабинет 12").await;
    let viewer = admin
        .invite_member(network.id, "viewer", "viewer@swarm.test")
        .await;
    assert_eq!(viewer.get("/api/me").await.status(), StatusCode::OK);

    assert!(
        accounts::reset_password(&db, "Viewer@Swarm.test", "a new password 123")
            .await
            .unwrap()
    );
    assert!(
        !accounts::reset_password(&db, "nobody@swarm.test", "x")
            .await
            .unwrap()
    );

    // The signed-in browser is signed out; the old password no longer works.
    assert_eq!(
        viewer.get("/api/me").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let again = Browser::new(&addr);
    assert_eq!(
        again
            .login("viewer@swarm.test", "member password")
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        again
            .login("viewer@swarm.test", "a new password 123")
            .await
            .status(),
        StatusCode::OK
    );
    let networks: Vec<NetworkView> = again.get("/api/networks").await.json().await.unwrap();
    assert_eq!(networks.len(), 1);
    assert_eq!(networks[0].role, protocol::api::Role::Viewer);
    let me: Me = again.get("/api/me").await.json().await.unwrap();
    assert!(!me.is_admin);
}

/// PostgreSQL cannot store a NUL character in text or JSON. A request carrying one is the
/// client's mistake (400 with a reason), not a server error (found by API fuzzing).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn text_with_a_nul_character_is_refused_not_a_server_error(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let res = admin
        .post("/api/networks", json!({ "name": "Кабинет\u{0}12" }))
        .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"], "text must not contain the NUL character");

    let network = admin.create_network("Кабинет 12").await;
    let res = admin
        .patch(
            &format!("/api/networks/{}", network.id),
            json!({ "name": "\u{0}" }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // In JSON (jsonb) too: the error PostgreSQL itself raises becomes the same 400.
    let e = sqlx::query("SELECT $1::jsonb")
        .bind(json!({ "name": "a\u{0}b" }))
        .execute(&db)
        .await
        .unwrap_err();
    let res = axum::response::IntoResponse::into_response(coordinator::api::AppError::from(e));
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

/// Idle telemetry of native agents (spec 0022): hours kept per device of a network,
/// the latest value of an hour winning, inconsistent and future hours dropped, the
/// public network keeping none, and the report counting only opening hours.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn telemetry_hours_are_kept_per_device_and_reported_in_opening_hours(db: PgPool) {
    use jiff::{ToSpan, Zoned, civil::Weekday, tz::TimeZone};
    use protocol::{HourTelemetry, api::TelemetryReport};

    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Lab").await;
    let other = owner.create_network("Other").await;

    // Last week's Monday and Saturday, in the default time zone.
    let tz = TimeZone::get("Europe/Sofia").unwrap();
    let today = Zoned::now().with_time_zone(tz.clone()).date();
    let monday = today
        .checked_sub((today.weekday().to_monday_zero_offset() as i32 + 7).days())
        .unwrap();
    assert_eq!(monday.weekday(), Weekday::Monday);
    let at = |day: jiff::civil::Date, hour: i8| {
        day.at(hour, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap()
            .timestamp()
            .as_second()
    };
    let hour = |start: i64, on: u16, idle: u16, in_use: u16, computing: u16| HourTelemetry {
        hour: start,
        on,
        idle,
        in_use,
        computing,
        on_battery: 0,
        idle_after_minutes: 5,
    };
    let send = async |ws: &mut Ws, hours: Vec<HourTelemetry>| {
        let msg = protocol::WorkerMessage::Telemetry { hours };
        ws.send(Message::text(serde_json::to_string(&msg).unwrap()))
            .await
            .unwrap();
        match next(ws).await {
            CoordinatorMessage::TelemetryStored { through } => through,
            other => panic!("expected telemetry_stored, got {other:?}"),
        }
    };

    let (mut pc1, _) = device(&addr, Some(&lab.join_code), Uuid::new_v4()).await;
    let lesson = at(monday, 10);
    let evening = at(monday, 20);
    let saturday = at(monday.checked_add(5.days()).unwrap(), 10);
    let future = Zoned::now().timestamp().as_second() / 3600 * 3600 + 7200;
    let through = send(
        &mut pc1,
        vec![
            hour(lesson, 60, 45, 10, 30),
            hour(evening, 60, 60, 0, 60),
            hour(saturday, 30, 30, 0, 0),
            hour(lesson + 3600, 70, 0, 0, 0), // 70 minutes in an hour
            hour(lesson + 1800, 10, 0, 0, 0), // not on the hour
            hour(future, 10, 10, 0, 0),
        ],
    )
    .await;
    assert_eq!(through, future, "everything received may be forgotten");
    // The hour in progress comes again, with more minutes: the latest wins.
    send(&mut pc1, vec![hour(lesson, 60, 50, 10, 30)]).await;

    let (mut pc2, _) = device(&addr, Some(&lab.join_code), Uuid::new_v4()).await;
    send(&mut pc2, vec![hour(lesson, 40, 10, 30, 0)]).await;
    // The public network keeps no telemetry.
    let (mut public, _) = device(&addr, None, Uuid::new_v4()).await;
    send(&mut public, vec![hour(lesson, 60, 60, 0, 0)]).await;
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM device_hours")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored, 4, "pc1: lesson, evening, Saturday; pc2: lesson");

    let report = async |query: &str| -> TelemetryReport {
        let res = owner
            .get(&format!("/api/networks/{}/telemetry?{query}", lab.id))
            .await;
        assert_eq!(res.status(), StatusCode::OK, "{query}");
        res.json().await.unwrap()
    };
    let week = format!("from={monday}&to={}", monday.checked_add(6.days()).unwrap());
    // School days 08–15: only the lesson hour of each PC.
    let r = report(&week).await;
    assert_eq!((r.open_from, r.open_to, r.weekdays), (8, 15, true));
    assert_eq!(r.timezone, "Europe/Sofia");
    assert_eq!(r.devices.len(), 2);
    assert_eq!((r.total.on, r.total.idle, r.total.in_use), (100, 60, 40));
    assert_eq!(r.total.idle_share, Some(0.6));
    let shares: Vec<_> = r
        .devices
        .iter()
        .map(|d| (d.totals.on, d.totals.idle))
        .collect();
    assert!(shares.contains(&(60, 50)) && shares.contains(&(40, 10)));
    // The whole week, every hour.
    let r = report(&format!("{week}&open_from=0&open_to=24&weekdays=false")).await;
    assert_eq!(
        (r.total.on, r.total.idle, r.total.computing),
        (190, 150, 90)
    );
    // Bad windows.
    for bad in [
        "open_from=15&open_to=8",
        "open_to=25",
        "from=2026-13-01",
        "from=2025-01-01&to=2026-06-01",
    ] {
        let res = owner
            .get(&format!("/api/networks/{}/telemetry?{bad}", lab.id))
            .await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
    // Another network sees none of it; a viewer of this one does.
    let r: TelemetryReport = owner
        .get(&format!("/api/networks/{}/telemetry?{week}", other.id))
        .await
        .json()
        .await
        .unwrap();
    assert!(r.devices.is_empty() && r.total.idle_share.is_none());
    let viewer = owner
        .invite_member(lab.id, "viewer", "viewer@swarm.test")
        .await;
    assert_eq!(
        viewer
            .get(&format!("/api/networks/{}/telemetry?{week}", lab.id))
            .await
            .status(),
        StatusCode::OK
    );
    let outsider = owner
        .invite_member(other.id, "owner", "outsider@swarm.test")
        .await;
    assert_eq!(
        outsider
            .get(&format!("/api/networks/{}/telemetry?{week}", lab.id))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

/// Agent harnesses through Рояк (spec 0027): `/v1/models` lists what the private
/// network's connected devices hold; a chat request is answered by one of them, ahead of
/// work already waiting, with tool calls passed through and server-sent events on
/// request; the public network and unknown keys are refused.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn harnesses_chat_through_a_private_networks_devices(db: PgPool) {
    use protocol::templates::code;
    let addr = serve(
        db,
        Config {
            submit_token: Some("public-token".into()),
            ..config()
        },
    )
    .await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 3").await;
    let res = admin
        .post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "harness" }),
        )
        .await;
    let key: CreatedApiKey = res.json().await.unwrap();
    let http = Client::new();
    let url = |p: &str| format!("http://{addr}{p}");
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();

    // Refused: no key, an unknown key, the public network's token.
    for (key, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("swk_nonsense"), StatusCode::UNAUTHORIZED),
        (Some("public-token"), StatusCode::FORBIDDEN),
    ] {
        let mut req = http.get(url("/v1/models"));
        if let Some(k) = key {
            req = req.bearer_auth(k);
        }
        assert_eq!(req.send().await.unwrap().status(), status, "{key:?}");
    }
    let models = |http: Client, key: String| async move {
        let list: Value = http
            .get(url("/v1/models"))
            .bearer_auth(key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        list["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(models(http.clone(), key.key.clone()).await.is_empty());

    // Work already waiting in the network, then a device holding the model joins.
    let waiting = http
        .post(url(&format!("/api/networks/{}/jobs", network.id)))
        .bearer_auth(&key.key)
        .json(&sim_worker::pi_job(400, 1 << 20, 7))
        .send()
        .await
        .unwrap();
    assert_eq!(waiting.status(), StatusCode::CREATED);
    let waiting: JobSummary = waiting.json().await.unwrap();
    let mut device = sim(&addr, Some(&network.join_code));
    device.exit_when_idle = false;
    device.writer = Some((
        model.clone(),
        sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        })),
    ));
    let running = tokio::spawn(sim_worker::run(device));
    for _ in 0..100 {
        if !models(http.clone(), key.key.clone()).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        models(http.clone(), key.key.clone()).await,
        vec![model.clone()]
    );

    // A plain answer, ahead of the 400 waiting units.
    let answer: Value = http
        .post(url("/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "hello"}]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(answer["choices"][0]["message"]["content"], "echo: hello");
    let pi: JobSummary = admin
        .get(&format!("/api/networks/{}/jobs/{}", network.id, waiting.id))
        .await
        .json()
        .await
        .unwrap();
    assert!(
        pi.units_done < pi.units_total,
        "the chat waited for the whole job"
    );

    // Tools pass through; streamed, it is one chunk and [DONE].
    let res = http
        .post(url("/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "stream": true,
                      "messages": [{"role": "user", "content": "run the tests"}],
                      "tools": [{"type": "function", "function": {"name": "run_tests", "parameters": {}}}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let body = res.text().await.unwrap();
    let events: Vec<&str> = body
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .collect();
    assert_eq!(events.last(), Some(&"[DONE]"));
    // The answer's end, with the tool call (spec 0033: the first chunk only opens it).
    let chunk: Value = serde_json::from_str(events[events.len() - 2]).unwrap();
    assert_eq!(
        chunk["choices"][0]["delta"]["tool_calls"][0]["function"]["name"],
        "run_tests"
    );
    assert_eq!(chunk["choices"][0]["finish_reason"], "tool_calls");

    // An unknown model, and chat jobs through the ordinary job API, are refused.
    let unknown = http
        .post(url("/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": "gpt-5", "messages": [{"role": "user", "content": "x"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    let sideways = http
        .post(url(&format!("/api/networks/{}/jobs", network.id)))
        .bearer_auth(&key.key)
        .json(&json!({"template": "chat", "params": {"model": model, "messages": [{"role": "user", "content": "x"}]}}))
        .send()
        .await
        .unwrap();
    assert_eq!(sideways.status(), StatusCode::BAD_REQUEST);

    // A setting the model refuses comes back as its refusal, at once.
    let refused = http
        .post(url("/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "reasoning_effort": "medium",
                      "messages": [{"role": "user", "content": "x"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let body: Value = refused.json().await.unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("reasoning_effort"),
        "{body}"
    );

    // The device leaves: no model is listed, and a request is told so soon.
    running.abort();
    for _ in 0..100 {
        if models(http.clone(), key.key.clone()).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(models(http.clone(), key.key.clone()).await.is_empty());
    let started = std::time::Instant::now();
    let nobody = http
        .post(url("/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "x"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(nobody.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// A harness that hangs up before its answer leaves no job behind (spec 0027).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_chat_whose_harness_hangs_up_is_cancelled(db: PgPool) {
    use protocol::templates::code;
    let addr = serve(db, config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 4").await;
    let key: CreatedApiKey = admin
        .post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "harness" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();
    // A slow device: five seconds an answer.
    let mut device = sim(&addr, Some(&network.join_code));
    device.exit_when_idle = false;
    device.delay = Duration::from_secs(5);
    device.writer = Some((
        model.clone(),
        sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        })),
    ));
    let running = tokio::spawn(sim_worker::run(device));
    tokio::time::sleep(Duration::from_millis(500)).await;

    let gave_up = Client::builder()
        .timeout(Duration::from_millis(800))
        .build()
        .unwrap()
        .post(format!("http://{addr}/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "x"}]}))
        .send()
        .await;
    assert!(gave_up.is_err(), "the harness was to give up first");
    let mut status = None;
    for _ in 0..50 {
        let jobs: Vec<JobSummary> = admin
            .get(&format!("/api/networks/{}/jobs", network.id))
            .await
            .json()
            .await
            .unwrap();
        status = jobs.first().map(|j| (j.status, j.error.clone()));
        if status
            .as_ref()
            .is_some_and(|(s, _)| *s == protocol::JobStatus::Failed)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (status, error) = status.expect("the chat job");
    assert_eq!(status, protocol::JobStatus::Failed);
    assert_eq!(error.as_deref(), Some(coordinator::db::CANCELLED));
    running.abort();
}

/// Which device answers (spec 0027): two conversations at once go to two devices, each
/// conversation's next turn to the device that holds it, and a conversation whose device
/// is switched off is answered by another at once.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn conversations_stay_on_their_device_and_spread_over_devices(db: PgPool) {
    use protocol::templates::code;
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 5").await;
    let key: CreatedApiKey = admin
        .post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "harnesses" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();
    let holder = || {
        let mut device = sim(&addr, Some(&network.join_code));
        device.exit_when_idle = false;
        device.delay = Duration::from_millis(700);
        device.writer = Some((
            model.clone(),
            sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
                solution: String::new(),
                rounds: 1,
                visible: vec![],
                tokens: 0,
            })),
        ));
        tokio::spawn(sim_worker::run(device))
    };
    let devices = [holder(), holder()];
    for _ in 0..100 {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workers WHERE network_id = $1 AND disconnected_at IS NULL",
        )
        .bind(network.id)
        .fetch_one(&db)
        .await
        .unwrap();
        if n == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let http = Client::new();
    let ask = |messages: Value| {
        let (http, key, model) = (http.clone(), key.key.clone(), model.clone());
        let url = format!("http://{addr}/v1/chat/completions");
        async move {
            let res = http
                .post(url)
                .bearer_auth(key)
                .json(&json!({"model": model, "messages": messages}))
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        }
    };
    // The device that answered a conversation's turn of `n` messages.
    let answered = |system: &'static str, n: usize| {
        let db = db.clone();
        async move {
            let turns: Vec<(Uuid, Kept)> = sqlx::query_as(
                "SELECT w.device_id, u.params FROM jobs j
                 JOIN units u ON u.job_id = j.id
                 JOIN leases l ON l.unit_id = u.id AND l.completed_at IS NOT NULL
                 JOIN workers w ON w.id = l.worker_id
                 WHERE j.template = 'chat'",
            )
            .fetch_all(&db)
            .await
            .unwrap();
            let turn = turns.iter().find(|(_, Kept(params))| {
                let messages = params["messages"].as_array().unwrap();
                messages[0]["content"] == system && messages.len() == n
            });
            turn.expect("the turn was answered").0
        }
    };
    let turn = |system: &str, n: usize| -> Value {
        let mut m = vec![json!({"role": "system", "content": system})];
        for i in 1..n {
            m.push(if i % 2 == 1 {
                json!({"role": "user", "content": format!("q{i}")})
            } else {
                json!({"role": "assistant", "content": format!("echo: q{}", i - 1)})
            });
        }
        Value::Array(m)
    };

    // Two conversations at once: two devices.
    tokio::join!(ask(turn("A", 2)), ask(turn("B", 2)));
    let a = answered("A", 2).await;
    let b = answered("B", 2).await;
    assert_ne!(a, b, "both conversations on one device");

    // Their next turns stay where they are.
    tokio::join!(ask(turn("A", 4)), ask(turn("B", 4)));
    assert_eq!(answered("A", 4).await, a);
    assert_eq!(answered("B", 4).await, b);
    ask(turn("A", 6)).await;
    assert_eq!(answered("A", 6).await, a);

    // A's device is paused in the console: A moves to B's device without waiting, and
    // stays there.
    let device_url = |device: Uuid| format!("/api/networks/{}/devices/{device}", network.id);
    assert_eq!(
        admin
            .patch(&device_url(a), json!({ "paused": true }))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let started = std::time::Instant::now();
    ask(turn("A", 8)).await;
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "waited {:?} for a paused device",
        started.elapsed()
    );
    assert_eq!(answered("A", 8).await, b);
    ask(turn("A", 10)).await;
    assert_eq!(answered("A", 10).await, b);

    // B's device is removed: nobody can answer, and the harness is told so.
    assert!(
        admin
            .send(reqwest::Method::DELETE, &device_url(b), json!({}))
            .await
            .status()
            .is_success()
    );
    let nobody = http
        .post(format!("http://{addr}/v1/chat/completions"))
        .bearer_auth(&key.key)
        .json(&json!({"model": model, "messages": turn("B", 6)}))
        .send()
        .await
        .unwrap();
    assert_eq!(nobody.status(), StatusCode::SERVICE_UNAVAILABLE);
    for d in devices {
        d.abort();
    }
}

/// The desktop app chats with its session and names the network (spec 0031): only an
/// admin or owner of a private network, and only from the coordinator's own origin.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_session_chats_through_a_network_it_administers(db: PgPool) {
    use protocol::templates::code;
    let addr = serve(db, config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 4").await;
    let viewer = admin
        .invite_member(network.id, "viewer", "viewer@swarm.test")
        .await;
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();
    let mut device = sim(&addr, Some(&network.join_code));
    device.exit_when_idle = false;
    device.writer = Some((
        model.clone(),
        sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        })),
    ));
    let running = tokio::spawn(sim_worker::run(device));

    let chat = |b: &Browser, net: Option<String>, origin: Option<String>| {
        let mut req = b
            .http
            .post(b.url("/v1/chat/completions"))
            .json(&json!({"model": model, "messages": [{"role": "user", "content": "hello"}]}));
        if let Some(n) = net {
            req = req.header(coordinator::openai::NETWORK_HEADER, n);
        }
        if let Some(o) = origin {
            req = req.header("origin", o);
        }
        req.send()
    };
    let mine = Some(network.id.to_string());
    // The device needs a moment to say it holds the model.
    let mut answer = None;
    for _ in 0..100 {
        let res = chat(&admin, mine.clone(), Some(admin.origin()))
            .await
            .unwrap();
        if res.status() == StatusCode::OK {
            answer = Some(res.json::<Value>().await.unwrap());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let answer = answer.expect("the admin's session is answered");
    assert_eq!(answer["choices"][0]["message"]["content"], "echo: hello");
    let listed = admin
        .http
        .get(admin.url("/v1/models"))
        .header(coordinator::openai::NETWORK_HEADER, network.id.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);

    for (who, net, origin, status) in [
        (&admin, None, Some(admin.origin()), StatusCode::UNAUTHORIZED),
        (
            &admin,
            Some("nonsense".to_string()),
            Some(admin.origin()),
            StatusCode::BAD_REQUEST,
        ),
        (
            &admin,
            mine.clone(),
            Some("https://evil.example".into()),
            StatusCode::FORBIDDEN,
        ),
        (&admin, mine.clone(), None, StatusCode::FORBIDDEN),
        (
            &viewer,
            mine.clone(),
            Some(viewer.origin()),
            StatusCode::FORBIDDEN,
        ),
        (
            &admin,
            Some(PUBLIC_NETWORK.to_string()),
            Some(admin.origin()),
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(
            chat(who, net.clone(), origin.clone())
                .await
                .unwrap()
                .status(),
            status,
            "{net:?} from {origin:?}"
        );
    }
    let stranger = Browser::new(&addr);
    assert_eq!(
        chat(&stranger, mine, Some(stranger.origin()))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    running.abort();
}

/// Answers that stream (spec 0033): the device's pieces arrive before its result, their
/// text is the answer's, tool calls come at the end, and a caller who leaves mid-stream
/// cancels the job.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_streamed_answer_arrives_in_pieces_before_the_result(db: PgPool) {
    use protocol::templates::code;
    let addr = serve(db, config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 5").await;
    let key: CreatedApiKey = admin
        .post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "harness" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();
    let mut device = sim(&addr, Some(&network.join_code));
    device.exit_when_idle = false;
    device.writer = Some((
        model.clone(),
        sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        })),
    ));
    let running = tokio::spawn(sim_worker::run(device));
    let http = Client::new();
    let ask = |body: Value| {
        http.post(format!("http://{addr}/v1/chat/completions"))
            .bearer_auth(&key.key)
            .json(&body)
            .send()
    };
    // The device needs a moment to say it holds the model.
    for _ in 0..100 {
        let res = ask(json!({"model": model, "messages": [{"role": "user", "content": "warm"}]}))
            .await
            .unwrap();
        if res.status() == StatusCode::OK {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    /// The events of a stream as they arrive, each with when it came.
    async fn events(mut res: reqwest::Response) -> Vec<(std::time::Instant, String)> {
        let mut out = vec![];
        let mut buffer = String::new();
        while let Some(bytes) = res.chunk().await.unwrap() {
            buffer.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(end) = buffer.find("\n\n") {
                let event: String = buffer.drain(..end + 2).collect();
                if let Some(data) = event.trim().strip_prefix("data: ") {
                    out.push((std::time::Instant::now(), data.to_owned()));
                }
            }
        }
        out
    }

    let words = "one two three four five six";
    let res = ask(json!({"model": model, "stream": true,
                         "messages": [{"role": "user", "content": words}]}))
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let got = events(res).await;
    assert_eq!(got.last().unwrap().1, "[DONE]");
    let chunks: Vec<(std::time::Instant, Value)> = got[..got.len() - 1]
        .iter()
        .map(|(t, d)| (*t, serde_json::from_str(d).unwrap()))
        .collect();
    assert_eq!(chunks[0].1["choices"][0]["delta"]["role"], "assistant");
    let text: String = chunks
        .iter()
        .filter_map(|(_, c)| c["choices"][0]["delta"]["content"].as_str())
        .collect();
    assert_eq!(
        text,
        format!("echo: {words}"),
        "the pieces are the whole text"
    );
    let last = &chunks.last().unwrap().1;
    assert_eq!(last["choices"][0]["finish_reason"], "stop");
    // Pieces came one by one, before the result: several content chunks, spread in time.
    let pieces: Vec<_> = chunks
        .iter()
        .filter(|(_, c)| {
            c["choices"][0]["delta"]["content"]
                .as_str()
                .is_some_and(|t| !t.is_empty())
                && c["choices"][0]["finish_reason"].is_null()
        })
        .collect();
    assert!(pieces.len() >= 5, "{} pieces", pieces.len());
    assert!(
        chunks.last().unwrap().0 - pieces[0].0 >= Duration::from_millis(150),
        "the first piece came well before the end"
    );

    // A tool call: no text to stream; the call and its finish reason at the end.
    let res = ask(json!({"model": model, "stream": true,
                         "messages": [{"role": "user", "content": "run the tests"}],
                         "tools": [{"type": "function", "function": {"name": "run_tests", "parameters": {}}}]}))
    .await
    .unwrap();
    let got = events(res).await;
    let last: Value = serde_json::from_str(&got[got.len() - 2].1).unwrap();
    assert_eq!(
        last["choices"][0]["delta"]["tool_calls"][0]["function"]["name"],
        "run_tests"
    );
    assert_eq!(last["choices"][0]["finish_reason"], "tool_calls");

    // A caller who reads the first piece and leaves: the job is cancelled.
    let long = vec!["word"; 200].join(" ");
    let mut res = ask(json!({"model": model, "stream": true,
                             "messages": [{"role": "user", "content": long}]}))
    .await
    .unwrap();
    let mut seen = String::new();
    while !seen.contains("echo") {
        seen.push_str(&String::from_utf8_lossy(
            &res.chunk().await.unwrap().unwrap(),
        ));
    }
    drop(res);
    let mut status = None;
    for _ in 0..100 {
        let jobs: Vec<JobSummary> = admin
            .get(&format!("/api/networks/{}/jobs", network.id))
            .await
            .json()
            .await
            .unwrap();
        status = jobs.first().map(|j| (j.status, j.error.clone()));
        if status
            .as_ref()
            .is_some_and(|(s, _)| *s == protocol::JobStatus::Failed)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (status, error) = status.expect("the chat job");
    assert_eq!(status, protocol::JobStatus::Failed);
    assert_eq!(error.as_deref(), Some(coordinator::db::CANCELLED));
    running.abort();
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn devices_diagnose_each_other_and_the_network_sees_its_health(db: PgPool) {
    use protocol::{
        api::{HealthReport, HealthSummary},
        heal::{Action, By, Check, Incident, Report},
        templates::code,
    };
    use worker_core::heal::HealDesk;
    let addr = serve(db, config()).await;
    let admin = Browser::admin(&addr).await;
    let network = admin.create_network("Lab 4").await;
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();
    let health = || async {
        let text = admin
            .get(&format!("/api/networks/{}/health", network.id))
            .await
            .text()
            .await
            .unwrap();
        serde_json::from_str::<HealthReport>(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
    };
    // Nothing yet, and the summary says so without asking a model.
    assert!(health().await.incidents.is_empty());
    let empty: HealthSummary = admin
        .post(
            &format!("/api/networks/{}/health/summary", network.id),
            json!({}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert!(empty.model.is_empty() && !empty.text.is_empty());

    // Three devices with a broken GPU, none with a model.
    let desks: Vec<std::sync::Arc<HealDesk>> = (0..3).map(|_| Default::default()).collect();
    let mut running = Vec::new();
    for desk in &desks {
        let mut d = sim(&addr, Some(&network.join_code));
        d.exit_when_idle = false;
        d.heal = Some(desk.clone());
        running.push(tokio::spawn(sim_worker::run(d)));
    }
    for _ in 0..100 {
        if desks.iter().all(|d| d.is_open()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(desks.iter().all(|d| d.is_open()), "welcome says heal");
    let report = Report {
        check: Check::Gpu,
        symptom: "3 GPU failures in 10 minutes".into(),
        tried: vec![],
        log: "wgpu: device lost; key swk_live_abcdef in /home/ivan/x".into(),
        os: "linux x86_64".into(),
        version: "0.1.2".into(),
        gpu: Some("Radeon".into()),
    };
    // No device of the network has a model: the answer says so.
    let none = desks[0]
        .diagnose(report.clone(), Duration::from_secs(30))
        .await
        .unwrap_err();
    assert!(none.contains("no other device"), "{none}");

    // A device with a model joins; the first device asks again (the one ask in flight
    // ended), and gets advice it may act on.
    let mut helper = sim(&addr, Some(&network.join_code));
    helper.exit_when_idle = false;
    helper.writer = Some((
        model.clone(),
        sim_worker::Writer(std::sync::Arc::new(|_| code::UnitOutput {
            solution: String::new(),
            rounds: 1,
            visible: vec![],
            tokens: 0,
        })),
    ));
    running.push(tokio::spawn(sim_worker::run(helper)));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let advice = desks[0]
        .diagnose(report.clone(), Duration::from_secs(30))
        .await
        .unwrap();
    assert_eq!(advice.action, Action::GpuOff);
    assert!(advice.explanation.contains("Устройството"));

    // Each records what it did; the network sees a pattern of three.
    for (i, desk) in desks.iter().enumerate() {
        desk.record(Incident {
            id: uuid::Uuid::new_v4(),
            at: time::OffsetDateTime::now_utc().unix_timestamp() * 1000 - i as i64 * 60_000,
            check: Check::Gpu,
            symptom: format!("{} GPU failures in 10 minutes", 3 + i),
            actions: vec![Action::GpuOff],
            by: if i == 0 { By::Peer } else { By::Rule },
            cause: (i == 0).then(|| advice.cause.clone()),
            explanation: (i == 0).then(|| advice.explanation.clone()),
            healed: i < 2,
            seconds: 4,
        });
    }
    let mut report_seen = health().await;
    for _ in 0..100 {
        if report_seen.incidents.len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        report_seen = health().await;
    }
    assert_eq!(report_seen.incidents.len(), 3);
    assert_eq!(
        (report_seen.healed, report_seen.by_rule, report_seen.by_peer),
        (2, 1, 1)
    );
    assert_eq!(report_seen.patterns.len(), 1);
    assert_eq!(report_seen.patterns[0].devices.len(), 3);
    assert_eq!(report_seen.patterns[0].healed, 2);

    // A model of the network sums up the day.
    let summary: HealthSummary = admin
        .post(
            &format!("/api/networks/{}/health/summary", network.id),
            json!({}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(summary.model, model);
    assert!(summary.text.starts_with("echo: "), "{}", summary.text);
    for r in running {
        r.abort();
    }
}

/// Spec 0043: the console says whether a job could run before it is started, and why one
/// waits.
#[sqlx::test]
async fn a_network_says_whether_a_job_can_run_and_how_long_parts_take(db: PgPool) {
    let addr = serve(
        db.clone(),
        Config {
            redundancy: 2,
            ..config()
        },
    )
    .await;
    let admin = Browser::admin(&addr).await;
    let net = admin.create_network("Кабинет 7").await;
    let base = format!("/api/networks/{}", net.id);
    let ready = async |query: &str| -> Ready {
        let res = admin.get(&format!("{base}/ready?{query}")).await;
        assert_eq!(res.status(), StatusCode::OK, "{query}");
        res.json().await.unwrap()
    };

    let none = ready("template=pi").await;
    assert_eq!(
        (
            none.connected,
            none.able,
            none.needed,
            none.part_ms,
            none.obstacle
        ),
        (0, 0, 2, None, Some(Obstacle::NoneConnected))
    );

    // Two tabs of one computer are one computer.
    let client = Uuid::now_v7();
    let (mut one, _) = device(&addr, Some(&net.join_code), client).await;
    let (_tab, _) = device(&addr, Some(&net.join_code), client).await;
    let r = ready("template=pi").await;
    assert_eq!(
        (r.connected, r.able, r.obstacle),
        (1, 1, Some(Obstacle::TooFew))
    );

    // A job that waits for the second one says the same, until it is there.
    let job = admin.pi_job(net.id, 1).await;
    let of_job = format!("job={}", job.id);
    assert_eq!(ready(&of_job).await.obstacle, Some(Obstacle::TooFew));
    let (_two, _) = device(&addr, Some(&net.join_code), Uuid::now_v7()).await;
    let r = ready(&of_job).await;
    assert_eq!((r.able, r.needed, r.obstacle), (2, 2, None));

    // Neither has a graphics card for a model, nor the program that writes code.
    for query in [
        "template=ai&model=HuggingFaceTB/SmolLM2-360M-Instruct",
        "template=img&model=test-sketch",
        "template=code&model=anything",
    ] {
        let r = ready(query).await;
        assert_eq!(
            (r.connected, r.able, r.obstacle),
            (2, 0, Some(Obstacle::NoneAble)),
            "{query}"
        );
    }

    // The time comes from parts computed here, never from a guess.
    assert_eq!(ready("template=pi").await.part_ms, None);
    let CoordinatorMessage::Assign {
        lease_id, params, ..
    } = request_work(&mut one).await
    else {
        panic!("no work");
    };
    let output = sim_worker::compute("pi", 1, &params).unwrap();
    one.send(Message::text(
        json!({"type":"result","lease_id":lease_id,"output":output,"elapsed_ms":1234}).to_string(),
    ))
    .await
    .unwrap();
    next(&mut one).await;
    assert_eq!(ready("template=pi").await.part_ms, Some(1234));
    assert_eq!(ready("template=pt").await.part_ms, None);

    // Paused devices do not count; a paused or closed network says so first.
    sqlx::query("UPDATE devices SET paused = true WHERE network_id = $1")
        .bind(net.id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        ready("template=pi").await.obstacle,
        Some(Obstacle::NoneConnected)
    );
    let closed = json!({"timezone": "UTC", "windows": []});
    sqlx::query("UPDATE networks SET hours = $2 WHERE id = $1")
        .bind(net.id)
        .bind(&closed)
        .execute(&db)
        .await
        .unwrap();
    let r = ready("template=pi").await;
    assert_eq!((r.obstacle, r.opens_at), (Some(Obstacle::Closed), None));
    admin.patch(&base, json!({ "paused": true })).await;
    assert_eq!(ready("template=pi").await.obstacle, Some(Obstacle::Paused));

    // Members only, and only about their own jobs.
    let other = admin.create_network("Друга").await;
    let stranger = admin
        .invite_member(other.id, "viewer", "viewer@swarm.test")
        .await;
    let res = stranger.get(&format!("{base}/ready?template=pi")).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = stranger
        .get(&format!("/api/networks/{}/ready?{of_job}", other.id))
        .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    for bad in ["", "template=none"] {
        let res = admin.get(&format!("{base}/ready?{bad}")).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

/// Only an owner decides that parts of old jobs are deleted (spec 0039); an admin may see
/// what the jobs take, and a new network keeps everything.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn only_an_owner_lets_the_parts_of_old_jobs_go(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Lab 40").await;
    assert_eq!(lab.keep_units_days, None);
    let admin = owner.invite_member(lab.id, "admin", "admin40@x.bg").await;
    let viewer = owner.invite_member(lab.id, "viewer", "viewer40@x.bg").await;
    owner.pi_job(lab.id, 3).await;
    let network = format!("/api/networks/{}", lab.id);
    let storage = format!("{network}/storage?days=30");
    assert_eq!(viewer.get(&storage).await.status(), StatusCode::FORBIDDEN);
    let took: Value = admin.get(&storage).await.json().await.unwrap();
    assert_eq!(
        (&took["jobs"], &took["units"], &took["free_units"]),
        (&json!(1), &json!(3), &json!(0))
    );
    let short = admin.get(&format!("{network}/storage?days=6")).await;
    assert_eq!(short.status(), StatusCode::BAD_REQUEST);

    let days = |d: Value| json!({ "keep_units_days": d });
    let refused = admin.patch(&network, days(json!(30))).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let short = owner.patch(&network, days(json!(6))).await;
    assert_eq!(short.status(), StatusCode::BAD_REQUEST);
    let set = owner.patch(&network, days(json!(30))).await;
    let set: NetworkView = set.json().await.unwrap();
    assert_eq!(set.keep_units_days, Some(30));
    // An admin's other changes leave it alone.
    let renamed = admin.patch(&network, json!({ "name": "Lab 41" })).await;
    let renamed: NetworkView = renamed.json().await.unwrap();
    assert_eq!(renamed.keep_units_days, Some(30));
    let cleared = owner.patch(&network, days(Value::Null)).await;
    let cleared: NetworkView = cleared.json().await.unwrap();
    assert_eq!(cleared.keep_units_days, None);
}

/// Old jobs (spec 0038): an admin puts finished ones away and takes them back, an owner
/// deletes them with what only they used, and nobody touches a running one.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn finished_jobs_are_put_away_or_deleted_by_who_may(db: PgPool) {
    use reqwest::Method;
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Lab 38").await;
    let other = owner.create_network("Other 38").await;
    let admin = owner.invite_member(lab.id, "admin", "admin38@x.bg").await;
    let viewer = owner.invite_member(lab.id, "viewer", "viewer38@x.bg").await;
    let key: CreatedApiKey = owner
        .post(
            &format!("/api/networks/{}/keys", lab.id),
            json!({ "label": "script" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let path = |job: Uuid| format!("/api/networks/{}/jobs/{job}", lab.id);
    let list = async |query: &str| -> Vec<Uuid> {
        let jobs: Vec<JobSummary> = viewer
            .get(&format!("/api/networks/{}/jobs{query}", lab.id))
            .await
            .json()
            .await
            .unwrap();
        jobs.iter().map(|j| j.id).collect()
    };

    let job = owner.pi_job(lab.id, 2).await;
    let hide = json!({ "hidden": true });
    // Running: stopped first.
    for (method, body) in [(Method::PATCH, hide.clone()), (Method::DELETE, json!({}))] {
        let res = owner.send(method, &path(job.id), body).await;
        assert_eq!(res.status(), StatusCode::CONFLICT);
    }
    sim_worker::run(sim(&addr, Some(&lab.join_code)))
        .await
        .unwrap();
    let newer = owner.pi_job(lab.id, 1).await;

    let mut live = live_view(&addr, lab.id).await;
    assert!(next_text(&mut live).await.contains("snapshot"));
    let status = |res: reqwest::Response| res.status();
    assert_eq!(
        status(viewer.patch(&path(job.id), hide.clone()).await),
        StatusCode::FORBIDDEN
    );
    let res = admin.patch(&path(job.id), hide.clone()).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.json::<JobSummary>().await.unwrap().hidden);
    let gone: DashboardEvent = serde_json::from_str(&next_text(&mut live).await).unwrap();
    assert_eq!(gone, DashboardEvent::JobRemoved { job_id: job.id });
    assert_eq!(list("").await, [newer.id]);
    assert_eq!(list("?hidden=true").await, [job.id]);
    // Its results are still there, and it comes back whole.
    assert!(owner.job(lab.id, job.id).await.result.is_some());
    let back = admin.patch(&path(job.id), json!({ "hidden": false })).await;
    assert_eq!(back.status(), StatusCode::OK);
    assert_eq!(list("").await, [newer.id, job.id]);
    let until = |j: &JobSummary| format!("?until={}", j.created_at);
    assert_eq!(list(&until(&newer)).await, [newer.id, job.id]);
    assert_eq!(list(&until(&job)).await, [job.id]);

    // Deleting is the owner's: no admin, no script, not through another network.
    assert_eq!(
        status(admin.send(Method::DELETE, &path(job.id), json!({})).await),
        StatusCode::FORBIDDEN
    );
    let script = Client::new()
        .delete(format!("http://{addr}{}", path(job.id)))
        .bearer_auth(&key.key)
        .send()
        .await
        .unwrap();
    assert_eq!(script.status(), StatusCode::FORBIDDEN);
    let elsewhere = format!("/api/networks/{}/jobs/{}", other.id, job.id);
    assert_eq!(
        status(owner.send(Method::DELETE, &elsewhere, json!({})).await),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(owner.send(Method::DELETE, &path(job.id), json!({})).await),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        status(owner.get(&path(job.id)).await),
        StatusCode::NOT_FOUND
    );
    let (units, leases): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM units WHERE job_id = $1), (SELECT count(*) FROM leases)",
    )
    .bind(job.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!((units, leases), (0, 0));
    assert_eq!(list("").await, [newer.id]);
}

/// A deleted job takes its stored inputs with it only when no other job uses them, and a
/// model's code takes the job that tested it (spec 0038).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_deleted_job_takes_only_what_nothing_else_uses(db: PgPool) {
    use reqwest::Method;
    let addr = serve(db.clone(), config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Lab 39").await;
    let jobs = format!("/api/networks/{}/jobs", lab.id);
    let school: Value = owner
        .get("/api/timetables/example?classes=4")
        .await
        .json()
        .await
        .unwrap();
    let mut made = Vec::new();
    for seed in [1, 2] {
        let res = owner
            .post(
                &jobs,
                json!({"template": "tt", "params": {
                    "school": school, "searches": 1, "iterations": 10_000, "seed": seed}}),
            )
            .await;
        assert_eq!(res.status(), StatusCode::CREATED, "{:?}", res.text().await);
        let job: JobSummary = res.json().await.unwrap();
        owner
            .post(&format!("{jobs}/{}/cancel", job.id), json!({}))
            .await;
        made.push(job.id);
    }
    let blobs = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM blobs")
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let delete = async |job: Uuid| {
        owner
            .send(Method::DELETE, &format!("{jobs}/{job}"), json!({}))
            .await
            .status()
    };
    assert_eq!(blobs().await, 1, "both searches share the school");
    assert_eq!(delete(made[0]).await, StatusCode::NO_CONTENT);
    assert_eq!(blobs().await, 1, "the other search still needs it");
    assert_eq!(delete(made[1]).await, StatusCode::NO_CONTENT);
    assert_eq!(blobs().await, 0);

    let (code, check) = (
        owner.pi_job(lab.id, 1).await.id,
        owner.pi_job(lab.id, 1).await.id,
    );
    sqlx::query("UPDATE jobs SET status = 'done', finished_at = now(), result = $2 WHERE id = $1")
        .bind(code)
        .bind(json!({ "check_job": check }))
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        delete(code).await,
        StatusCode::CONFLICT,
        "still being tested"
    );
    owner
        .post(&format!("{jobs}/{check}/cancel"), json!({}))
        .await;
    // Part of a team's work that goes on (spec 0035).
    let run = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO team_runs (id, network_id, model, goal, steps) VALUES ($1, $2, 'm', 'g', $3)",
    )
    .bind(run)
    .bind(lab.id)
    .bind(json!([{ "job_id": check }]))
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(delete(code).await, StatusCode::CONFLICT);
    sqlx::query("UPDATE team_runs SET status = 'done' WHERE id = $1")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(delete(code).await, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// Every route of a network, as the API description lists it, tried by someone of another
/// network and by a viewer: an outsider gets nothing and does not learn that the network
/// exists, and a viewer changes nothing.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_route_of_a_network_answers_an_outsider_or_lets_a_viewer_change_it(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let lab = owner.create_network("Кабинет 7").await;
    let job = owner.pi_job(lab.id, 2).await;
    // A team run (spec 0035), waiting for a device that holds the model.
    let run: Value = owner
        .post(
            &format!("/api/networks/{}/teams", lab.id),
            json!({"model": "qwen4-35b-a3b-ud-iq2_xxs", "goal": "a module"}),
        )
        .await
        .json()
        .await
        .unwrap();
    let run = run["id"].as_str().unwrap().to_owned();
    let viewer = owner
        .invite_member(lab.id, "viewer", "viewer7@school.bg")
        .await;
    let outsider = owner
        .invite_member(owner.create_network("Other 7").await.id, "owner", "o7@x.bg")
        .await;
    let spec: Value = owner.get("/api/openapi.json").await.json().await.unwrap();
    let paths = spec["paths"].as_object().unwrap();
    let mut tried = 0;
    for (template, item) in paths {
        if !template.starts_with("/api/networks/{id}") {
            continue;
        }
        let path = template
            .replace("{id}", &lab.id.to_string())
            .replace("{job}", &job.id.to_string())
            .replace("{device}", &Uuid::new_v4().to_string())
            .replace("{program}", &Uuid::new_v4().to_string())
            .replace("{school}", &Uuid::new_v4().to_string())
            .replace("{member}", &Uuid::new_v4().to_string())
            .replace("{account}", &Uuid::new_v4().to_string())
            .replace("{worker}", &Uuid::new_v4().to_string())
            .replace("{key}", &Uuid::new_v4().to_string())
            .replace("{edit}", &Uuid::new_v4().to_string())
            .replace("{run}", &run)
            .replace("{index}", "0");
        assert!(
            !path.contains('{'),
            "a parameter the test does not fill: {template}"
        );
        for method in item.as_object().unwrap().keys() {
            let m: reqwest::Method = method.to_uppercase().parse().unwrap();
            let body = json!({});
            tried += 1;
            let status = outsider.send(m.clone(), &path, body.clone()).await.status();
            // Nothing of it, nor that it exists: "forbidden" would say so. A body refused
            // before the check is refused alike for a network that does not exist.
            assert!(
                !status.is_success()
                    && status != StatusCode::FORBIDDEN
                    && !status.is_server_error(),
                "an outsider got {status} from {method} {template}"
            );
            if m != reqwest::Method::GET {
                let status = viewer.send(m.clone(), &path, body).await.status();
                assert!(
                    !status.is_success(),
                    "a viewer got {status} from {method} {template}"
                );
            }
        }
    }
    assert!(tried > 30, "only {tried} routes tried");
}

/// One MCP request (spec 0027, layer 2) with `key`, as a harness sends it.
async fn mcp(addr: &str, key: Option<&str>, body: Value) -> reqwest::Response {
    let mut req = Client::new()
        .post(format!("http://{addr}/v1/mcp"))
        .header("accept", "application/json, text/event-stream")
        .json(&body);
    if let Some(k) = key {
        req = req.bearer_auth(k);
    }
    req.send().await.unwrap()
}

async fn mcp_call(addr: &str, key: &str, method: &str, params: Value) -> Value {
    let res = mcp(
        addr,
        Some(key),
        json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let answer: Value = res.json().await.unwrap();
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["id"], 7);
    answer
}

/// A private network and an API key of it.
async fn network_with_key(addr: &str) -> (NetworkView, String) {
    let admin = Browser::admin(addr).await;
    let network = admin.create_network("Lab 4").await;
    let res = admin
        .post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "harness" }),
        )
        .await;
    let key: CreatedApiKey = res.json().await.unwrap();
    (network, key.key)
}

/// The MCP server speaks the protocol, refuses whom layer 1 refuses and other sites'
/// pages, and a call that no device can run ends soon and leaves no job behind.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn mcp_speaks_the_protocol_and_refuses_strangers(db: PgPool) {
    let addr = serve(
        db.clone(),
        Config {
            submit_token: Some("public-token".into()),
            ..config()
        },
    )
    .await;
    let (_, key) = network_with_key(&addr).await;

    let init = mcp_call(
        &addr,
        &key,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "test", "version": "1"}}),
    )
    .await;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert_eq!(init["result"]["serverInfo"]["name"], "swarm");
    let newest = mcp_call(
        &addr,
        &key,
        "initialize",
        json!({"protocolVersion": "1999-01-01"}),
    )
    .await;
    assert_eq!(newest["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        mcp_call(&addr, &key, "ping", json!({})).await["result"],
        json!({})
    );
    let tools = mcp_call(&addr, &key, "tools/list", json!({})).await;
    let tools = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], "run_tests");
    assert_eq!(tools[1]["name"], "build_module");
    assert_eq!(
        tools[0]["inputSchema"]["required"],
        json!(["solutions", "tests"])
    );
    let unknown = mcp_call(&addr, &key, "resources/list", json!({})).await;
    assert_eq!(unknown["error"]["code"], -32601);
    let no_tool = mcp_call(&addr, &key, "tools/call", json!({"name": "rm"})).await;
    assert_eq!(no_tool["error"]["code"], -32602);

    // Notifications are acknowledged without a body; a batch and garbage are errors.
    let note = mcp(
        &addr,
        Some(&key),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
    .await;
    assert_eq!(note.status(), StatusCode::ACCEPTED);
    assert!(note.text().await.unwrap().is_empty());
    let batch: Value = mcp(
        &addr,
        Some(&key),
        json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}]),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(batch["error"]["code"], -32600);
    let garbage: Value = Client::new()
        .post(format!("http://{addr}/v1/mcp"))
        .bearer_auth(&key)
        .body("{not json")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(garbage["error"]["code"], -32700);
    let get = Client::new()
        .get(format!("http://{addr}/v1/mcp"))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED);

    // Refused: no key, an unknown key, the public network, another site's page.
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    assert_eq!(
        mcp(&addr, None, ping.clone()).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        mcp(&addr, Some("swk_nonsense"), ping.clone())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        mcp(&addr, Some("public-token"), ping.clone())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let foreign = Client::new()
        .post(format!("http://{addr}/v1/mcp"))
        .bearer_auth(&key)
        .header("origin", "http://evil.example")
        .json(&ping)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let own = Client::new()
        .post(format!("http://{addr}/v1/mcp"))
        .bearer_auth(&key)
        .header("origin", format!("http://{addr}"))
        .json(&ping)
        .send()
        .await
        .unwrap();
    assert_eq!(own.status(), StatusCode::OK);

    // Wrong arguments are the tool's error, for the model to read.
    let bad = mcp_call(
        &addr,
        &key,
        "tools/call",
        json!({"name": "run_tests", "arguments": {"tests": "x"}}),
    )
    .await;
    assert_eq!(bad["result"]["isError"], true);

    // No device with the sandbox: a readable error within about ten seconds, and the
    // job it queued is cancelled.
    let started = std::time::Instant::now();
    let none = mcp_call(
        &addr,
        &key,
        "tools/call",
        json!({"name": "run_tests", "arguments": {
            "solutions": ["def f():\n    return 1\n"],
            "tests": "def test_f():\n    assert f() == 1\n"}}),
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(15));
    assert_eq!(none["result"]["isError"], true);
    let text = none["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Python sandbox"), "{text}");
    let mut cancelled = String::new();
    for _ in 0..50 {
        let (status, error): (String, Option<String>) =
            sqlx::query_as("SELECT status, error FROM jobs WHERE template = 'pytest'")
                .fetch_one(&db)
                .await
                .unwrap();
        if status == "failed" {
            cancelled = error.unwrap_or_default();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(cancelled, coordinator::db::CANCELLED);
}

/// `run_tests` through MCP: three versions, each decided by two sandboxes that agree;
/// the wrong ones come back with their failing test's message. Needs CPython for WASI
/// (`SWARM_PYTHON_WASI`), as the other sandbox tests.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn run_tests_through_mcp_on_two_sandboxes(db: PgPool) {
    let Some(dir) = std::env::var_os("SWARM_PYTHON_WASI") else {
        assert!(
            !std::env::var("SWARM_REQUIRE_SANDBOX").is_ok_and(|v| v == "1"),
            "SWARM_REQUIRE_SANDBOX=1 but SWARM_PYTHON_WASI is not set"
        );
        return;
    };
    let python = std::sync::Arc::new(
        sim_worker::load_python(std::path::Path::new(&dir)).expect("CPython for WASI"),
    );
    // This coordinator would let one result decide; the tool still asks for two.
    let addr = serve(db, config()).await;
    let (network, key) = network_with_key(&addr).await;
    let devices: Vec<_> = (0..2)
        .map(|_| {
            let mut d = sim(&addr, Some(&network.join_code));
            d.exit_when_idle = false;
            d.python = Some(python.clone());
            tokio::spawn(sim_worker::run(d))
        })
        .collect();

    let answer = mcp_call(
        &addr,
        &key,
        "tools/call",
        json!({"name": "run_tests", "arguments": {
            "solutions": [
                "def last(xs):\n    return xs[-1]\n",
                "def last(xs):\n    return xs[len(xs)]\n",
                "def last(xs):\n    return xs[0]\n",
            ],
            "tests": "def test_three():\n    assert last([1, 2, 3]) == 3\n\ndef test_one():\n    assert last([5]) == 5\n"}}),
    )
    .await;
    for d in devices {
        d.abort();
    }
    let result = &answer["result"];
    assert_eq!(result["isError"], false, "{answer}");
    let s = &result["structuredContent"];
    assert_eq!(s["solved"], 1, "{s}");
    assert_eq!(s["checked_by"], 2);
    let versions = s["versions"].as_array().unwrap();
    assert_eq!(versions[0]["solved"], true);
    assert_eq!(
        (
            versions[1]["passed"].as_u64(),
            versions[1]["total"].as_u64()
        ),
        (Some(0), Some(2))
    );
    assert_eq!(
        (
            versions[2]["passed"].as_u64(),
            versions[2]["solved"].as_bool()
        ),
        (Some(1), Some(false))
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("1 of 3 versions pass every test"),
        "{text}"
    );
    assert!(text.contains("IndexError"), "{text}");
    assert!(text.contains("Version 3: 1/2 tests passed"), "{text}");
}

/// One agent made of many computers (spec 0035), with simulated writers and a planner
/// that answer from a table, checked by real sandboxes. The planner's first answer is not
/// a plan; the two independent parts are written at once on two computers; the part that
/// uses them gets their code; a part that fails its checks is written again; the whole
/// fails the goal's tests and is repaired. Needs CPython for WASI (`SWARM_PYTHON_WASI`).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_team_plans_writes_in_waves_checks_merges_and_repairs(db: PgPool) {
    use protocol::api::{Effort, EffortOf, TeamRun, TeamStatus};
    use protocol::templates::code;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    let Some(dir) = std::env::var_os("SWARM_PYTHON_WASI") else {
        assert!(
            !std::env::var("SWARM_REQUIRE_SANDBOX").is_ok_and(|v| v == "1"),
            "SWARM_REQUIRE_SANDBOX=1 but SWARM_PYTHON_WASI is not set"
        );
        return;
    };
    let python = Arc::new(sim_worker::load_python(std::path::Path::new(&dir)).unwrap());
    let addr = serve(db.clone(), config()).await;
    let (network, key) = network_with_key(&addr).await;
    let model =
        serde_json::from_str::<code::Catalog>(include_str!("../../../templates/code/catalog.json"))
            .unwrap()
            .models[0]
            .id
            .clone();

    const DIGITS: &str = "def digits(s):\n    return [int(c) for c in s if c.isdigit()]\n";
    const TOTAL_WRONG: &str = "def total(xs):\n    return sum(xs) + 1\n";
    const TOTAL: &str = "def total(xs):\n    return sum(xs)\n";
    const SCORE: &str = "def score(s):\n    return total(digits(s))\n";
    let plan = json!({"parts": [
        {"name": "digits", "functions": ["digits"], "description": "digits(s): the digits in s as ints, in order",
         "uses": [], "tests": "def test_digits():\n    assert digits('a1b2') == [1, 2]\n",
         "checks": "def test_none():\n    assert digits('ab') == []\n"},
        {"name": "total", "functions": ["total"], "description": "total(xs): the sum of a list of ints",
         "uses": [], "tests": "def test_total():\n    assert total([1, 2]) == 3\n",
         "checks": "def test_empty():\n    assert total([]) == 0\n"},
        {"name": "score", "functions": ["score"], "description": "score(s): the sum of the digits in s",
         "uses": ["digits", "total"], "tests": "def test_score():\n    assert score('a1b2c3') == 6\n",
         "checks": "def test_plain():\n    assert score('x') == 0\n"},
    ]})
    .to_string();
    let plans = Arc::new(Mutex::new(0));
    let planner = {
        let plans = plans.clone();
        sim_worker::Chat(Arc::new(move |request: &Value| {
            let system = request["messages"][0]["content"].as_str().unwrap_or("");
            if !system.starts_with("You plan a Python module") {
                return None;
            }
            let mut n = plans.lock().unwrap();
            *n += 1;
            Some(if *n == 1 {
                "I think three parts.".into()
            } else {
                plan.clone()
            })
        }))
    };
    // What each writer was asked, and who wrote what; `total` is wrong the first time.
    let seen: Arc<Mutex<Vec<code::UnitParams>>> = Arc::default();
    let writer = {
        let seen = seen.clone();
        sim_worker::Writer(Arc::new(move |p: &code::UnitParams| {
            let earlier = seen.lock().unwrap().iter().filter(|q| q.id == p.id).count();
            seen.lock().unwrap().push(p.clone());
            // Slow enough that the first wave's two parts go to two devices.
            std::thread::sleep(Duration::from_millis(400));
            let solution = match p.id.as_str() {
                "digits" => DIGITS.to_owned(),
                "total" if earlier == 0 => TOTAL_WRONG.to_owned(),
                "total" => TOTAL.to_owned(),
                "score" => format!("{DIGITS}\n{TOTAL}\n{SCORE}"),
                // The repair: None counts as no digits.
                _ => format!(
                    "{DIGITS}\n{TOTAL}\ndef score(s):\n    return 0 if s is None else total(digits(s))\n"
                ),
            };
            code::UnitOutput {
                solution,
                rounds: 1,
                visible: vec![],
                tokens: 10,
            }
        }))
    };
    let mut devices = Vec::new();
    for i in 0..4 {
        let mut d = sim(&addr, Some(&network.join_code));
        d.exit_when_idle = false;
        if i < 2 {
            d.writer = Some((model.clone(), writer.clone()));
            d.chat = Some(planner.clone());
        } else {
            d.python = Some(python.clone());
        }
        devices.push(tokio::spawn(sim_worker::run(d)));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    let http = Client::new();
    let started: TeamRun = http
        .post(format!("http://{addr}/api/networks/{}/teams", network.id))
        .bearer_auth(&key)
        .json(&json!({"model": model, "goal": "score(s): the sum of the digits in a string",
                      "tests": "def test_goal():\n    assert score('a1b2c3') == 6\n\ndef test_none():\n    assert score(None) == 0\n"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(started.status, TeamStatus::Planning);
    let mut run = started.clone();
    for _ in 0..240 {
        run = http
            .get(format!(
                "http://{addr}/api/networks/{}/teams/{}",
                network.id, run.id
            ))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if matches!(run.status, TeamStatus::Done | TeamStatus::Failed) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    for d in devices {
        d.abort();
    }
    assert_eq!(run.status, TeamStatus::Done, "{:?}", run.error);
    let result = run.result.as_ref().unwrap();

    // Criterion 3: the plan was asked for twice.
    assert_eq!(*plans.lock().unwrap(), 2);
    let phases: Vec<(&str, Option<u32>)> = run
        .steps
        .iter()
        .map(|s| (s.phase.as_str(), s.wave))
        .collect();
    assert_eq!(
        phases,
        vec![
            ("plan", None),
            ("plan", None),
            ("write", Some(1)),
            ("check", Some(1)),
            ("write", Some(1)),
            ("check", Some(1)),
            ("write", Some(2)),
            ("check", Some(2)),
            ("test", None),
            ("repair", None),
            ("test", None),
        ]
    );
    // Criterion 1: the first wave's parts on two different computers at once.
    let first_write = run.steps[2].job_id;
    let writers: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT l.worker_id) FROM leases l JOIN units u ON u.id = l.unit_id
         WHERE u.job_id = $1 AND l.completed_at IS NOT NULL",
    )
    .bind(first_write)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(writers, 2);
    // Criterion 2: the part that uses others got their checked code, the right `total`.
    let asked = seen.lock().unwrap().clone();
    let score = asked.iter().find(|p| p.id == "score").unwrap();
    assert!(
        score.statement.contains("def digits(s):"),
        "{}",
        score.statement
    );
    assert!(
        score.statement.contains("return sum(xs)\n"),
        "{}",
        score.statement
    );
    assert!(!score.statement.contains("sum(xs) + 1"));
    // Criterion 4: `total` was written again with its failures.
    let totals: Vec<_> = asked.iter().filter(|p| p.id == "total").collect();
    assert_eq!(totals.len(), 2);
    assert!(totals[1].statement.contains("failed these checks"));
    // Criterion 5: the whole failed `test_none`, the repair passes everything.
    assert!(result.solved && result.repaired, "{result:?}");
    assert_eq!((result.passed, result.total), (2, 2));
    assert!(result.module.contains("s is None"));
    // Criterion 6: who wrote and checked each part.
    let by: HashMap<_, _> = result.parts.iter().map(|p| (p.name.as_str(), p)).collect();
    assert_eq!(by["digits"].wave, 1);
    assert_eq!(by["score"].wave, 2);
    assert!(by["total"].rewritten && !by["digits"].rewritten);
    for p in &result.parts {
        assert!(!p.written_by.is_empty(), "{p:?}");
        assert_eq!(p.checked_by.len(), 2, "{p:?}");
        assert_eq!(p.passed, p.total, "{p:?}");
    }
    assert_eq!(result.computers, 4);

    // Spec 0066: what it took is what the answers say, honeypots aside.
    let effort: Effort = http
        .get(format!(
            "http://{addr}/api/networks/{}/teams/{}/effort",
            network.id, run.id
        ))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let jobs: Vec<Uuid> = run.steps.iter().map(|s| s.job_id).collect();
    let (answers, work): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(l.elapsed_ms), 0)::bigint
         FROM leases l JOIN units u ON u.id = l.unit_id
         WHERE u.job_id = ANY($1) AND l.completed_at IS NOT NULL AND NOT l.honeypot",
    )
    .bind(&jobs)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(effort.complete && answers > 0, "{effort:?}");
    assert_eq!((i64::from(effort.answers), effort.work_ms), (answers, work));
    assert_eq!((effort.computers, effort.by_computer.len()), (4, 4));
    let shares = |of: fn(&EffortOf) -> i64| effort.by_computer.iter().map(of).sum::<i64>();
    assert_eq!(shares(|c| i64::from(c.answers)), answers);
    assert_eq!(shares(|c| c.work_ms), work);
    assert!(effort.started_at.unwrap() <= effort.last_at.unwrap());
    assert_eq!(effort.finished_at, run.finished_at);
}

/// Team runs (spec 0035): who may start them, what is refused, cancelling one stops its
/// phase's job, and runs a restart interrupted are failed.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn team_runs_are_refused_cancelled_and_failed_after_a_restart(db: PgPool) {
    use protocol::api::{TeamRun, TeamStatus};
    let addr = serve(db.clone(), config()).await;
    let (network, key) = network_with_key(&addr).await;
    let admin = Browser::admin(&addr).await;
    let http = Client::new();
    let url = |n: Uuid| format!("http://{addr}/api/networks/{n}/teams");
    let model = "qwen4-35b-a3b-ud-iq2_xxs";
    let body = json!({"model": model, "goal": "a module"});

    // The public network, an unknown model, an empty goal, tests without test_ functions.
    let public = admin
        .post(
            &format!("/api/networks/{PUBLIC_NETWORK}/teams"),
            body.clone(),
        )
        .await;
    assert_eq!(public.status(), StatusCode::FORBIDDEN);
    for bad in [
        json!({"model": "nope", "goal": "x"}),
        json!({"model": model, "goal": "  "}),
        json!({"model": model, "goal": "x", "tests": "assert 1"}),
    ] {
        let res = http
            .post(url(network.id))
            .bearer_auth(&key)
            .json(&bad)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(
        http.post(url(network.id))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // No device holds the model: the run waits for its plan until it is cancelled.
    let run: TeamRun = http
        .post(url(network.id))
        .bearer_auth(&key)
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut planned = None;
    for _ in 0..50 {
        let now: TeamRun = http
            .get(format!("{}/{}", url(network.id), run.id))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(step) = now.steps.first() {
            planned = Some(step.job_id);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let plan_job = planned.expect("the plan's job");
    let cancelled: TeamRun = http
        .post(format!("{}/{}/cancel", url(network.id), run.id))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cancelled.status, TeamStatus::Failed);
    assert_eq!(
        cancelled.error.as_deref(),
        Some(coordinator::team::CANCELLED)
    );
    let job: JobSummary = http
        .get(format!(
            "http://{addr}/api/networks/{}/jobs/{plan_job}",
            network.id
        ))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(job.error.as_deref(), Some(coordinator::db::CANCELLED));
    // Another network's run is not found.
    let other = admin.create_network("Lab 5").await;
    let res = admin
        .get(&format!("/api/networks/{}/teams/{}", other.id, run.id))
        .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let listed: Vec<TeamRun> = http
        .get(url(network.id))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);

    // A run in progress when the coordinator stops is failed when it starts again.
    let running: TeamRun = http
        .post(url(network.id))
        .bearer_auth(&key)
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(coordinator::team::fail_interrupted(&db).await.unwrap(), 1);
    let after = coordinator::team::get(&db, running.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.status, TeamStatus::Failed);
    assert_eq!(after.error.as_deref(), Some(coordinator::team::INTERRUPTED));
}

/// Images made by the swarm (spec 0028): every prompt's picture drawn by two devices whose
/// pictures differ in their last bits and still agree; a device that sends another seed's
/// picture is outvoted; a device without the model gets nothing; each accepted picture is
/// served, close to the prompt's own.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn pictures_are_drawn_compared_closely_and_served(db: PgPool) {
    use coordinator::templates::img::{difference, grey};
    use protocol::templates::img;
    let addr = serve(
        db.clone(),
        Config {
            test_models: true,
            ..config()
        },
    )
    .await;
    let (network, key) = network_with_key(&addr).await;
    let http = Client::new();
    let url = |p: &str| format!("http://{addr}{p}");
    let prompts: Vec<String> = (0..6)
        .map(|i| format!("a lighthouse, picture {i}"))
        .collect();
    let res = http
        .post(url(&format!("/api/networks/{}/jobs", network.id)))
        .bearer_auth(&key)
        .json(&json!({"template": "img", "quorum": 2,
                      "params": {"model": "test-sketch", "prompts": prompts, "seed": 5}}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED, "{:?}", res.text().await);
    let job: JobSummary = res.json().await.unwrap();

    // Without the model: nothing for it.
    let stats = sim_worker::run(sim(&addr, Some(&network.join_code)))
        .await
        .unwrap();
    assert_eq!(stats.completed, 0);

    let device = |cheat| {
        let mut d = sim(&addr, Some(&network.join_code));
        d.image_model = Some("test-sketch".into());
        d.cheat = cheat;
        d
    };
    let mut finished = None;
    for _ in 0..5 {
        let runs = [
            sim_worker::Cheat::Honest,
            sim_worker::Cheat::Random { rate: 1.0 },
            sim_worker::Cheat::Honest,
        ]
        .map(|c| tokio::spawn(sim_worker::run(device(c))));
        for r in runs {
            let _ = r.await.unwrap();
        }
        let now: JobSummary = http
            .get(url(&format!(
                "/api/networks/{}/jobs/{}",
                network.id, job.id
            )))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if now.status != protocol::JobStatus::Running && now.status != protocol::JobStatus::Queued {
            finished = Some(now);
            break;
        }
    }
    let done = finished.expect("the job finished");
    assert_eq!(done.status, protocol::JobStatus::Done, "{:?}", done.error);
    let result: img::JobResult = serde_json::from_value(done.result.unwrap()).unwrap();
    assert_eq!(result.images.len(), 6);
    assert_eq!(result.images[3].prompt, "a lighthouse, picture 3");

    for i in 0..6u32 {
        let res = http
            .get(url(&format!(
                "/api/networks/{}/jobs/{}/pictures/{i}",
                network.id, job.id
            )))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "image/png");
        let png = res.bytes().await.unwrap();
        // The prompt's own picture, not another seed's.
        let own = img::UnitParams {
            model: "test-sketch".into(),
            index: i,
            prompt: format!("a lighthouse, picture {i}"),
            negative: None,
            width: 256,
            height: 256,
            steps: 4,
            cfg_scale: 1.0,
            sampler: "euler".into(),
            seed: 5 + u64::from(i),
        };
        let (_, _, served) = grey(&png).unwrap();
        let (_, _, reference) = grey(&sim_worker::sketch(&own, 0)).unwrap();
        assert!(difference(&served, &reference) <= 0.03, "picture {i}");
    }
    // Two honest pictures of a unit were not the same bytes, and agreed.
    let agreed: Vec<(Uuid, Kept)> = sqlx::query_as(
        "SELECT u.id, l.output FROM units u JOIN leases l ON l.unit_id = u.id
         WHERE u.job_id = $1 AND l.verdict = 'agreed'",
    )
    .bind(job.id)
    .fetch_all(&db)
    .await
    .unwrap();
    let differing: std::collections::HashSet<Uuid> = agreed
        .iter()
        .filter(|(unit, output)| agreed.iter().any(|(u, o)| u == unit && o.0 != output.0))
        .map(|(unit, _)| *unit)
        .collect();
    assert_eq!(differing.len(), 6, "agreement was not by closeness");
    // Stored sealed (spec 0054): no picture can be opened from the database's files.
    let open: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM leases WHERE output::text LIKE '%iVBOR%')
              + (SELECT count(*) FROM units WHERE output::text LIKE '%iVBOR%')
              + (SELECT count(*) FROM blobs WHERE position('\\x89504e47'::bytea IN bytes) > 0)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(open, 0);
    // Which pictures are decided: all six.
    let ready: Value = http
        .get(url(&format!(
            "/api/networks/{}/jobs/{}/pictures",
            network.id, job.id
        )))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ready, json!({"ready": [0, 1, 2, 3, 4, 5]}));
    // Nothing for a prompt that does not exist.
    let res = http
        .get(url(&format!(
            "/api/networks/{}/jobs/{}/pictures/6",
            network.id, job.id
        )))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    // The device that drew other seeds was caught.
    let banned: i64 = sqlx::query_scalar("SELECT count(*) FROM leases WHERE verdict = 'disagreed'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(
        banned > 0,
        "the other seed's pictures were never disagreed with"
    );
}

/// Speech to text (spec 0036): pieces are uploaded to a private network and transcribed
/// by devices whose GPU holds the model; a liar is outvoted; once the job ends its sound
/// is deleted, while a piece another job needs, or a fresh upload, stays.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_recording_is_transcribed_and_its_sound_deleted(db: PgPool) {
    use protocol::{JobStatus, templates::asr};
    let addr = serve(db.clone(), config()).await;
    let (network, key) = network_with_key(&addr).await;
    let http = Client::new();
    let url = |p: &str| format!("http://{addr}{p}");
    let upload = async |net: Uuid, bytes: Vec<u8>| {
        http.post(url(&format!("/api/networks/{net}/recordings")))
            .bearer_auth(&key)
            .body(bytes)
            .send()
            .await
            .unwrap()
    };
    let start = async |chunks: &Value| {
        http.post(url(&format!("/api/networks/{}/jobs", network.id)))
            .bearer_auth(&key)
            .json(&json!({"template": "asr", "quorum": 2, "params": {
                "model": asr::catalog().models[0].id, "language": "bg", "chunks": chunks}}))
            .send()
            .await
            .unwrap()
    };

    // Refused: nothing, more than 30 s, the public network's devices, no key.
    assert_eq!(
        upload(network.id, vec![]).await.status(),
        StatusCode::BAD_REQUEST
    );
    let long = vec![0u8; asr::MAX_CHUNK_BYTES + 1];
    assert_eq!(
        upload(network.id, long).await.status(),
        StatusCode::BAD_REQUEST
    );
    let admin = Browser::admin(&addr).await;
    let public = admin
        .http
        .post(url(&format!("/api/networks/{PUBLIC_NETWORK}/recordings")))
        .header("origin", admin.origin())
        .body(vec![1u8; 1600])
        .send()
        .await
        .unwrap();
    assert_eq!(public.status(), StatusCode::FORBIDDEN);

    // Bytes some job keeps for good are not taken for sound, or they would be deleted as
    // sound; and sound a job then keeps for good is no longer deleted.
    let kept = b"{\"a\": \"school\"}".to_vec();
    coordinator::db::put_blob(&db, &kept).await.unwrap();
    assert_eq!(
        upload(network.id, kept).await.status(),
        StatusCode::BAD_REQUEST
    );
    let both = b"[\"another school\"]".to_vec();
    assert_eq!(
        upload(network.id, both.clone()).await.status(),
        StatusCode::CREATED
    );
    coordinator::db::put_blob(&db, &both).await.unwrap();
    let now = Duration::ZERO;
    assert_eq!(
        coordinator::speech::delete_unneeded(&db, now)
            .await
            .unwrap(),
        0
    );
    sqlx::query("DELETE FROM blobs").execute(&db).await.unwrap();

    let mut chunks = Vec::new();
    for i in 0..4u32 {
        let res = upload(network.id, vec![i as u8 + 1; 16_000]).await;
        assert_eq!(res.status(), StatusCode::CREATED);
        let up: Value = res.json().await.unwrap();
        assert_eq!(up["ms"], 1000);
        chunks.push(json!({"sha256": up["sha256"], "start_ms": i * 1000, "ms": 1000}));
    }
    // A piece nobody uploaded.
    let unknown = json!([{"sha256": "0".repeat(64), "start_ms": 0, "ms": 1000}]);
    assert_eq!(start(&unknown).await.status(), StatusCode::BAD_REQUEST);

    let res = start(&json!(chunks[..3])).await;
    assert_eq!(res.status(), StatusCode::CREATED, "{:?}", res.text().await);
    let job: JobSummary = res.json().await.unwrap();
    let blobs = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM blobs")
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let sound_url = url(&format!(
        "/api/blobs/{}.json",
        chunks[0]["sha256"].as_str().unwrap()
    ));
    let sound = http.get(&sound_url).send().await.unwrap();
    assert_eq!(sound.headers()["cache-control"], "no-store");
    // Needed by a running job, or fresh: nothing is deleted yet.
    let hour = coordinator::speech::UNUSED_FOR;
    assert_eq!(
        coordinator::speech::delete_unneeded(&db, hour)
            .await
            .unwrap(),
        0
    );

    // A device whose GPU cannot hold the model gets nothing.
    let stats = sim_worker::run(sim(&addr, Some(&network.join_code)))
        .await
        .unwrap();
    assert_eq!(stats.completed, 0);
    let device = |cheat| {
        let mut d = sim(&addr, Some(&network.join_code));
        d.gpu_buffer = Some(4 << 30);
        d.cheat = cheat;
        d
    };
    let mut done = job.clone();
    for _ in 0..6 {
        let runs = [
            sim_worker::Cheat::Honest,
            sim_worker::Cheat::Random { rate: 1.0 },
            sim_worker::Cheat::Honest,
        ]
        .map(|c| tokio::spawn(sim_worker::run(device(c))));
        for r in runs {
            let _ = r.await.unwrap();
        }
        done = admin.job(network.id, job.id).await;
        if done.status == JobStatus::Done {
            break;
        }
    }
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    let result: asr::JobResult = serde_json::from_value(done.result.unwrap()).unwrap();
    assert_eq!(result.segments.len(), 3);
    assert_eq!(result.segments[2].start_ms, 2000);
    assert!(
        result
            .segments
            .iter()
            .all(|s| s.text.starts_with("stand-in answer"))
    );
    let wrong: i64 = sqlx::query_scalar("SELECT count(*) FROM leases WHERE verdict = 'disagreed'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(wrong > 0, "the liar was never disagreed with");

    // A person corrects it (spec 0060): all of a save or nothing, never over a colleague's,
    // sealed in the database, and what was heard stays.
    let edits = format!("/api/networks/{}/jobs/{}/transcript", network.id, job.id);
    let correct = async |pieces: Value| {
        let res = admin.put(&edits, json!({ "pieces": pieces })).await;
        (res.status(), res.json::<Value>().await.unwrap())
    };
    let (status, now_is) =
        correct(json!([{"piece": 2, "text": "Хаити"}, {"piece": 0, "text": "Начало"}])).await;
    assert_eq!(status, StatusCode::OK, "{now_is}");
    assert_eq!(
        (&now_is[0]["piece"], &now_is[0]["text"]),
        (&json!(0), &json!("Начало"))
    );
    assert_eq!(
        (&now_is[1]["piece"], &now_is[1]["version"]),
        (&json!(2), &json!(1))
    );
    let (status, _) = correct(json!([{"piece": 1, "text": "x"}, {"piece": 2, "text": "y"}])).await;
    assert_eq!(status, StatusCode::CONFLICT);
    for bad in [
        json!([{"piece": 3, "text": "x"}]),
        json!([{"piece": 1, "text": "x"}, {"piece": 1, "text": "y"}]),
        json!([{"piece": 1, "text": "я".repeat(5001)}]),
    ] {
        assert_eq!(correct(bad).await.0, StatusCode::BAD_REQUEST);
    }
    let (_, now_is) = correct(json!([{"piece": 2, "text": "Хаити!", "version": 1}, {"piece": 0, "text": null, "version": 1}])).await;
    assert_eq!(now_is.as_array().unwrap().len(), 1, "{now_is}");
    assert_eq!(
        (&now_is[0]["text"], &now_is[0]["version"]),
        (&json!("Хаити!"), &json!(2))
    );
    let read: Value = admin.get(&edits).await.json().await.unwrap();
    assert_eq!(read, now_is);
    let stored: String = sqlx::query_scalar("SELECT text FROM transcript_edits")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!stored.contains("Хаити"), "{stored}");
    let heard = admin.job(network.id, job.id).await.result.unwrap();
    assert!(
        heard["segments"][2]["text"]
            .as_str()
            .unwrap()
            .starts_with("stand-in")
    );

    // The transcript is there; its sound goes, but for the piece no job used yet.
    assert_eq!(blobs().await, 4);
    assert_eq!(
        coordinator::speech::delete_unneeded(&db, hour)
            .await
            .unwrap(),
        3
    );
    assert_eq!(blobs().await, 1);
    let sound = http.get(&sound_url).send().await.unwrap();
    assert_eq!(sound.status(), StatusCode::NOT_FOUND);
    // Deleted sound cannot start another job; the unused piece goes in its time.
    assert_eq!(
        start(&json!(chunks[..3])).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        coordinator::speech::delete_unneeded(&db, now)
            .await
            .unwrap(),
        1
    );
    assert_eq!(blobs().await, 0);

    // A deleted network leaves no sound behind, however fresh.
    let res = upload(network.id, vec![9; 16_000]).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    sqlx::query("DELETE FROM networks WHERE id = $1")
        .bind(network.id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(blobs().await, 1);
    let deleted = coordinator::speech::delete_unneeded(&db, hour).await;
    assert_eq!(deleted.unwrap(), 1);
    assert_eq!(blobs().await, 0);
}

async fn requests(admin: &Browser) -> Vec<AccessRequestView> {
    let res = admin.get("/api/admin/access-requests").await;
    assert_eq!(res.status(), StatusCode::OK);
    res.json().await.unwrap()
}

/// Spec 0044: someone asks for an account or a new password, and the platform admin
/// answers with a one-time link.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn asking_for_access_or_a_new_password_is_answered_with_a_link(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let teacher = Browser::new(&addr);
    let ask = |kind: &str, email: &str| {
        let body = json!({ "kind": kind, "email": email, "name": "Мария", "note": "СУ „Ботев“" });
        teacher.post("/api/access-requests", body)
    };

    // Asked twice, it is one request; only the admin sees it.
    for _ in 0..2 {
        let res = ask("access", " Maria@School.bg ").await;
        assert_eq!(res.status(), StatusCode::ACCEPTED);
    }
    assert_eq!(
        teacher.get("/api/admin/access-requests").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let open = requests(&admin).await;
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].email.as_str(), open[0].has_account),
        ("maria@school.bg", false)
    );

    // The answer is an invitation, which creates the account and signs in.
    let answer = format!("/api/admin/access-requests/{}/link", open[0].id);
    assert_eq!(
        teacher.post(&answer, json!({})).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let link: OneTimeLink = admin.post(&answer, json!({})).await.json().await.unwrap();
    assert_eq!(link.kind, AccessKind::Access);
    assert!(requests(&admin).await[0].answered_at.is_some());
    let account =
        json!({ "email": "maria@school.bg", "name": "Мария", "password": "first password" });
    let res = teacher
        .post(&format!("/api/invites/{}", link.token), account)
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(teacher.get("/api/me").await.status(), StatusCode::OK);
    assert!(requests(&admin).await.is_empty());

    // The page answers alike for an email with an account and one without.
    let known = ask("password", "maria@school.bg").await;
    let unknown = ask("password", "nobody@school.bg").await;
    assert_eq!(known.status(), unknown.status());
    assert_eq!(known.text().await.unwrap(), unknown.text().await.unwrap());

    // Now there is an account: the same button makes a link for a new password.
    let request = requests(&admin)
        .await
        .into_iter()
        .find(|r| r.email == "maria@school.bg")
        .unwrap();
    assert!(request.has_account && request.answered_at.is_none());
    let answer = format!("/api/admin/access-requests/{}/link", request.id);
    let old: OneTimeLink = admin.post(&answer, json!({})).await.json().await.unwrap();
    let link: OneTimeLink = admin.post(&answer, json!({})).await.json().await.unwrap();
    assert_eq!(link.kind, AccessKind::Password);
    let path = |l: &OneTimeLink| format!("/api/password-links/{}", l.token);
    let phone = Browser::new(&addr);
    assert_eq!(
        phone.get(&path(&old)).await.status(),
        StatusCode::NOT_FOUND,
        "a newer link replaces the older one"
    );
    let whose: PasswordLinkInfo = phone.get(&path(&link)).await.json().await.unwrap();
    assert_eq!(whose.email, "maria@school.bg");
    // A password that is too short does not use the link up.
    let set = async |password: &str| {
        let body = json!({ "password": password });
        phone.post(&path(&link), body).await
    };
    assert_eq!(set("short").await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(set("second password").await.status(), StatusCode::OK);
    assert_eq!(phone.get("/api/me").await.status(), StatusCode::OK);
    assert_eq!(set("third password").await.status(), StatusCode::NOT_FOUND);

    // The old password and the old session are of no use, and the request is gone.
    assert_eq!(
        teacher.get("/api/me").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let old = teacher.login("maria@school.bg", "first password").await;
    assert_eq!(old.status(), StatusCode::BAD_REQUEST);
    let new = teacher.login("maria@school.bg", "second password").await;
    assert_eq!(new.status(), StatusCode::OK);
    let left = requests(&admin).await;
    assert_eq!(left.len(), 1, "only the one for the unknown email");
    let dismiss = format!("/api/admin/access-requests/{}", left[0].id);
    let res = admin
        .send(reqwest::Method::DELETE, &dismiss, json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // The admin can make a link without a request; it ends after 48 hours.
    let me: Me = teacher.get("/api/me").await.json().await.unwrap();
    let make = format!("/api/admin/accounts/{}/password-link", me.id);
    assert_eq!(
        teacher.post(&make, json!({})).await.status(),
        StatusCode::FORBIDDEN
    );
    let link: OneTimeLink = admin.post(&make, json!({})).await.json().await.unwrap();
    assert_eq!(phone.get(&path(&link)).await.status(), StatusCode::OK);
    sqlx::query("UPDATE password_links SET expires_at = expires_at - interval '48 hours'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        phone.get(&path(&link)).await.status(),
        StatusCode::NOT_FOUND
    );
    let late = json!({ "password": "a late password" });
    assert_eq!(
        phone.post(&path(&link), late).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn requests_for_access_are_bounded_and_can_be_switched_off(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let visitor = Browser::new(&addr);
    let ask = |email: &str| {
        let body = json!({ "kind": "access", "email": email, "name": "А" });
        visitor.post("/api/access-requests", body)
    };
    sqlx::query(
        "INSERT INTO access_requests (id, email, name, note, kind)
         SELECT gen_random_uuid(), 'a' || i || '@flood.bg', 'x', '', 'access'
         FROM generate_series(1, 200) i",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        ask("one@more.bg").await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    // One that is there already can still be asked again.
    assert_eq!(ask("a7@flood.bg").await.status(), StatusCode::ACCEPTED);
    // After 30 days they are deleted, which makes room.
    sqlx::query("UPDATE access_requests SET created_at = now() - interval '31 days'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(ask("one@more.bg").await.status(), StatusCode::ACCEPTED);
    assert_eq!(requests(&admin).await.len(), 1);

    // Invalid ones, and ones from another site.
    assert_eq!(ask("not an email").await.status(), StatusCode::BAD_REQUEST);
    let foreign = visitor
        .http
        .post(visitor.url("/api/access-requests"))
        .header("origin", "https://elsewhere.example")
        .json(&json!({ "kind": "access", "email": "x@y.bg", "name": "x" }))
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);

    let off = admin
        .patch(
            "/api/admin/flags/access_requests",
            json!({ "enabled": false }),
        )
        .await;
    assert_eq!(off.status(), StatusCode::OK);
    assert_eq!(ask("two@more.bg").await.status(), StatusCode::CONFLICT);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn people_change_and_delete_their_own_account(db: PgPool) {
    let addr = serve(db.clone(), config()).await;
    let admin = Browser::admin(&addr).await;
    let shared = admin.create_network("Училище").await;
    let ana = admin
        .invite_member(shared.id, "admin", "ana@school.bg")
        .await;
    let password = "member password";

    let res = ana.patch("/api/me", json!({ "name": " Ана " })).await;
    let me: Me = res.json().await.unwrap();
    assert_eq!(me.name, "Ана");
    let res = ana.patch("/api/me", json!({ "name": "  " })).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // A new password needs the current one, and ends the other sessions only.
    let laptop = Browser::new(&addr);
    assert_eq!(
        laptop.login("ana@school.bg", password).await.status(),
        StatusCode::OK
    );
    let change = |current: &str, new: &str| {
        ana.post(
            "/api/me/password",
            json!({ "current": current, "password": new }),
        )
    };
    let wrong = change("not the password", "a better password").await;
    assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
    assert_eq!(laptop.get("/api/me").await.status(), StatusCode::OK);
    let changed = change(password, "a better password").await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
    assert_eq!(ana.get("/api/me").await.status(), StatusCode::OK);
    assert_eq!(
        laptop.get("/api/me").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let password = "a better password";
    assert_eq!(
        laptop.login("ana@school.bg", password).await.status(),
        StatusCode::OK
    );
    let res = ana.post("/api/me/sign-out-others", json!({})).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(ana.get("/api/me").await.status(), StatusCode::OK);
    assert_eq!(
        laptop.get("/api/me").await.status(),
        StatusCode::UNAUTHORIZED
    );

    // The only owner of a network cannot leave it behind.
    let own = ana.create_network("Кабинет 5").await;
    let delete = |password: &str| ana.post("/api/me/delete", json!({ "password": password }));
    let res = delete(password).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert!(res.text().await.unwrap().contains("Кабинет 5"));
    let member = ana.invite_member(own.id, "owner", "petar@school.bg").await;
    assert_eq!(
        delete("not the password").await.status(),
        StatusCode::BAD_REQUEST
    );
    let job = ana.pi_job(own.id, 1).await;
    assert_eq!(delete(password).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(ana.get("/api/me").await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        ana.login("ana@school.bg", password).await.status(),
        StatusCode::BAD_REQUEST
    );
    // The network and its jobs stay, for the other owner.
    assert_eq!(member.job(own.id, job.id).await.id, job.id);
    let traces: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM accounts WHERE email = 'ana@school.bg')
              + (SELECT count(*) FROM memberships WHERE account_id = $1)
              + (SELECT count(*) FROM sessions WHERE account_id = $1)",
    )
    .bind(me.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(traces, 0);

    // The only platform admin stays.
    let res = admin
        .post("/api/me/delete", json!({ "password": ADMIN.1 }))
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // Guessing the password from a computer left signed in runs into the sign-in limit.
    let guess = || member.post("/api/me/delete", json!({ "password": "guess guess" }));
    for _ in 0..8 {
        assert_eq!(guess().await.status(), StatusCode::BAD_REQUEST);
    }
    assert_eq!(guess().await.status(), StatusCode::TOO_MANY_REQUESTS);
}

/// Two owners who remove each other's role at the same moment: one of them stays.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_network_keeps_an_owner_whatever_happens_at_once(db: PgPool) {
    let addr = serve(db.clone(), Config::default()).await;
    let admin = Browser::admin(&addr).await;
    for round in 0..5 {
        let network = admin.create_network("Кабинет").await.id;
        let other = admin
            .invite_member(network, "owner", &format!("o{round}@school.bg"))
            .await;
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT account_id FROM memberships WHERE network_id = $1 ORDER BY created_at",
        )
        .bind(network)
        .fetch_all(&db)
        .await
        .unwrap();
        let path = |of: Uuid| format!("/api/networks/{network}/members/{of}");
        let (theirs, mine) = (path(ids[1]), path(ids[0]));
        let _ = tokio::join!(
            admin.patch(&theirs, json!({ "role": "viewer" })),
            other.send(reqwest::Method::DELETE, &theirs, Value::Null),
            other.patch(&mine, json!({ "role": "viewer" })),
        );
        let owners: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM memberships WHERE network_id = $1 AND role = 'owner'",
        )
        .bind(network)
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(owners >= 1, "round {round}");
    }
}

/// Many texts for the larger model (spec 0067): each answered on its own, in order; only in
/// a private network, and only where AI jobs are on.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn many_texts_go_to_the_larger_model_one_by_one(db: PgPool) {
    use protocol::JobStatus;
    use std::sync::Arc;

    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let network = owner.create_network("Texts").await;
    let model = coordinator::templates::chat::models().next().unwrap();
    let jobs = format!("/api/networks/{}/jobs", network.id);
    let texts = |prompts: Value| json!({"template": "chat", "params": {"model": model, "prompts": prompts, "system": "Say it back.", "max_new_tokens": 100}});

    let job: JobSummary = owner
        .post(&jobs, texts(json!(["one", "two", "three"])))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!((job.units_total, job.quorum), (3, 1));
    let mut device = sim(&addr, Some(&network.join_code));
    device.chat = Some(sim_worker::Chat(Arc::new(|request: &Value| {
        assert_eq!(request["messages"][0]["content"], "Say it back.");
        let text = request["messages"][1]["content"].as_str().unwrap();
        Some(format!("{text}!"))
    })));
    device.writer = Some((
        model.to_owned(),
        sim_worker::Writer(Arc::new(|_| unreachable!("no code is asked for"))),
    ));
    sim_worker::run(device).await.unwrap();
    let done = owner.job(network.id, job.id).await;
    assert_eq!(done.status, JobStatus::Done);
    assert_eq!(done.result.unwrap(), json!({"answers": 3, "refused": 0}));
    let outputs: Value = owner
        .get(&format!("{jobs}/{}/outputs", job.id))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(outputs["outputs"], json!(["one!", "two!", "three!"]));

    let public = format!("/api/networks/{PUBLIC_NETWORK}/jobs");
    let mut lent = texts(json!(["x"]));
    lent["public"] = json!(true);
    for (path, body) in [
        (&jobs, texts(json!([]))),
        (&public, texts(json!(["x"]))),
        (&jobs, lent),
    ] {
        assert_eq!(
            owner.post(path, body).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
}

/// A link somebody made is only as good as their right to make it: else an admin keeps
/// one for themselves and comes back with it after being removed.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_invitation_ends_with_its_makers_right_to_give_it(db: PgPool) {
    let addr = serve(db, config()).await;
    let owner = Browser::admin(&addr).await;
    let network = owner.create_network("Кабинет 12").await.id;
    let path = format!("/api/networks/{network}");
    let second = owner.invite_member(network, "owner", "o2@school.bg").await;
    let admin = owner.invite_member(network, "admin", "a@school.bg").await;
    let other = owner.invite_member(network, "admin", "b@school.bg").await;

    async fn link(by: &Browser, path: &str, role: &str) -> String {
        let res = by
            .post(&format!("{path}/invites"), json!({ "role": role }))
            .await;
        assert_eq!(res.status(), StatusCode::CREATED);
        let invite: CreatedInvite = res.json().await.unwrap();
        format!("/api/invites/{}", invite.token)
    }
    async fn id(of: &Browser) -> Uuid {
        of.get("/api/me").await.json::<Me>().await.unwrap().id
    }
    let as_owner = link(&second, &path, "owner").await;
    let as_admin = link(&second, &path, "admin").await;
    let by_admin = link(&admin, &path, "viewer").await;
    let by_other = link(&other, &path, "admin").await;

    // An owner made an admin may still invite admins, not owners.
    let res = owner
        .patch(
            &format!("{path}/members/{}", id(&second).await),
            json!({ "role": "admin" }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(owner.get(&as_owner).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(owner.get(&as_admin).await.status(), StatusCode::OK);

    // A removed member's links are gone.
    let res = owner
        .send(
            reqwest::Method::DELETE,
            &format!("{path}/members/{}", id(&admin).await),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(owner.get(&by_admin).await.status(), StatusCode::NOT_FOUND);

    // So are a deleted account's.
    assert_eq!(owner.get(&by_other).await.status(), StatusCode::OK);
    let res = other
        .post("/api/me/delete", json!({ "password": "member password" }))
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(owner.get(&by_other).await.status(), StatusCode::NOT_FOUND);
}
