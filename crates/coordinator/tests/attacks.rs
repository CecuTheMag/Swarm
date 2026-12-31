//! The coordinator attacked (spec 0056): every address of its own list, called by everyone
//! who must not use it. An address added later must be put in the table, or a test fails.

use base64::{Engine, engine::general_purpose::STANDARD};
use coordinator::{Config, State, accounts, auth::PUBLIC_NETWORK};
use protocol::api::{CreatedApiKey, CreatedInvite, Me, NetworkView};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

mod spoil;

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");
const PASSWORD: &str = "member password";
const TOKEN: &str = "the submit token of the attacked server";
/// In everything network A has: no refusal may repeat it.
const MARK: &str = "Тайна";

/// The least that may use an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Least {
    Anyone,
    /// Whoever holds the one-time token or code in the address.
    Link,
    /// Any account.
    Person,
    /// The key of any network (or a member who names their network in a header).
    Key,
    /// In the network: its viewers and its keys.
    Viewer,
    /// Its administrators and its keys.
    Admin,
    /// Its administrators in person, never a key.
    Manager,
    Owner,
    /// An administrator of the public network, or the submit token.
    Token,
    /// An administrator of the platform.
    Platform,
}
use Least::*;

/// Every address of the server, with the least that may use it.
const ADDRESSES: &[(&str, &str, Least)] = &[
    ("get", "/healthz", Anyone),
    ("get", "/api/stats", Anyone),
    ("get", "/api/audit/sample", Anyone),
    ("get", "/api/flags", Anyone),
    ("get", "/api/jobs", Anyone),
    ("get", "/api/jobs/{id}", Anyone),
    ("get", "/api/jobs/{id}/image.png", Anyone),
    ("get", "/api/lab-installer", Anyone),
    ("get", "/api/lab-installer/{file}", Anyone),
    ("get", "/api/programs/approved", Anyone),
    ("get", "/api/timetables/example", Anyone),
    // Named by the SHA-256 of what is in them: only who was told it can ask.
    ("get", "/api/modules/{file}", Anyone),
    ("get", "/api/blobs/{file}", Anyone),
    ("get", "/api/models/{path}", Anyone),
    ("get", "/ws/worker", Anyone),
    ("get", "/ws/dashboard", Anyone),
    ("post", "/api/auth/login", Anyone),
    ("post", "/api/auth/logout", Anyone),
    ("post", "/api/access-requests", Anyone),
    ("get", "/api/join/{code}", Link),
    ("get", "/ws/join/{code}/summary", Link),
    ("get", "/api/invites/{token}", Link),
    ("post", "/api/invites/{token}", Link),
    ("get", "/api/password-links/{token}", Link),
    ("post", "/api/password-links/{token}", Link),
    ("get", "/api/me", Person),
    ("patch", "/api/me", Person),
    ("get", "/api/me/export", Person),
    ("get", "/api/me/sessions", Person),
    ("delete", "/api/me/sessions/{id}", Person),
    ("post", "/api/me/sign-out-others", Person),
    ("post", "/api/me/password", Person),
    ("get", "/api/me/second-step", Person),
    ("post", "/api/me/second-step", Person),
    ("post", "/api/me/second-step/on", Person),
    ("post", "/api/me/second-step/off", Person),
    ("post", "/api/me/second-step/recovery", Person),
    ("post", "/api/me/delete", Person),
    ("get", "/api/networks", Person),
    ("post", "/api/networks", Person),
    ("get", "/api/key", Key),
    ("get", "/v1/models", Key),
    ("post", "/v1/chat/completions", Key),
    ("post", "/v1/mcp", Key),
    ("get", "/api/networks/{id}", Viewer),
    ("get", "/api/networks/{id}/devices", Viewer),
    ("get", "/api/networks/{id}/health", Viewer),
    ("get", "/api/networks/{id}/jobs", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/effort", Viewer),
    ("get", "/api/networks/{id}/teams/{run}/effort", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/alignment", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/image.png", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/leaderboard", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/model.json", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/outputs", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/pictures", Viewer),
    (
        "get",
        "/api/networks/{id}/jobs/{job}/pictures/{index}",
        Viewer,
    ),
    ("get", "/api/networks/{id}/jobs/{job}/timetable", Viewer),
    ("get", "/api/networks/{id}/jobs/{job}/transcript", Viewer),
    ("get", "/api/networks/{id}/members", Viewer),
    ("get", "/api/networks/{id}/programs", Viewer),
    ("get", "/api/networks/{id}/ready", Viewer),
    ("get", "/api/networks/{id}/schools", Viewer),
    ("get", "/api/networks/{id}/schools/{school}", Viewer),
    ("get", "/api/networks/{id}/teams", Viewer),
    ("get", "/api/networks/{id}/teams/{run}", Viewer),
    ("get", "/api/networks/{id}/telemetry", Viewer),
    ("get", "/ws/networks/{id}/live", Viewer),
    ("get", "/api/networks/{id}/storage", Admin),
    ("post", "/api/networks/{id}/health/summary", Admin),
    ("post", "/api/networks/{id}/jobs", Admin),
    ("patch", "/api/networks/{id}/jobs/{job}", Admin),
    ("post", "/api/networks/{id}/jobs/{job}/cancel", Admin),
    (
        "post",
        "/api/networks/{id}/jobs/{job}/accept-unchecked",
        Admin,
    ),
    ("put", "/api/networks/{id}/jobs/{job}/timetable", Admin),
    ("put", "/api/networks/{id}/jobs/{job}/transcript", Admin),
    ("delete", "/api/networks/{id}/jobs/{job}/timetable", Admin),
    ("post", "/api/networks/{id}/programs", Admin),
    (
        "post",
        "/api/networks/{id}/programs/{program}/review",
        Admin,
    ),
    ("post", "/api/networks/{id}/recordings", Admin),
    ("post", "/api/networks/{id}/schools", Admin),
    ("put", "/api/networks/{id}/schools/{school}", Admin),
    ("delete", "/api/networks/{id}/schools/{school}", Admin),
    ("post", "/api/networks/{id}/teams", Admin),
    ("post", "/api/networks/{id}/teams/{run}/cancel", Admin),
    (
        "post",
        "/api/networks/{id}/chaos/workers/{worker}/kill",
        Admin,
    ),
    (
        "post",
        "/api/networks/{id}/chaos/workers/{worker}/cut",
        Admin,
    ),
    ("post", "/api/networks/{id}/chaos/cheaters", Admin),
    ("patch", "/api/networks/{id}", Manager),
    ("get", "/api/networks/{id}/journal", Manager),
    ("post", "/api/networks/{id}/invites", Manager),
    ("get", "/api/networks/{id}/keys", Manager),
    ("post", "/api/networks/{id}/keys", Manager),
    ("delete", "/api/networks/{id}/keys/{key}", Manager),
    ("patch", "/api/networks/{id}/devices/{device}", Manager),
    ("delete", "/api/networks/{id}/devices/{device}", Manager),
    ("delete", "/api/networks/{id}/jobs/{job}", Owner),
    ("patch", "/api/networks/{id}/members/{account}", Owner),
    // Oneself, anyone may; the account attacked is somebody else's.
    ("delete", "/api/networks/{id}/members/{account}", Owner),
    ("delete", "/api/networks/{id}", Owner),
    ("post", "/api/jobs", Token),
    ("post", "/api/jobs/{id}/cancel", Token),
    ("post", "/api/chaos/workers/{id}/kill", Token),
    ("post", "/api/chaos/workers/{id}/cut", Token),
    ("post", "/api/chaos/cheaters", Token),
    ("get", "/api/admin/access-requests", Platform),
    ("delete", "/api/admin/access-requests/{id}", Platform),
    ("post", "/api/admin/access-requests/{id}/link", Platform),
    ("get", "/api/admin/accounts", Platform),
    ("post", "/api/admin/accounts/{id}/password-link", Platform),
    ("delete", "/api/admin/accounts/{id}/second-step", Platform),
    ("get", "/api/admin/flags", Platform),
    ("patch", "/api/admin/flags/{key}", Platform),
    ("post", "/api/admin/invites", Platform),
    ("get", "/api/admin/journal", Platform),
    ("get", "/api/admin/programs", Platform),
    ("post", "/api/admin/programs/{program}/decision", Platform),
];

/// Let in, and told that here there is nothing to do: no device is connected, no job has
/// ended, the second step is off. In the order they are called.
const LET_IN_AND_TOLD: &[&str] = &[
    "get /api/networks/{id}/jobs/{job}/pictures/{index}: 404",
    "get /api/networks/{id}/jobs/{job}/model.json: 409",
    "get /api/networks/{id}/jobs/{job}/alignment: 409",
    "get /api/networks/{id}/jobs/{job}/outputs: 400",
    "post /api/networks/{id}/chaos/workers/{worker}/kill: 404",
    "post /api/networks/{id}/chaos/workers/{worker}/cut: 404",
    "put /api/networks/{id}/jobs/{job}/timetable: 400",
    "post /api/networks/{id}/chaos/cheaters: 400",
    "post /api/me/second-step/recovery: 409",
    "post /api/chaos/workers/{id}/kill: 404",
    "post /api/chaos/workers/{id}/cut: 404",
    "post /api/networks/{id}/teams: 400",
    "post /api/me/second-step/off: 409",
    "post /api/me/second-step/on: 400",
    "post /v1/chat/completions: 400",
    "post /api/chaos/cheaters: 400",
    "delete /api/networks/{id}/jobs/{job}/timetable: 404",
    "delete /api/me/sessions/{id}: 404",
];

#[derive(Clone)]
struct Caller {
    name: &'static str,
    http: Client,
    key: Option<String>,
    may: &'static [Least],
}

impl Caller {
    fn new(name: &'static str, key: Option<&str>, may: &'static [Least]) -> Self {
        Self {
            name,
            http: Client::builder().cookie_store(true).build().unwrap(),
            key: key.map(str::to_owned),
            may,
        }
    }

    async fn send(
        &self,
        origin: &str,
        page: &str,
        method: &str,
        path: &str,
        body: &Value,
    ) -> (StatusCode, String) {
        let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
        let mut req = self
            .http
            .request(method.clone(), format!("{origin}{path}"))
            .header("origin", page);
        if path.starts_with("/ws/") {
            req = req
                .header("connection", "Upgrade")
                .header("upgrade", "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==");
        } else if path.ends_with("/recordings") {
            req = req.body(vec![0x7F_u8; 8_000]);
        } else if method != Method::GET {
            req = req.json(body);
        }
        if let Some(key) = &self.key {
            req = req.bearer_auth(key);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        if status == StatusCode::SWITCHING_PROTOCOLS {
            return (status, String::new());
        }
        (
            status,
            String::from_utf8_lossy(&res.bytes().await.unwrap()).into_owned(),
        )
    }
}

/// A server with network A, which has one of everything, network B, and people around them.
struct World {
    db: PgPool,
    origin: String,
    a: Uuid,
    b: Uuid,
    /// What stands in the braces of an address, for A's things.
    ids: BTreeMap<&'static str, String>,
    callers: Vec<Caller>,
    job_body: Value,
    school_body: Value,
}

impl World {
    fn caller(&self, name: &str) -> &Caller {
        self.callers.iter().find(|c| c.name == name).unwrap()
    }

    async fn call(&self, who: &str, method: &str, path: &str, body: Value) -> Value {
        let (status, text) = self
            .caller(who)
            .send(&self.origin, &self.origin, method, path, &body)
            .await;
        assert!(
            status.is_success(),
            "{who}: {method} {path}: {status} {text}"
        );
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    /// The address with network `network` and A's things in it.
    fn fill(&self, path: &str, network: Uuid) -> String {
        let mut out = path.to_owned();
        if path.starts_with("/api/networks/{id}") || path.starts_with("/ws/networks/{id}") {
            out = out.replacen("{id}", &network.to_string(), 1);
        }
        // The kind of job whose page this is, so that only the caller is wrong.
        let job = match path.rsplit('/').next().unwrap() {
            "alignment" => "sw",
            "image.png" => "pt",
            "leaderboard" | "model.json" => "nn",
            "pictures" | "{index}" => "img",
            "timetable" => "tt",
            "transcript" => "asr",
            _ => "pi",
        };
        out = out.replace("{job}", &self.ids[job]);
        let one = match path {
            p if p.starts_with("/api/admin/accounts/") => "account",
            p if p.starts_with("/api/admin/access-requests/") => "request",
            p if p.starts_with("/api/jobs/") => "public job",
            p if p.starts_with("/api/chaos/workers/") => "worker",
            p if p.starts_with("/api/admin/flags/") => "flag",
            _ => "nothing",
        };
        out = out.replace("{id}", &self.ids[one]);
        if one == "flag" {
            out = out.replace("{key}", &self.ids[one]);
        }
        for name in [
            "school", "device", "key", "program", "run", "account", "worker", "index", "code",
            "token", "file", "path",
        ] {
            out = out.replace(&format!("{{{name}}}"), &self.ids[name]);
        }
        match path.rsplit('/').next().unwrap() {
            "alignment" => out.push_str("?query=0&hit=0"),
            "ready" => out.push_str("?template=pi"),
            _ => {}
        }
        assert!(!out.contains('{'), "{path} → {out}");
        out
    }

    /// A body the address takes, so that nothing but the caller can be refused.
    fn body(&self, method: &str, path: &str) -> Value {
        match (method, path.rsplit('/').next().unwrap()) {
            ("post", "jobs") => self.job_body.clone(),
            ("post", "schools") => self.school_body.clone(),
            ("put", "{school}") => {
                let mut body = self.school_body.clone();
                body["version"] = json!(1);
                body
            }
            ("put", "timetable") => json!({ "slots": "", "pinned": [] }),
            ("put", "transcript") => json!({ "pieces": [] }),
            ("patch", "{job}") => json!({ "hidden": true }),
            ("patch", "{device}") => json!({ "name": "взето" }),
            ("patch", "{account}") => json!({ "role": "viewer" }),
            ("patch", "{key}") => json!({ "enabled": false }),
            ("patch", "{id}") => json!({ "max_power": 25 }),
            ("patch", "me") => json!({ "name": "Друг" }),
            ("post", "networks") => json!({ "name": "Нова" }),
            ("post", "invites") => json!({ "role": "admin" }),
            ("post", "keys") => json!({ "label": "мой" }),
            ("post", "programs") => json!({ "name": "нова", "description": "",
                "module": STANDARD.encode(programs::fixtures::endless()) }),
            ("post", "decision") => json!({ "approve": true }),
            ("post", "teams") => json!({ "model": "test-code", "goal": "функция" }),
            ("post", "cheaters") => json!({ "count": 1, "collude": true }),
            ("post", "password") => json!({ "current": PASSWORD, "password": PASSWORD }),
            ("post", "second-step" | "delete") => json!({ "password": PASSWORD }),
            ("post", "login") => json!({ "email": "owner@swarm.test", "password": PASSWORD }),
            ("post", "access-requests") => json!({ "kind": "access", "email": "new@swarm.test",
                "name": "Нов", "note": "" }),
            // What is gone for good is asked for with the password.
            ("delete", "{job}" | "{id}") => json!({ "password": PASSWORD }),
            ("post", "on") => json!({ "code": "000000" }),
            ("post", "off" | "recovery") => json!({ "password": PASSWORD, "code": "000000" }),
            ("post", "mcp") => json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            ("post", "completions") => json!({ "model": "none", "messages": [] }),
            _ => json!({}),
        }
    }

    /// Everything in the database but when something was last seen.
    async fn everything(&self) -> BTreeMap<String, String> {
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' ORDER BY 1",
        )
        .fetch_all(&self.db)
        .await
        .unwrap();
        let mut all = BTreeMap::new();
        for table in tables {
            let sql = format!(
                "SELECT coalesce(string_agg(r, E'\\n' ORDER BY r), '') FROM (SELECT
                 (to_jsonb(t) - 'last_used_at' - 'last_seen_at' - 'last_login_at')::text AS r
                 FROM \"{table}\" t) rows"
            );
            let rows: String = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&self.db)
                .await
                .unwrap();
            all.insert(table, rows);
        }
        all
    }
}

#[expect(clippy::too_many_lines, reason = "one world, built in order")]
async fn world(db: PgPool) -> World {
    accounts::ensure_admin(&db, ADMIN.0, ADMIN.1).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let config = Config {
        // tests/accounts.rs has it on.
        admins_need_second_step: false,
        submit_token: Some(TOKEN.into()),
        test_models: true,
        ..Config::default()
    };
    let app = coordinator::router(State::new(db.clone(), config));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let mut w = World {
        db,
        origin,
        a: Uuid::nil(),
        b: Uuid::nil(),
        ids: BTreeMap::new(),
        callers: vec![
            Caller::new("nobody", None, &[]),
            Caller::new(
                "a made-up key",
                Some("swk_0123456789abcdef0123456789abcdef"),
                &[],
            ),
            // The first account owns the public network.
            Caller::new("a platform administrator", None, &[Person, Platform, Token]),
            Caller::new("the owner", None, &[Person, Viewer, Admin, Manager, Owner]),
            Caller::new("an administrator", None, &[Person, Viewer, Admin, Manager]),
            Caller::new("a viewer", None, &[Person, Viewer]),
            Caller::new("the owner of another network", None, &[Person]),
            Caller::new("the submit token", Some(TOKEN), &[Key, Token]),
        ],
        job_body: json!({ "template": "pi",
            "params": { "units": 2, "samples_per_unit": 1024, "seed": 7 } }),
        school_body: Value::Null,
    };
    let login = json!({ "email": ADMIN.0, "password": ADMIN.1 });
    w.call("a platform administrator", "post", "/api/auth/login", login)
        .await;

    // The people, each by an invitation.
    for (who, email) in [
        ("the owner", "owner@swarm.test"),
        ("the owner of another network", "other@swarm.test"),
    ] {
        let made = w
            .call(
                "a platform administrator",
                "post",
                "/api/admin/invites",
                json!({}),
            )
            .await;
        join(&w, who, email, made).await;
    }
    let made = json!({ "name": format!("{MARK} мрежа") });
    let a: NetworkView =
        serde_json::from_value(w.call("the owner", "post", "/api/networks", made).await).unwrap();
    w.a = a.id;
    let b = w
        .call(
            "the owner of another network",
            "post",
            "/api/networks",
            json!({ "name": "Друга" }),
        )
        .await;
    w.b = serde_json::from_value::<NetworkView>(b).unwrap().id;
    let at = |rest: &str| format!("/api/networks/{}{rest}", a.id);
    for (who, role, email) in [
        ("an administrator", "admin", "admin2@swarm.test"),
        ("a viewer", "viewer", "viewer@swarm.test"),
    ] {
        let made = w
            .call(
                "the owner",
                "post",
                &at("/invites"),
                json!({ "role": role }),
            )
            .await;
        join(&w, who, email, made).await;
    }

    // A's things, the first of them a member who does nothing here.
    let made = w
        .call(
            "the owner",
            "post",
            &at("/invites"),
            json!({ "role": "viewer" }),
        )
        .await;
    w.callers
        .push(Caller::new("a bystander", None, &[Person, Viewer]));
    join(&w, "a bystander", "bystander@swarm.test", made).await;
    let me: Me =
        serde_json::from_value(w.call("a bystander", "get", "/api/me", Value::Null).await).unwrap();
    w.callers.pop();
    w.ids.insert("account", me.id.to_string());
    let made = json!({ "label": format!("{MARK} ключ") });
    let made: CreatedApiKey =
        serde_json::from_value(w.call("the owner", "post", &at("/keys"), made).await).unwrap();
    w.ids.insert("key", made.id.to_string());
    w.callers.push(Caller::new(
        "a key of the network",
        Some(&made.key),
        &[Key, Viewer, Admin],
    ));
    let path = format!("/api/networks/{}/keys", w.b);
    let made = w
        .call(
            "the owner of another network",
            "post",
            &path,
            json!({ "label": "x" }),
        )
        .await;
    let made: CreatedApiKey = serde_json::from_value(made).unwrap();
    w.callers.push(Caller::new(
        "a key of another network",
        Some(&made.key),
        &[Key],
    ));

    let mut school = serde_json::to_value(timetable::sample::school(3, 4)).unwrap();
    school["name"] = json!(format!("{MARK} училище"));
    w.school_body = json!({ "school": school });
    let made = w
        .call("the owner", "post", &at("/schools"), w.school_body.clone())
        .await;
    w.ids
        .insert("school", made["summary"]["id"].as_str().unwrap().into());
    let dna = "ACGTTGCA".repeat(20);
    for (kind, params) in [
        ("pi", w.job_body["params"].clone()),
        (
            "tt",
            json!({ "school": school, "iterations": 10_000, "searches": 2, "seed": 1 }),
        ),
        (
            "nn",
            json!({ "dataset": "glyphs", "steps": 60, "hidden": [8], "layers": [1],
                "learning_rate": [0.05], "batch": [16], "seeds": 1, "seed": 9 }),
        ),
        (
            "sw",
            json!({ "alphabet": "dna", "database": format!(">x\n{dna}\n"), "top": 1,
                "queries": [{ "name": MARK, "sequence": dna }] }),
        ),
        (
            "img",
            json!({ "model": "test-sketch", "prompts": [MARK], "seed": 5 }),
        ),
        (
            "pt",
            sim_worker::pt_job(64, 64, 32, 1, 1, 7)["params"].clone(),
        ),
    ] {
        let made = json!({ "template": kind, "params": params });
        let job = w.call("the owner", "post", &at("/jobs"), made).await;
        w.ids.insert(kind, job["id"].as_str().unwrap().into());
    }
    // The sound every caller here sends (`Caller::send`), so the job's piece is there.
    let sound = w
        .call("the owner", "post", &at("/recordings"), Value::Null)
        .await;
    let speech = json!({ "template": "asr", "params": {
        "model": protocol::templates::asr::catalog().models[0].id, "language": "bg", "name": MARK,
        "chunks": [{ "sha256": sound["sha256"], "start_ms": 0, "ms": 500 }] } });
    let job = w.call("the owner", "post", &at("/jobs"), speech).await;
    w.ids.insert("asr", job["id"].as_str().unwrap().into());
    let job = w
        .call("the submit token", "post", "/api/jobs", w.job_body.clone())
        .await;
    w.ids
        .insert("public job", job["id"].as_str().unwrap().into());
    let module = STANDARD.encode(programs::fixtures::fnv());
    let made = json!({ "name": format!("{MARK} програма"), "description": "", "module": module });
    let made = w.call("the owner", "post", &at("/programs"), made).await;
    w.ids.insert("program", made["id"].as_str().unwrap().into());

    let (device, run, request) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    for sql in [
        format!("INSERT INTO clients (id) VALUES ('{device}')"),
        format!(
            "INSERT INTO devices (id, network_id, client_id, name, backend, vendor, architecture)
             VALUES ('{device}', '{}', '{device}', '{MARK}-07', 'native', 'cpu', 'x86_64')",
            w.a
        ),
        format!(
            "INSERT INTO team_runs (id, network_id, model, goal, status)
             VALUES ('{run}', '{}', 'test-code', '{MARK}', 'writing')",
            w.a
        ),
        format!(
            "INSERT INTO access_requests (id, email, name, note, kind)
             VALUES ('{request}', 'x@swarm.test', '{MARK}', '', 'access')"
        ),
    ] {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&w.db)
            .await
            .unwrap();
    }
    for (name, id) in [("device", device), ("run", run), ("request", request)] {
        w.ids.insert(name, id.to_string());
    }
    for (name, value) in [
        ("worker", Uuid::now_v7().to_string()),
        ("nothing", Uuid::now_v7().to_string()),
        ("index", "0".into()),
        ("flag", "public_programs".into()),
        ("code", "ABC123".into()),
        ("token", "none".into()),
        ("file", format!("{}.wasm", "0".repeat(64))),
        ("path", "none/none.bin".into()),
    ] {
        w.ids.insert(name, value);
    }
    w
}

