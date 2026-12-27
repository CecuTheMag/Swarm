//! What is kept about a person (spec 0055): all of it in their file, nobody else's, and
//! nothing past its period.

use coordinator::{Config, State, accounts, privacy};
use protocol::api::{CreatedInvite, JournalAction, MemberView, MyData, NetworkView};
use reqwest::{Client, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");
const ANA: (&str, &str) = ("ana@swarm.test", "ana password 1");

struct Browser {
    http: Client,
    origin: String,
}

impl Browser {
    fn new(origin: &str) -> Self {
        Self {
            http: Client::builder().cookie_store(true).build().unwrap(),
            origin: origin.to_owned(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        let res = self
            .http
            .post(format!("{}{path}", self.origin))
            .header("origin", &self.origin)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success(), "{path}: {}", res.status());
        res
    }

    async fn export(&self) -> reqwest::Response {
        let url = format!("{}/api/me/export", self.origin);
        self.http.get(url).send().await.unwrap()
    }
}

/// An administrator with a network, and Ana, whom they made its administrator.
async fn people(db: &PgPool) -> (Browser, Browser, NetworkView) {
    accounts::ensure_admin(db, ADMIN.0, ADMIN.1).await.unwrap();
    sqlx::query("UPDATE accounts SET name = 'Борис Борисов'")
        .execute(db)
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let config = Config {
        admins_need_second_step: false,
        ..Config::default()
    };
    let app = coordinator::router(State::new(db.clone(), config));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let admin = Browser::new(&origin);
    let login = json!({ "email": ADMIN.0, "password": ADMIN.1 });
    admin.post("/api/auth/login", login).await;
    let network: NetworkView = admin
        .post("/api/networks", json!({ "name": "Кабинет 12" }))
        .await
        .json()
        .await
        .unwrap();
    let ana = Browser::new(&origin);
    let ask = json!({ "kind": "access", "email": ANA.0, "name": "Ана", "note": "по физика" });
    ana.post("/api/access-requests", ask).await;
    let invite: CreatedInvite = admin
        .post(
            &format!("/api/networks/{}/invites", network.id),
            json!({ "role": "admin", "email": ANA.0 }),
        )
        .await
        .json()
        .await
        .unwrap();
    ana.post(
        &format!("/api/invites/{}", invite.token),
        json!({ "email": ANA.0, "name": "Ана", "password": ANA.1 }),
    )
    .await;
    (admin, ana, network)
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_person_gets_everything_about_them_and_nothing_about_others(db: PgPool) {
    let (admin, ana, network) = people(&db).await;
    let keys = format!("/api/networks/{}/keys", network.id);
    ana.post(&keys, json!({ "label": "робот" })).await;
    let ask = json!({ "kind": "password", "email": ANA.0, "name": "Ана", "note": "забравих я" });
    ana.post("/api/access-requests", ask).await;

    let res = ana.export().await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    let disposition = res.headers()[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disposition.starts_with("attachment"), "{disposition}");
    let text = res.text().await.unwrap();
    let data: MyData = serde_json::from_str(&text).unwrap();
    assert_eq!((data.email.as_str(), data.name.as_str()), (ANA.0, "Ана"));
    assert!(!data.platform_admin && data.second_step_since.is_none());
    assert_eq!(data.networks.len(), 1);
    assert_eq!(data.networks[0].network, "Кабинет 12");
    assert_eq!(data.sessions.len(), 1);
    assert_eq!(data.invitations.len(), 1);
    assert!(data.invitations[0].used_at.is_some());
    assert_eq!(data.requests.len(), 1);
    assert_eq!(data.requests[0].note, "забравих я");
    let made = |l: &&protocol::api::MyJournalLine| l.action == JournalAction::KeyMade;
    let line = data.journal.iter().find(made).expect("the key she made");
    assert!(line.by_me && !line.to_me);
    assert_eq!(line.thing.as_deref(), Some("робот"));

    // Nobody else in it, no hash and no key.
    for foreign in ["Борис", ADMIN.0, "argon2", "hash", "secret", "totp"] {
        assert!(!text.contains(foreign), "{foreign} in {text}");
    }
    let of_admin = admin.export().await.text().await.unwrap();
    assert!(
        !of_admin.contains(ANA.0) && !of_admin.contains("Ана"),
        "{of_admin}"
    );
    let stranger = Browser::new(&ana.origin).export().await;
    assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
}

/// The people of a network see each other's names; the addresses only its administrators.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn only_administrators_see_the_others_addresses(db: PgPool) {
    let (admin, ana, network) = people(&db).await;
    let emails = async |who: &Browser| {
        let url = format!("{}/api/networks/{}/members", who.origin, network.id);
        let res = who.http.get(url).send().await.unwrap();
        let members: Vec<MemberView> = res.json().await.unwrap();
        assert_eq!(members.len(), 2);
        assert!(members.iter().all(|m| !m.name.is_empty()));
        members
            .into_iter()
            .filter_map(|m| m.email)
            .collect::<Vec<_>>()
    };
    assert_eq!(emails(&ana).await, [ADMIN.0, ANA.0]);
    sqlx::query("UPDATE memberships SET role = 'viewer' WHERE role <> 'owner'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(emails(&ana).await, [ANA.0]);
    assert_eq!(emails(&admin).await, [ADMIN.0, ANA.0]);
}

/// Every column that points at an account is in the file, or here with the reason it is not.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_column_about_a_person_is_forgotten(db: PgPool) {
    const IN_THE_FILE: &[&str] = &[
        "sessions.account_id",
        "memberships.account_id",
        "invites.used_by",
        "journal.actor_id",
        "journal.person_id",
    ];
    /// Who made or last changed a thing: the journal says it, and the thing is not theirs.
    const MADE_IT: &[&str] = &[
        "invites.created_by",
        "api_keys.created_by",
        "schools.updated_by",
        "timetable_edits.updated_by",
        "transcript_edits.updated_by",
        "feature_flags.updated_by",
    ];
    /// Hashes only: they say nothing to the person, and would help someone who took the file.
    const SECRETS: &[&str] = &[
        "password_links.account_id",
        "recovery_codes.account_id",
        "known_browsers.account_id",
    ];

    let mut found: Vec<String> = sqlx::query_scalar(
        "SELECT c.conrelid::regclass::text || '.' || a.attname
         FROM pg_constraint c JOIN pg_attribute a
           ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
         WHERE c.contype = 'f' AND c.confrelid = 'accounts'::regclass",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let mut known = [IN_THE_FILE, MADE_IT, SECRETS].concat();
    found.sort();
    known.sort_unstable();
    assert_eq!(found, known);
    // And every place an address or a person's name is written.
    let mut written: Vec<String> = sqlx::query_scalar(
        "SELECT table_name || '.' || column_name FROM information_schema.columns
         WHERE table_schema = 'public' AND column_name LIKE '%email%'",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    written.sort();
    assert_eq!(
        written,
        ["access_requests.email", "accounts.email", "invites.email"]
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn what_is_past_its_period_goes_and_nothing_else(db: PgPool) {
    let (_admin, ana, _) = people(&db).await;
    let ask = json!({ "kind": "password", "email": ANA.0, "name": "Ана", "note": "" });
    ana.post("/api/access-requests", ask).await;
    assert_eq!(privacy::forget_expired(&db).await.unwrap(), 0);

    let run = async |sql: &'static str| sqlx::query(sql).execute(&db).await.unwrap();
    run("INSERT INTO access_requests (id, email, name, note, kind, created_at)
         VALUES (gen_random_uuid(), 'old@swarm.test', 'x', '', 'access', now() - interval '31 days')")
    .await;
    run(
        "INSERT INTO journal (at, action) VALUES (now() - interval '366 days', 'key_made'),
                                                 (now() - interval '364 days', 'key_made')",
    )
    .await;
    run("INSERT INTO sessions (token_hash, account_id, expires_at)
         SELECT '\\x00', id, now() - interval '1 minute' FROM accounts LIMIT 1")
    .await;
    run(
        "INSERT INTO password_links (token_hash, account_id, expires_at)
         SELECT '\\x00', id, now() - interval '1 minute' FROM accounts LIMIT 1",
    )
    .await;
    // Of the invitations only one that nobody used and that ran out over 30 days ago.
    run(
        "INSERT INTO invites (token_hash, email, expires_at, used_at) VALUES
         ('\\x01', 'never@swarm.test', now() - interval '31 days', NULL),
         ('\\x02', 'late@swarm.test', now() - interval '29 days', NULL),
         ('\\x03', 'waiting@swarm.test', now() + interval '1 day', NULL),
         ('\\x04', 'used@swarm.test', now() - interval '99 days', now() - interval '99 days')",
    )
    .await;
    assert_eq!(privacy::forget_expired(&db).await.unwrap(), 5);
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT email FROM invites WHERE token_hash IN ('\\x01', '\\x02', '\\x03', '\\x04')
         ORDER BY email",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        left,
        ["late@swarm.test", "used@swarm.test", "waiting@swarm.test"]
    );
    assert_eq!(privacy::forget_expired(&db).await.unwrap(), 0);
    assert_eq!(
        ana.export().await.status(),
        StatusCode::OK,
        "still signed in"
    );
}
