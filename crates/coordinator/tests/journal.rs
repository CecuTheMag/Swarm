//! Who changed what (spec 0053): every change leaves a line, which only administrators
//! read, and which names nobody whose account is deleted.

use coordinator::{Config, State, accounts};
use protocol::api::{
    CreatedApiKey, CreatedInvite, JournalAction as Did, JournalEntry, Me, NetworkView,
};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeSet;
use uuid::Uuid;

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");
const PASSWORD: &str = "member password";

struct Browser {
    http: Client,
    origin: String,
    key: Option<String>,
}

impl Browser {
    fn new(origin: &str) -> Self {
        Self {
            http: Client::builder().cookie_store(true).build().unwrap(),
            origin: origin.to_owned(),
            key: None,
        }
    }

    async fn call(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.origin))
            .header("origin", &self.origin)
            .json(&body);
        if let Some(key) = &self.key {
            req = req.bearer_auth(key);
        }
        let res = req.send().await.unwrap();
        (res.status(), res.json().await.unwrap_or_default())
    }

    /// Does it, and it must work.
    async fn done<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Value,
    ) -> T {
        let (status, said) = self.call(method, path, body).await;
        assert!(status.is_success(), "{path}: {status} {said}");
        serde_json::from_value(said).unwrap()
    }

    async fn journal(&self, network: Uuid) -> Vec<JournalEntry> {
        self.done(
            Method::GET,
            &format!("/api/networks/{network}/journal"),
            Value::Null,
        )
        .await
    }

    /// Someone new with the invitation `token`; returns their browser and account.
    async fn accept(&self, token: &str, name: &str) -> (Browser, Uuid) {
        let them = Browser::new(&self.origin);
        let body =
            json!({ "email": format!("{name}@swarm.test"), "name": name, "password": PASSWORD });
        let _: Value = them
            .done(Method::POST, &format!("/api/invites/{token}"), body)
            .await;
        let me: Me = them.done(Method::GET, "/api/me", Value::Null).await;
        (them, me.id)
    }
}

async fn serve(db: &PgPool) -> Browser {
    accounts::ensure_admin(db, ADMIN.0, ADMIN.1).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let config = Config {
        // tests/accounts.rs has it on.
        admins_need_second_step: false,
        redundancy: 2,
        ..Config::default()
    };
    let app = coordinator::router(State::new(db.clone(), config));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let admin = Browser::new(&origin);
    let login = json!({ "email": ADMIN.0, "password": ADMIN.1 });
    let _: Value = admin.done(Method::POST, "/api/auth/login", login).await;
    admin
}