async fn join(w: &World, who: &str, email: &str, made: Value) {
    let invite: CreatedInvite = serde_json::from_value(made).unwrap();
    let body = json!({ "email": email, "name": "Човек", "password": PASSWORD });
    w.call(who, "post", &format!("/api/invites/{}", invite.token), body)
        .await;
}

/// Says everything that is different, not only that something is.
fn assert_untouched(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) {
    for (table, rows) in before {
        assert_eq!(rows, &after[table], "{table} was changed by a refused call");
    }
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_address_is_missing_from_the_table(db: PgPool) {
    let w = world(db).await;
    let api = w
        .call("nobody", "get", "/api/openapi.json", Value::Null)
        .await;
    let there: BTreeSet<(String, String)> = api["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, methods)| {
            let methods = methods.as_object().unwrap().keys();
            methods.map(move |m| (m.clone(), path.clone()))
        })
        .collect();
    let known: BTreeSet<(String, String)> = ADDRESSES
        .iter()
        .map(|(m, p, _)| ((*m).into(), (*p).into()))
        .collect();
    assert_eq!(known.len(), ADDRESSES.len(), "an address is there twice");
    assert_eq!(there, known);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn everyone_is_refused_what_is_not_theirs(db: PgPool) {
    let w = world(db).await;
    let before = w.everything().await;
    let mut let_in = Vec::new();
    let mut calls = 0;
    for (method, path, least) in ADDRESSES {
        if matches!(least, Anyone | Link) {
            continue;
        }
        let url = w.fill(path, w.a);
        let body = w.body(method, path);
        for who in w.callers.iter().filter(|c| !c.may.contains(least)) {
            calls += 1;
            let (status, said) = who.send(&w.origin, &w.origin, method, &url, &body).await;
            let inside = who.may.contains(&Viewer);
            let expected = match (who.name, least) {
                ("nobody" | "a made-up key", _) => StatusCode::UNAUTHORIZED,
                // A key is not a person, and has no account to speak of.
                (_, Person | Platform | Key) if who.key.is_some() => StatusCode::UNAUTHORIZED,
                (_, Key) => StatusCode::UNAUTHORIZED,
                (_, Platform) => StatusCode::FORBIDDEN,
                // Whoever is outside does not learn that there is such a network.
                (_, Token) => StatusCode::NOT_FOUND,
                _ if inside => StatusCode::FORBIDDEN,
                _ => StatusCode::NOT_FOUND,
            };
            if status != expected {
                let_in.push(format!(
                    "{} · {method} {path}: {status}, not {expected}: {said}",
                    who.name
                ));
            }
            if said.contains(MARK) {
                let_in.push(format!("{} · {method} {path} tells: {said}", who.name));
            }
        }
    }
    assert!(let_in.is_empty(), "{}", let_in.join("\n"));
    assert!(calls > 500, "only {calls} calls");
    assert_untouched(&before, &w.everything().await);
}

/// The same calls by those who may: none is refused, so the refusals above were for the
/// caller and not for a wrong address or body.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn those_who_may_are_let_in(db: PgPool) {
    let w = world(db).await;
    // What is read first, what is deleted last, and the network after all that is in it.
    let mut order: Vec<_> = ADDRESSES
        .iter()
        .filter(|(_, _, least)| !matches!(least, Anyone | Link))
        .collect();
    order.sort_by_key(|(method, path, _)| {
        let last = path.ends_with("/me/delete") || *path == "/api/networks/{id}";
        (
            *method == "delete" || last,
            last,
            *method != "get",
            std::cmp::Reverse(path.len()),
        )
    });
    let (mut refused, mut said_no) = (Vec::new(), Vec::new());
    for (method, path, least) in order {
        let who = match least {
            Person if *path == "/api/networks" => "the owner",
            Person => "a viewer",
            Key => "a key of another network",
            Viewer => "a viewer",
            Admin => "a key of the network",
            Manager => "an administrator",
            Owner => "the owner",
            Token => "the submit token",
            Platform => "a platform administrator",
            Anyone | Link => unreachable!(),
        };
        let (status, said) = w
            .caller(who)
            .send(
                &w.origin,
                &w.origin,
                method,
                &w.fill(path, w.a),
                &w.body(method, path),
            )
            .await;
        if !(status.is_success() || status == StatusCode::SWITCHING_PROTOCOLS) {
            said_no.push(said);
            refused.push(format!("{method} {path}: {}", status.as_u16()));
        }
    }
    assert_eq!(refused, LET_IN_AND_TOLD, "{}", said_no.join("\n"));
}

