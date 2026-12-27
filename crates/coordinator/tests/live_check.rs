//! The check of the live site (spec 0041) against a real coordinator: it passes when all
//! is well, says what is wrong when it is not, and leaves nothing behind.

use coordinator::{Config, State, accounts};
use live_check::{Check, Options, Outcome, run};
use protocol::api::{CreatedInvite, NetworkView};
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};

const PASSWORD: &str = "a test password 1";

async fn serve(db: &PgPool, config: Config) -> String {
    accounts::ensure_admin(db, "platform@swarm.test", PASSWORD)
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let state = State::new(
        db.clone(),
        Config {
            // The check's own administrator switches it on where a test says so.
            admins_need_second_step: false,
            ..config
        },
    );
    coordinator::spawn_reaper(state.clone());
    coordinator::spawn_progress(state.clone());
    let app = coordinator::router(state);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn post(http: &Client, base: &str, path: &str, body: Value) -> reqwest::Response {
    let res = http
        .post(format!("{base}{path}"))
        .header("origin", base)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success(), "{path}: {}", res.status());
    res
}

fn browser() -> Client {
    Client::builder().cookie_store(true).build().unwrap()
}

/// The jury's four accounts, as scripts/test-accounts.sh makes them.
async fn accounts(base: &str) -> Vec<(String, String)> {
    let admin = browser();
    let login = json!({ "email": "platform@swarm.test", "password": PASSWORD });
    post(&admin, base, "/api/auth/login", login).await;
    let accept = async |invite: reqwest::Response, name: &str| {
        let invite: CreatedInvite = invite.json().await.unwrap();
        let them = browser();
        let body =
            json!({ "email": format!("{name}@swarm.test"), "name": name, "password": PASSWORD });
        post(&them, base, &format!("/api/invites/{}", invite.token), body).await;
        them
    };
    let invite = post(&admin, base, "/api/admin/invites", json!({})).await;
    let owner = accept(invite, "owner").await;
    let network = post(&owner, base, "/api/networks", json!({ "name": "Защита" })).await;
    let network: NetworkView = network.json().await.unwrap();
    for role in ["admin", "viewer"] {
        let path = format!("/api/networks/{}/invites", network.id);
        accept(
            post(&owner, base, &path, json!({ "role": role })).await,
            role,
        )
        .await;
    }
    ["platform", "owner", "admin", "viewer"]
        .map(|n| (format!("{n}@swarm.test"), PASSWORD.to_owned()))
        .into()
}

fn python() -> Option<Arc<sim_worker::Python>> {
    let Some(dir) = std::env::var_os("SWARM_PYTHON_WASI") else {
        assert!(
            !std::env::var("SWARM_REQUIRE_SANDBOX").is_ok_and(|v| v == "1"),
            "SWARM_REQUIRE_SANDBOX=1 but SWARM_PYTHON_WASI is not set"
        );
        return None;
    };
    let python = sim_worker::load_python(std::path::Path::new(&dir));
    Some(Arc::new(python.expect("CPython for WASI")))
}

fn options(base: String, accounts: Vec<(String, String)>) -> Options {
    Options {
        base,
        accounts,
        python: None,
        pages: false,
        room: 0,
        patience: Duration::from_secs(60),
    }
}

/// A new kind of job needs a check too.
#[test]
fn no_kind_of_job_is_forgotten() {
    assert_eq!(coordinator::templates::ids(), live_check::KINDS);
}

/// The model files are not on a test machine; everything else must hold.
fn failures(checks: &[Check]) -> Vec<String> {
    checks
        .iter()
        .filter(|c| c.failed() && !c.name.starts_with("model "))
        .map(ToString::to_string)
        .collect()
}

fn outcome<'a>(checks: &'a [Check], name: &str) -> &'a Outcome {
    let check = checks.iter().find(|c| c.name.starts_with(name));
    &check.unwrap_or_else(|| panic!("no check {name}")).outcome
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn every_kind_of_job_and_every_role_is_checked_and_nothing_stays(db: PgPool) {
    let base = serve(&db, Config::default()).await;
    let mut o = options(base.clone(), accounts(&base).await);
    o.python = python();
    o.room = 5;
    let checks = run(&o).await;
    assert_eq!(failures(&checks), Vec::<String>::new());
    let kinds = [
        "π",
        "a rendered",
        "neural",
        "a timetable",
        "a sequence",
        "a network's own",
        "texts",
        "speech",
        "code",
        "chat",
        "a computer room",
        "a test account for every role",
    ];
    for kind in kinds {
        assert!(matches!(outcome(&checks, kind), Outcome::Ok(_)), "{kind}");
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0, "the check's jobs are deleted");
    let networks: Vec<String> = sqlx::query_scalar("SELECT name FROM networks ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(networks, ["Защита", "Общата мрежа"]);

    // The administrator signs in with a code too (spec 0052), which the check has not: the
    // password was right, and that is enough.
    sqlx::query("UPDATE accounts SET totp_secret = 'key', totp_on_at = now() WHERE is_admin")
        .execute(&db)
        .await
        .unwrap();
    o.room = 0;
    let again = run(&o).await;
    assert_eq!(failures(&again), Vec::<String>::new());
    assert!(
        matches!(outcome(&again, "sign-in 1"), Outcome::Ok(said) if said == "asked for a code")
    );

    // Nothing printed names an account.
    let printed: String = checks.iter().map(ToString::to_string).collect();
    assert!(!printed.contains("swarm.test") && !printed.contains(PASSWORD));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn what_is_wrong_is_said(db: PgPool) {
    let base = serve(&db, Config::default()).await;
    let mut accounts = accounts(&base).await;

    // Without accounts: said, and not taken for a success of the jobs.
    let checks = run(&options(base.clone(), Vec::new())).await;
    assert!(matches!(outcome(&checks, "sign-ins"), Outcome::Skipped(_)));
    assert!(matches!(
        outcome(&checks, "jobs of every kind"),
        Outcome::Skipped(_)
    ));
    // The models are missing here.
    assert!(
        checks
            .iter()
            .any(|c| c.name.starts_with("model ") && c.failed())
    );

    // A wrong password, and so no viewer; language models switched off; a network left by
    // a run that was cut off.
    accounts[3].1 = "another password".into();
    sqlx::query("UPDATE feature_flags SET enabled = false WHERE key = 'ai_jobs'")
        .execute(&db)
        .await
        .unwrap();
    let owner = browser();
    let login = json!({ "email": accounts[1].0, "password": PASSWORD });
    post(&owner, &base, "/api/auth/login", login).await;
    post(
        &owner,
        &base,
        "/api/networks",
        json!({ "name": "Нощна проверка" }),
    )
    .await;
    let checks = run(&options(base.clone(), accounts)).await;
    let failed = failures(&checks);
    assert_eq!(failed.len(), 2, "{failed:?}");
    assert!(
        failed[0].contains("sign-in 4: refused with 400"),
        "{failed:?}"
    );
    assert!(failed[1].contains("none is viewer"), "{failed:?}");
    assert!(matches!(outcome(&checks, "texts"), Outcome::Skipped(_)));
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM networks WHERE name = 'Нощна проверка'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(left, 0);
}
