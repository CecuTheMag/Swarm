//! Private data is sealed in the database (spec 0054): what a school, its people and their
//! models said is in no table in words, however it got there.

use base64::{Engine, engine::general_purpose::STANDARD};
use coordinator::{
    Config, State, accounts,
    seal::{self, Keys},
};
use protocol::{
    JobSummary, SchoolRecord,
    api::{CreatedApiKey, NetworkView, TeamRun},
    templates::{asr, code},
};
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");

struct Lab {
    http: Client,
    origin: String,
    network: NetworkView,
    key: String,
    model: String,
    db: PgPool,
}

impl Lab {
    async fn new(db: &PgPool, config: Config) -> Self {
        accounts::ensure_admin(db, ADMIN.0, ADMIN.1).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let origin = format!("http://{addr}");
        let app = coordinator::router(State::new(db.clone(), config));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let admin = Client::builder().cookie_store(true).build().unwrap();
        let post = async |path: &str, body: Value| {
            let res = admin
                .post(format!("{origin}{path}"))
                .header("origin", &origin)
                .json(&body)
                .send()
                .await
                .unwrap();
            assert!(res.status().is_success(), "{path}: {}", res.status());
            res
        };
        post(
            "/api/auth/login",
            json!({ "email": ADMIN.0, "password": ADMIN.1 }),
        )
        .await;
        let network: NetworkView = post("/api/networks", json!({ "name": "Кабинет" }))
            .await
            .json()
            .await
            .unwrap();
        let path = format!("/api/networks/{}/keys", network.id);
        let key: CreatedApiKey = post(&path, json!({ "label": "test" }))
            .await
            .json()
            .await
            .unwrap();
        let catalog = include_str!("../../../templates/code/catalog.json");
        let model = serde_json::from_str::<code::Catalog>(catalog)
            .unwrap()
            .models[0]
            .id
            .clone();
        // A computer that answers chats, repeating what it was told.
        let mut device = sim_worker::Options {
            url: format!("ws://{addr}/ws/worker"),
            join_code: Some(network.join_code.clone()),
            exit_when_idle: false,
            ..Default::default()
        };
        device.writer = Some((
            model.clone(),
            sim_worker::Writer(Arc::new(|_| code::UnitOutput {
                solution: String::new(),
                rounds: 1,
                visible: vec![],
                tokens: 0,
            })),
        ));
        tokio::spawn(sim_worker::run(device));
        for _ in 0..100 {
            let connected: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM workers)")
                .fetch_one(db)
                .await
                .unwrap();
            if connected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Self {
            http: Client::new(),
            origin,
            network,
            key: key.key,
            model,
            db: db.clone(),
        }
    }

    async fn post(&self, path: &str, body: impl Into<reqwest::Body>) -> reqwest::Response {
        let res = self
            .http
            .post(format!("{}{path}", self.origin))
            .bearer_auth(&self.key)
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        if !res.status().is_success() {
            panic!("{path}: {} {}", res.status(), res.text().await.unwrap());
        }
        res
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> T {
        let res = self
            .http
            .get(format!("{}{path}", self.origin))
            .bearer_auth(&self.key)
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success(), "{path}: {}", res.status());
        res.json().await.unwrap()
    }

    fn at(&self, rest: &str) -> String {
        format!("/api/networks/{}{rest}", self.network.id)
    }

    /// Puts `word` into everything private a network holds. Returns the school's address.
    async fn tell(&self, word: &str) -> String {
        // A school, and a search for its timetable.
        let mut school = timetable::sample::school(3, 4);
        school.teachers[0].name = format!("{word} Иванова");
        let body = json!({ "school": school }).to_string();
        let saved: SchoolRecord = self
            .post(&self.at("/schools"), body)
            .await
            .json()
            .await
            .unwrap();
        let job = json!({ "template": "tt", "params": {
            "school": school, "iterations": 10000, "searches": 2, "seed": 1 } });
        self.post(&self.at("/jobs"), job.to_string()).await;

        // A chat, answered with the same words.
        let chat = json!({ "model": self.model, "messages": [
            { "role": "user", "content": format!("Кой е {word}?") }] });
        let answer: Value = self
            .post("/v1/chat/completions", chat.to_string())
            .await
            .json()
            .await
            .unwrap();
        assert!(answer.to_string().contains(word), "{answer}");

        // A voice, and a job on it.
        let sound = format!("{word} ").repeat(400);
        let piece: Value = self
            .post(&self.at("/recordings"), sound)
            .await
            .json()
            .await
            .unwrap();
        let chunk = json!({ "sha256": piece["sha256"], "ms": piece["ms"], "start_ms": 0 });
        let job = json!({ "template": "asr", "quorum": 2, "params": {
            "model": asr::catalog().models[0].id, "language": "bg", "chunks": [chunk] } });
        self.post(&self.at("/jobs"), job.to_string()).await;

        // A program that carries the word in a section of its own.
        let mut module = programs::fixtures::fnv();
        module.extend([0, word.len() as u8 + 2, 1, b'x']);
        module.extend(word.as_bytes());
        let upload = json!({ "name": "Програма", "description": "",
            "module": STANDARD.encode(module) });
        self.post(&self.at("/programs"), upload.to_string()).await;

        // A team's work.
        let team = json!({ "model": self.model, "goal": format!("Модул за {word}"),
            "tests": format!("def test_it():\n    assert '{word}'\n") });
        self.post(&self.at("/teams"), team.to_string()).await;

        saved.summary.id.to_string()
    }