/// Spoiled bodies and queries, from those who may: told what is wrong, never a server error.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn rubbish_is_refused_and_not_a_server_error(db: PgPool) {
    let w = world(db).await;
    let rng = &mut spoil::rng();
    let rounds = spoil::number("SWARM_RUBBISH", 1_500) / 100;
    let mut broken = BTreeMap::new();
    let mut answers = BTreeMap::<u16, u32>::new();
    for (method, path, least) in ADDRESSES {
        // What would end the sessions and the network that the rest needs.
        if path.contains("/me") || path.ends_with("/logout") || *method == "delete" {
            continue;
        }
        let who = match least {
            Token => "the submit token",
            Platform => "a platform administrator",
            _ => "the owner",
        };
        let plain = w.fill(path, w.a);
        let mut asks: Vec<(String, Value)> = Vec::new();
        // A zero, which the database cannot keep, in every part of the address…
        let parts: Vec<&str> = path.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            if part.starts_with('{') {
                let mut filled: Vec<&str> = plain.split('/').collect();
                filled[i] = "a%00b";
                asks.push((filled.join("/"), w.body(method, path)));
            }
        }
        let mut bodies = vec![w.body(method, path)];
        if path.ends_with("/jobs") {
            bodies.extend(spoil::jobs().into_iter().map(
                |(kind, params, _)| json!({ "name": "x", "template": kind, "params": params }),
            ));
        }
        for body in &bodies {
            if *method == "get" {
                break;
            }
            // … in every text of the body, one at a time…
            for i in 0.. {
                let mut with_zero = body.clone();
                if !zero(&mut with_zero, &mut { i }) {
                    break;
                }
                asks.push((plain.clone(), with_zero));
            }
            // … and all the other ways to be wrong.
            for _ in 0..rounds {
                asks.push((plain.clone(), spoil::spoiled(body, rng)));
            }
        }
        if *method == "get" {
            let names = [
                "limit",
                "offset",
                "before",
                "after",
                "from",
                "to",
                "q",
                "search",
                "status",
                "open_from",
                "open_to",
                "days",
                "format",
                "action",
                "cursor",
                "template",
            ];
            for name in names {
                for value in [
                    "%00",
                    "-1",
                    "99999999999999999999",
                    "9223372036854775807",
                    "x",
                    "",
                ] {
                    asks.push((format!("{plain}?{name}={value}"), Value::Null));
                }
            }
        }
        for (url, body) in asks {
            let (status, said) = w
                .caller(who)
                .send(&w.origin, &w.origin, method, &url, &body)
                .await;
            *answers.entry(status.as_u16()).or_default() += 1;
            // Asking a model of a network without one is "unavailable", which is right.
            if status.is_server_error() && status != StatusCode::SERVICE_UNAVAILABLE {
                let sent: String = body.to_string().chars().take(300).collect();
                broken
                    .entry(format!("{method} {path}"))
                    .or_insert(format!("{url} {status} {said} {sent}"));
            }
        }
    }
    println!("{answers:?}");
    assert!(broken.is_empty(), "{broken:#?}");
}