/// The addresses that change something and leave a line, with what the line says.
const LEAVE_A_LINE: &[(&str, &str, &[Did])] = &[
    ("post", "/api/networks", &[Did::NetworkMade]),
    ("patch", "/api/networks/{id}", &[Did::RulesChanged]),
    ("delete", "/api/networks/{id}", &[Did::NetworkDeleted]),
    ("post", "/api/networks/{id}/invites", &[Did::Invited]),
    ("post", "/api/invites/{token}", &[Did::MemberJoined]),
    (
        "patch",
        "/api/networks/{id}/members/{account}",
        &[Did::RoleChanged],
    ),
    (
        "delete",
        "/api/networks/{id}/members/{account}",
        &[Did::MemberRemoved, Did::MemberLeft],
    ),
    ("post", "/api/networks/{id}/keys", &[Did::KeyMade]),
    (
        "delete",
        "/api/networks/{id}/keys/{key}",
        &[Did::KeyRevoked],
    ),
    (
        "patch",
        "/api/networks/{id}/devices/{device}",
        &[Did::DeviceApproved],
    ),
    (
        "delete",
        "/api/networks/{id}/devices/{device}",
        &[Did::DeviceRemoved],
    ),
    ("post", "/api/jobs/{id}/cancel", &[Did::JobStopped]),
    (
        "post",
        "/api/networks/{id}/jobs/{job}/cancel",
        &[Did::JobStopped],
    ),
    (
        "post",
        "/api/networks/{id}/jobs/{job}/accept-unchecked",
        &[Did::JobAccepted],
    ),
    (
        "delete",
        "/api/networks/{id}/jobs/{job}",
        &[Did::JobDeleted],
    ),
    ("post", "/api/networks/{id}/schools", &[Did::SchoolMade]),
    (
        "put",
        "/api/networks/{id}/schools/{school}",
        &[Did::SchoolChanged],
    ),
    (
        "delete",
        "/api/networks/{id}/schools/{school}",
        &[Did::SchoolDeleted],
    ),
    ("post", "/api/networks/{id}/programs", &[Did::ProgramAdded]),
    (
        "post",
        "/api/networks/{id}/programs/{program}/review",
        &[Did::ProgramOffered],
    ),
    (
        "post",
        "/api/admin/programs/{program}/decision",
        &[Did::ProgramDecided],
    ),
    ("post", "/api/admin/invites", &[Did::Invited]),
    (
        "post",
        "/api/admin/access-requests/{id}/link",
        &[Did::Invited, Did::PasswordLinkMade],
    ),
    (
        "delete",
        "/api/admin/access-requests/{id}",
        &[Did::RequestDismissed],
    ),
    (
        "post",
        "/api/admin/accounts/{id}/password-link",
        &[Did::PasswordLinkMade],
    ),
    (
        "delete",
        "/api/admin/accounts/{id}/second-step",
        &[Did::SecondStepRemoved],
    ),
    ("patch", "/api/admin/flags/{key}", &[Did::FeatureSwitched]),
];

/// Those that need none, and why.
const NEED_NONE: &[(&str, &str)] = &[
    // The person's own account, which nobody else has a say in.
    ("post", "/api/auth/login"),
    ("post", "/api/auth/logout"),
    ("post", "/api/access-requests"),
    ("post", "/api/password-links/{token}"),
    ("patch", "/api/me"),
    ("post", "/api/me/password"),
    ("post", "/api/me/sign-out-others"),
    ("delete", "/api/me/sessions/{id}"),
    ("post", "/api/me/delete"),
    ("post", "/api/me/second-step"),
    ("post", "/api/me/second-step/on"),
    ("post", "/api/me/second-step/off"),
    ("post", "/api/me/second-step/recovery"),
    // Work, which the lists of jobs and runs show themselves.
    ("post", "/api/jobs"),
    ("post", "/api/networks/{id}/jobs"),
    ("post", "/api/networks/{id}/recordings"),
    ("post", "/api/networks/{id}/teams"),
    ("post", "/api/networks/{id}/teams/{run}/cancel"),
    ("post", "/api/networks/{id}/health/summary"),
    ("post", "/v1/chat/completions"),
    ("post", "/v1/mcp"),
    // Undone with the same button, and nothing is lost: a job put away and brought back.
    ("patch", "/api/networks/{id}/jobs/{job}"),
    // Corrections of a timetable or a transcript say themselves whose they are.
    ("put", "/api/networks/{id}/jobs/{job}/transcript"),
    ("put", "/api/networks/{id}/jobs/{job}/timetable"),
    ("delete", "/api/networks/{id}/jobs/{job}/timetable"),
    // The demonstration of failures; the devices come back by themselves.
    ("post", "/api/chaos/workers/{id}/kill"),
    ("post", "/api/chaos/workers/{id}/cut"),
    ("post", "/api/chaos/cheaters"),
    ("post", "/api/networks/{id}/chaos/workers/{worker}/kill"),
    ("post", "/api/networks/{id}/chaos/workers/{worker}/cut"),
    ("post", "/api/networks/{id}/chaos/cheaters"),
];