    /// Where `word` stands in the database, in letters or as bytes.
    async fn found(&self, word: &str) -> Vec<String> {
        let tables: Vec<String> =
            sqlx::query_scalar("SELECT tablename::text FROM pg_tables WHERE schemaname = 'public'")
                .fetch_all(&self.db)
                .await
                .unwrap();
        let as_bytes: String = word.bytes().map(|b| format!("{b:02x}")).collect();
        let mut found = Vec::new();
        for table in tables {
            let sql = format!(
                "SELECT count(*) FROM {table} t
                 WHERE strpos(t::text, $1) > 0 OR strpos(t::text, $2) > 0"
            );
            let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(word)
                .bind(&as_bytes)
                .fetch_one(&self.db)
                .await
                .unwrap();
            if rows > 0 {
                found.push(table);
            }
        }
        found.sort();
        found
    }

    async fn reads(&self, school: &str, word: &str) {
        let kept: SchoolRecord = self.get(&self.at(&format!("/schools/{school}"))).await;
        assert_eq!(kept.school.teachers[0].name, format!("{word} Иванова"));
        let jobs: Vec<JobSummary> = self.get(&self.at("/jobs")).await;
        // Not the team's own question, which nobody has answered yet.
        let holds = |v: &Value| v.to_string().contains(word);
        let answered = |j: &JobSummary| {
            j.template == "chat" && holds(&j.params) && j.result.as_ref().is_some_and(holds)
        };
        assert!(jobs.iter().any(answered), "{jobs:?}");
        let runs: Vec<TeamRun> = self.get(&self.at("/teams")).await;
        let run = runs.iter().find(|r| r.goal.contains(word)).unwrap();
        assert!(run.tests.as_ref().unwrap().contains(word));
    }
}

fn config(data_keys: Option<Keys>) -> Config {
    Config {
        data_keys,
        admins_need_second_step: false,
        redundancy: 1,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        no_work_retry: Duration::from_millis(100),
        ..Config::default()
    }
}

/// A server that had no key is given one, then another.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn what_was_open_is_sealed_and_what_comes_after_too(db: PgPool) {
    let lab = Lab::new(&db, config(None)).await;
    let before = lab.tell("Тайна").await;
    // The search sees the word everywhere it should later be missing.
    let open = lab.found("Тайна").await;
    for table in [
        "blobs",
        "jobs",
        "leases",
        "modules",
        "schools",
        "team_runs",
        "units",
    ] {
        assert!(open.iter().any(|t| t == table), "{table} not in {open:?}");
    }
    seal::check(&db, None).await.unwrap();

    let first = Keys::parse("MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=").unwrap();
    seal::use_keys(first.clone());
    seal::check(&db, Some(&first)).await.unwrap();
    assert!(seal::seal_rest(&db, &first).await.unwrap() > 6);
    assert_eq!(lab.found("Тайна").await, [""; 0]);
    assert_eq!(seal::seal_rest(&db, &first).await.unwrap(), 0, "twice");
    lab.reads(&before, "Тайна").await;

    let after = lab.tell("Загадка").await;
    assert_eq!(lab.found("Загадка").await, [""; 0]);
    assert_eq!(
        seal::seal_rest(&db, &first).await.unwrap(),
        0,
        "all at once"
    );
    lab.reads(&after, "Загадка").await;
    lab.reads(&before, "Тайна").await;

    // No key, or another one alone, and the server does not start.
    let word = |e: anyhow::Error| e.to_string();
    let none = word(seal::check(&db, None).await.unwrap_err());
    assert!(none.contains("SWARM_DATA_KEY"), "{none}");
    let other = "YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXphYmNkZWY=";
    let alone = Keys::parse(other).unwrap();
    let lacks = word(seal::check(&db, Some(&alone)).await.unwrap_err());
    assert!(lacks.contains("lacks the key"), "{lacks}");
    // The new one first and the old one after it: then the old one may go.
    let both = Keys::parse(&format!(
        "{other},MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE="
    ))
    .unwrap();
    seal::check(&db, Some(&both)).await.unwrap();
    assert!(seal::seal_rest(&db, &both).await.unwrap() > 12);
    seal::check(&db, Some(&alone)).await.unwrap();
    assert!(seal::check(&db, Some(&first)).await.is_err());
}

/// Jobs on the public network are open, as any volunteer's browser computes them.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn public_jobs_stay_open(db: PgPool) {
    let config = config(Some(Keys::random()));
    let keys = config.data_keys.clone().unwrap();
    let _state = State::new(db.clone(), config);
    let network = coordinator::auth::PUBLIC_NETWORK;
    let pi = coordinator::templates::get("pi").unwrap();
    let params = json!({ "samples_per_unit": 1000, "units": 1, "seed": 7 });
    let units = pi.template.split(&params);
    let units = units.expect("valid parameters");
    let new = coordinator::db::NewJob::new(network, pi, &params, units, 1);
    let job = coordinator::db::create_job(&db, new).await.unwrap();
    seal::check(&db, Some(&keys)).await.unwrap();
    assert_eq!(seal::seal_rest(&db, &keys).await.unwrap(), 0);
    let stored: Value = sqlx::query_scalar("SELECT params FROM jobs WHERE id = $1")
        .bind(job.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored, params);
}