/// Puts a zero into the text number `i` of `v`; false when there is none.
fn zero(v: &mut Value, i: &mut usize) -> bool {
    match v {
        Value::String(s) if *i == 0 => {
            s.push('\0');
            true
        }
        Value::String(_) => {
            *i -= 1;
            false
        }
        Value::Array(a) => a.iter_mut().any(|v| zero(v, i)),
        Value::Object(o) => o.values_mut().any(|v| zero(v, i)),
        _ => false,
    }
}

/// The owner of B, in their own network, asks for the things of A by their ids.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn nothing_of_another_network_is_reached_through_ones_own(db: PgPool) {
    let w = world(db).await;
    let before = w.everything().await;
    let mut reached = Vec::new();
    let mut calls = 0;
    for (method, path, _) in ADDRESSES {
        let Some(rest) = path.strip_prefix("/api/networks/{id}/") else {
            continue;
        };
        if !rest.contains('{') {
            continue;
        }
        calls += 1;
        let url = w.fill(path, w.b);
        let (status, said) = w
            .caller("the owner of another network")
            .send(&w.origin, &w.origin, method, &url, &w.body(method, path))
            .await;
        if status != StatusCode::NOT_FOUND || said.contains(MARK) {
            reached.push(format!("{method} {path}: {status} {said}"));
        }
    }
    // The public addresses, with a private job.
    let private = &w.ids["pi"];
    for (method, path) in [
        ("get", format!("/api/jobs/{private}")),
        ("get", format!("/api/jobs/{}/image.png", w.ids["pt"])),
        ("post", format!("/api/jobs/{private}/cancel")),
    ] {
        let (status, said) = w
            .caller("the submit token")
            .send(&w.origin, &w.origin, method, &path, &json!({}))
            .await;
        if status != StatusCode::NOT_FOUND || said.contains(MARK) {
            reached.push(format!("{method} {path}: {status} {said}"));
        }
    }
    // A job of B on A's program.
    let body = json!({ "template": "program",
        "params": { "program": w.ids["program"], "inputs": [""] } });
    let path = format!("/api/networks/{}/jobs", w.b);
    let (status, said) = w
        .caller("the owner of another network")
        .send(&w.origin, &w.origin, "post", &path, &body)
        .await;
    if !status.is_client_error() || said.contains(MARK) {
        reached.push(format!("A's program in B: {status} {said}"));
    }
    assert!(reached.is_empty(), "{}", reached.join("\n"));
    assert!(calls > 25, "only {calls} calls");
    assert_untouched(&before, &w.everything().await);
}