/// An address added later must be on one of the lists.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_address_that_changes_something_is_forgotten(db: PgPool) {
    let admin = serve(&db).await;
    let api: Value = admin
        .done(Method::GET, "/api/openapi.json", Value::Null)
        .await;
    let there: BTreeSet<(String, String)> = api["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, methods)| {
            let path = path.clone();
            methods
                .as_object()
                .unwrap()
                .keys()
                .filter(|m| ["post", "put", "patch", "delete"].contains(&m.as_str()))
                .map(move |m| (m.clone(), path.clone()))
        })
        .collect();
    let known: BTreeSet<(String, String)> = LEAVE_A_LINE
        .iter()
        .map(|(m, p, _)| (*m, *p))
        .chain(NEED_NONE.iter().copied())
        .map(|(m, p)| (m.to_owned(), p.to_owned()))
        .collect();
    assert_eq!(there, known);
}

/// What was done, by whom, to whom or what, and what about it.
type Said<'a> = (Did, Option<&'a str>, Option<&'a str>, Option<&'a str>);

fn said(lines: &[JournalEntry]) -> Vec<Said<'_>> {
    lines
        .iter()
        .rev()
        .map(|l| {
            let about = l.person.as_deref().or(l.thing.as_deref());
            (l.action, l.who.as_deref(), about, l.detail.as_deref())
        })
        .collect()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_networks_changes_are_told_to_its_administrators(db: PgPool) {
    let admin = serve(&db).await;
    let net: NetworkView = admin
        .done(
            Method::POST,
            "/api/networks",
            json!({ "name": "Кабинет 12" }),
        )
        .await;
    let at = |rest: &str| format!("/api/networks/{}{rest}", net.id);

    // Rules, twice within ten minutes: one line. Nothing changed: none.
    for power in [50, 75, 75] {
        let _: Value = admin
            .done(Method::PATCH, &at(""), json!({ "max_power": power }))
            .await;
    }
    let invite: CreatedInvite = admin
        .done(
            Method::POST,
            &at("/invites"),
            json!({ "role": "admin", "email": "x@y.bg" }),
        )
        .await;
    let (ana, ana_id) = admin.accept(&invite.token, "Ana").await;
    let invite: CreatedInvite = admin
        .done(Method::POST, &at("/invites"), json!({ "role": "viewer" }))
        .await;
    let (bob, bob_id) = admin.accept(&invite.token, "Bob").await;
    let _: Value = admin
        .done(
            Method::PATCH,
            &at(&format!("/members/{ana_id}")),
            json!({ "role": "owner" }),
        )
        .await;

    // A key acts under its own name.
    let made: CreatedApiKey = ana
        .done(
            Method::POST,
            &at("/keys"),
            json!({ "label": "Електронен дневник" }),
        )
        .await;
    let program = Browser {
        key: Some(made.key),
        ..Browser::new(&admin.origin)
    };
    let job: Value = program
        .done(Method::POST, &at("/jobs"), sim_worker::pi_job(2, 1000, 7))
        .await;
    let job = job["id"].as_str().unwrap().to_owned();
    let _: Value = program
        .done(Method::POST, &at(&format!("/jobs/{job}/cancel")), json!({}))
        .await;
    let _: Value = ana
        .done(
            Method::POST,
            &at(&format!("/jobs/{job}/accept-unchecked")),
            json!({}),
        )
        .await;
    sqlx::query("UPDATE jobs SET status = 'failed'")
        .execute(&db)
        .await
        .unwrap();
    let _: Value = ana
        .done(Method::DELETE, &at(&format!("/jobs/{job}")), json!({}))
        .await;
    let _: Value = ana
        .done(
            Method::DELETE,
            &at(&format!("/keys/{}", made.id)),
            json!({}),
        )
        .await;

    // Computers.
    let device = Uuid::now_v7();
    sqlx::query("INSERT INTO clients (id) VALUES ($1)")
        .bind(device)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO devices (id, network_id, client_id, name, status, backend, vendor, architecture)
         VALUES ($1, $2, $1, 'LAB-07', 'pending', 'native', 'cpu', 'x86_64')",
    )
    .bind(device)
    .bind(net.id)
    .execute(&db)
    .await
    .unwrap();
    let path = at(&format!("/devices/{device}"));
    for body in [json!({ "approve": true }), json!({ "approve": true })] {
        let _: Value = ana.done(Method::PATCH, &path, body).await;
    }
    let _: Value = ana.done(Method::DELETE, &path, json!({})).await;

    // Schools and programs.
    let school = timetable::sample::school(3, 4);
    let body = json!({ "school": school });
    let record: Value = ana.done(Method::POST, &at("/schools"), body).await;
    let path = at(&format!(
        "/schools/{}",
        record["summary"]["id"].as_str().unwrap()
    ));
    for version in [1, 2] {
        let body = json!({ "school": school, "version": version });
        let _: Value = ana.done(Method::PUT, &path, body).await;
    }
    let _: Value = ana.done(Method::DELETE, &path, json!({})).await;

    // Leaving, and being removed.
    let _: Value = bob
        .done(
            Method::DELETE,
            &at(&format!("/members/{bob_id}")),
            json!({}),
        )
        .await;
    let school = school.name.as_str();
    let (me, a, b) = (Some("admin"), Some("Ana"), Some("Bob"));
    let pi = Some(protocol::templates::pi::ID);
    let lines = admin.journal(net.id).await;
    assert_eq!(
        said(&lines),
        [
            (Did::NetworkMade, me, None, None),
            (Did::RulesChanged, me, None, Some("max_power")),
            (Did::Invited, me, None, Some("admin")),
            (Did::MemberJoined, a, None, Some("admin")),
            (Did::Invited, me, None, Some("viewer")),
            (Did::MemberJoined, b, None, Some("viewer")),
            (Did::RoleChanged, me, a, Some("owner")),
            (Did::KeyMade, a, Some("Електронен дневник"), None),
            (Did::JobStopped, None, None, pi),
            (Did::JobAccepted, a, None, pi),
            (Did::JobDeleted, a, None, pi),
            (Did::KeyRevoked, a, Some("Електронен дневник"), None),
            (Did::DeviceApproved, a, Some("LAB-07"), None),
            (Did::DeviceRemoved, a, Some("LAB-07"), None),
            (Did::SchoolMade, a, Some(school), None),
            (Did::SchoolChanged, a, Some(school), None),
            (Did::SchoolDeleted, a, Some(school), None),
            (Did::MemberLeft, b, None, None),
        ]
    );
    let by_key: Vec<_> = lines.iter().filter_map(|l| l.key.as_deref()).collect();
    assert_eq!(by_key, ["Електронен дневник"]);

    // The next page begins after the last line of this one.
    let older: Vec<JournalEntry> = admin
        .done(
            Method::GET,
            &at(&format!("/journal?before={}", lines[2].id)),
            Value::Null,
        )
        .await;
    assert_eq!(older, lines[3..]);

    // Only administrators of this network read it.
    let read = |who: &Browser| {
        let req = who.http.get(format!("{}{}", who.origin, at("/journal")));
        async move { req.send().await.unwrap().status() }
    };
    assert_eq!(read(&bob).await, StatusCode::NOT_FOUND);
    let invite: CreatedInvite = admin
        .done(Method::POST, &at("/invites"), json!({ "role": "viewer" }))
        .await;
    let (viewer, _) = admin.accept(&invite.token, "Vera").await;
    assert_eq!(read(&viewer).await, StatusCode::FORBIDDEN);
    assert_eq!(
        read(&Browser::new(&admin.origin)).await,
        StatusCode::UNAUTHORIZED
    );
    let other: NetworkView = viewer
        .done(Method::POST, "/api/networks", json!({ "name": "Друга" }))
        .await;
    let made: CreatedApiKey = viewer
        .done(
            Method::POST,
            &format!("/api/networks/{}/keys", other.id),
            json!({ "label": "чужд" }),
        )
        .await;
    let stranger = Browser {
        key: Some(made.key),
        ..Browser::new(&admin.origin)
    };
    let (status, _) = stranger
        .call(Method::GET, &at("/journal"), Value::Null)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Ana's account is deleted: the lines stay, her name does not.
    let _: Value = ana
        .done(
            Method::POST,
            "/api/me/delete",
            json!({ "password": PASSWORD }),
        )
        .await;
    let left = admin.journal(net.id).await;
    assert!(left.len() > lines.len());
    let all = serde_json::to_string(&left).unwrap();
    assert!(!all.contains("Ana") && !all.contains("x@y.bg"), "{all}");
    let stored: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(j::text, ' '), '') FROM journal j")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(
        !stored.contains("Ana") && !stored.contains("x@y.bg"),
        "{stored}"
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_platforms_changes_are_told_to_its_administrators(db: PgPool) {
    let admin = serve(&db).await;
    let invite: CreatedInvite = admin
        .done(Method::POST, "/api/admin/invites", json!({}))
        .await;
    let (ana, ana_id) = admin.accept(&invite.token, "Ana").await;
    let ask = |kind: &'static str, email: &'static str| {
        let origin = admin.origin.clone();
        async move {
            let body = json!({ "kind": kind, "email": email, "name": "Някой", "note": "" });
            let (status, said) = Browser::new(&origin)
                .call(Method::POST, "/api/access-requests", body)
                .await;
            assert!(status.is_success(), "{status} {said}");
        }
    };
    for (kind, email) in [
        ("access", "new@swarm.test"),
        ("password", "Ana@swarm.test"),
        ("access", "spam@swarm.test"),
    ] {
        ask(kind, email).await;
        let asked: Vec<Value> = admin
            .done(Method::GET, "/api/admin/access-requests", Value::Null)
            .await;
        let id = asked
            .iter()
            .find(|r| r["email"].as_str().unwrap().eq_ignore_ascii_case(email))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let path = format!("/api/admin/access-requests/{id}");
        if email.starts_with("spam") {
            let _: Value = admin.done(Method::DELETE, &path, json!({})).await;
        } else {
            let _: Value = admin
                .done(Method::POST, &format!("{path}/link"), json!({}))
                .await;
        }
    }
    let account = format!("/api/admin/accounts/{ana_id}");
    let _: Value = admin
        .done(Method::POST, &format!("{account}/password-link"), json!({}))
        .await;
    let _: Value = admin
        .done(Method::DELETE, &format!("{account}/second-step"), json!({}))
        .await;
    let _: Value = admin
        .done(
            Method::PATCH,
            "/api/admin/flags/ai_jobs",
            json!({ "enabled": false }),
        )
        .await;
    let net: NetworkView = admin
        .done(Method::POST, "/api/networks", json!({ "name": "Стара" }))
        .await;
    let _: Value = admin
        .done(
            Method::DELETE,
            &format!("/api/networks/{}", net.id),
            json!({}),
        )
        .await;

    let lines: Vec<JournalEntry> = admin
        .done(Method::GET, "/api/admin/journal", Value::Null)
        .await;
    let (me, a) = (Some("admin"), Some("Ana"));
    assert_eq!(
        said(&lines),
        [
            (Did::Invited, me, None, None),
            (Did::Invited, me, None, None),
            (Did::PasswordLinkMade, me, a, None),
            (Did::RequestDismissed, me, None, None),
            (Did::PasswordLinkMade, me, a, None),
            (Did::SecondStepRemoved, me, a, None),
            (Did::FeatureSwitched, me, Some("ai_jobs"), Some("off")),
            (Did::NetworkDeleted, me, Some("Стара"), None),
        ]
    );
    // Its sessions ended with the second step, so she signs in again; still not hers to read.
    let login = json!({ "email": "Ana@swarm.test", "password": PASSWORD });
    let _: Value = ana.done(Method::POST, "/api/auth/login", login).await;
    let (status, _) = ana
        .call(Method::GET, "/api/admin/journal", Value::Null)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