/// A page of another site, open in the browser of the one person who may do everything.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn another_sites_page_changes_nothing(db: PgPool) {
    let w = world(db).await;
    sqlx::query("UPDATE accounts SET is_admin = true")
        .execute(&w.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO memberships (network_id, account_id, role)
         SELECT $1, id, 'owner' FROM accounts WHERE email = 'owner@swarm.test'",
    )
    .bind(PUBLIC_NETWORK)
    .execute(&w.db)
    .await
    .unwrap();
    let before = w.everything().await;
    let mut done = Vec::new();
    let host = w.origin.strip_prefix("http://").unwrap();
    let pages = [
        "https://evil.example".to_owned(),
        "null".into(),
        format!("http://{host}.evil.example"),
        format!("http://evil.example/{host}"),
        format!("https://evil.example@{host}"),
    ];
    for (method, path, least) in ADDRESSES {
        // Listening to a network's events is reading by a socket, which no browser rule
        // but the cookie's keeps from another site's page.
        if *method == "get" && *path != "/ws/networks/{id}/live" || *least == Link {
            continue;
        }
        for page in &pages {
            let (status, said) = w
                .caller("the owner")
                .send(
                    &w.origin,
                    page,
                    method,
                    &w.fill(path, w.a),
                    &w.body(method, path),
                )
                .await;
            // The keys' addresses take no cookie without the header another site cannot send.
            let refused = [StatusCode::FORBIDDEN, StatusCode::UNAUTHORIZED];
            if !refused.contains(&status) {
                done.push(format!("{page} · {method} {path}: {status} {said}"));
            }
        }
    }
    assert!(done.is_empty(), "{}", done.join("\n"));
    assert_untouched(&before, &w.everything().await);
}

/// Every way out of a folder that a client may try, at every address that serves files.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_file_outside_its_folder_is_served(db: PgPool) {
    let home = std::env::temp_dir().join(format!("swarm-attacks-{}", Uuid::now_v7()));
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("secret.txt"), MARK).unwrap();
    let folder = |name: &str| {
        let folder = home.join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("open.txt"), "open").unwrap();
        Some(folder)
    };
    let config = Config {
        models_dir: folder("models").unwrap(),
        agent_updates: folder("updates"),
        runtimes: folder("runtimes"),
        ..Config::default()
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = coordinator::router(State::new(db, config));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let up = [
        "..",
        "%2e%2e",
        "%2E.",
        "..%2f..",
        "..%5c..",
        "%252e%252e",
        "....//..",
        ".%00.",
        "..;",
        "%c0%ae%c0%ae",
    ];
    let mut tries = 0;
    for door in [
        "/api/models",
        "/api/modules",
        "/api/blobs",
        "/api/lab-installer",
        "/agent/update",
        "/runtimes",
    ] {
        let absolute = home.join("secret.txt");
        let mut ways: Vec<String> = up
            .iter()
            .map(|u| format!("{door}/{u}/secret.txt"))
            .collect();
        ways.extend(up.iter().map(|u| format!("{door}/x/{u}/{u}/secret.txt")));
        ways.push(format!("{door}/{}", absolute.display()));
        ways.push(format!("{door}/%2f{}", absolute.display()));
        for way in ways {
            tries += 1;
            // By hand: a client library would tidy the path up before sending it.
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut wire = tokio::net::TcpStream::connect(addr).await.unwrap();
            let ask = format!("GET {way} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\n\r\n");
            wire.write_all(ask.as_bytes()).await.unwrap();
            let mut answer = Vec::new();
            wire.read_to_end(&mut answer).await.unwrap();
            let answer = String::from_utf8_lossy(&answer);
            assert!(answer.starts_with("HTTP/1.1 4"), "{way}: {answer}");
            assert!(!answer.contains(MARK), "{way}: {answer}");
        }
    }
    assert!(tries > 100, "only {tries} tries");
    std::fs::remove_dir_all(home).unwrap();
}

/// Megabytes are read only from someone known, and never more than the address takes.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_large_body_is_not_read_from_a_stranger(db: PgPool) {
    let w = world(db).await;
    let before = w.everything().await;
    let mut answered = 0;
    let mut let_in = Vec::new();
    for (method, path, least) in ADDRESSES {
        // Those for oneself or for anyone take a small body, or none.
        if ["get", "delete"].contains(method) || matches!(least, Anyone | Link | Person) {
            continue;
        }
        let url = w.fill(path, w.a);
        // Not JSON to its end: whoever parsed it would say 400, not who is missing.
        let body = "[".repeat(3 << 20);
        for who in ["nobody", "a made-up key"] {
            let who = w.caller(who);
            let mut req = who
                .http
                .request(
                    Method::from_bytes(method.to_uppercase().as_bytes()).unwrap(),
                    format!("{}{url}", w.origin),
                )
                .header("origin", &w.origin)
                .header("content-type", "application/json")
                .body(body.clone());
            if let Some(key) = &who.key {
                req = req.bearer_auth(key);
            }
            // A server that answers before reading may close the line on the sender, on a busy
            // computer more often: asked again, so that enough answers are seen.
            let mut answer = None;
            for _ in 0..10 {
                if let Ok(res) = req.try_clone().unwrap().send().await {
                    answer = Some(res);
                    break;
                }
            }
            let Some(res) = answer else { continue };
            answered += 1;
            let status = res.status();
            if !status.is_client_error() {
                let_in.push(format!("{} · {method} {path}: {status}", who.name));
            }
            let large = [
                "/jobs",
                "/programs",
                "/schools",
                "{school}",
                "/completions",
                "/mcp",
            ];
            if large.iter().any(|l| path.ends_with(l)) && status != StatusCode::UNAUTHORIZED {
                let_in.push(format!("{} · {method} {path} was read: {status}", who.name));
            }
        }
    }
    assert!(let_in.is_empty(), "{}", let_in.join("\n"));
    assert!(answered > 60, "only {answered} answers");
    assert_untouched(&before, &w.everything().await);
}
