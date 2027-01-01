//! End-to-end: real HTTP server, WebSocket workers and dashboard stream.

use coordinator::{Config, State};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    AuditSample, CoordinatorMessage, DashboardEvent, JobStatus, JobSummary, PROTOCOL_VERSION,
    PlatformStats, templates::pi,
};
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message};

/// Starts the coordinator on an ephemeral port and returns its address.
async fn serve(db: PgPool, config: Config) -> String {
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

/// One result decides a unit and there are no honeypots: for tests about scheduling
/// with a single worker, which cannot verify its own results (spec 0004).
fn unverified() -> Config {
    Config {
        redundancy: 1,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        ..Config::default()
    }
}

/// Full verification, but no honeypots: once a job is done, a worker asking for more
/// work may otherwise get a copy of one of its units, which would skew exact counts.
fn without_honeypots() -> Config {
    Config {
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        ..Config::default()
    }
}

fn sim(addr: &str) -> sim_worker::Options {
    sim_worker::Options {
        url: format!("ws://{addr}/ws/worker"),
        exit_when_idle: true,
        ..Default::default()
    }
}

async fn create_pi_job(addr: &str, units: u32, samples: u32, seed: u32) -> JobSummary {
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&sim_worker::pi_job(units, samples, seed))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    res.json().await.unwrap()
}

async fn get_job(addr: &str, id: uuid::Uuid) -> JobSummary {
    reqwest::get(format!("http://{addr}/api/jobs/{id}"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn several_workers_complete_a_job_exactly(db: PgPool) {
    // No client may earn trust and compute alone: one that happens to deliver more than
    // `trust_min_correct` of the 48 results would leave a unit with a single result.
    let config = Config {
        trust_min_correct: u32::MAX,
        ..without_honeypots()
    };
    let addr = serve(db, config).await;
    let (units, samples, seed) = (24, 50_000, 2026);
    let job = create_pi_job(&addr, units, samples, seed).await;
    assert_eq!(job.status, JobStatus::Queued);

    let workers: Vec<_> = (0..3)
        .map(|_| tokio::spawn(sim_worker::run(sim(&addr))))
        .collect();
    let mut accepted = 0;
    for w in workers {
        accepted += w.await.unwrap().unwrap().accepted;
    }
    // Every unit was computed by two different workers whose results agreed.
    assert_eq!(accepted, units * Config::default().redundancy);

    let job = get_job(&addr, job.id).await;
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    let expected: u64 = (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum();
    assert_eq!(result.inside, expected);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn worker_that_disconnects_mid_job_loses_its_unit(db: PgPool) {
    let addr = serve(db, without_honeypots()).await;
    let job = create_pi_job(&addr, 5, 1000, 1).await;
    let (mut dash, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();

    // A raw worker takes a unit and vanishes without answering.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut ws).await;
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Assign { .. }
    ));
    drop(ws);
    // The projector shows the unit going back to the queue.
    loop {
        if let DashboardEvent::WorkerLeft { units_returned, .. } = next_event(&mut dash).await {
            assert_eq!(units_returned, 1);
            break;
        }
    }

    // The remaining workers still finish every unit, including the abandoned one; each
    // unit is verified by two of them.
    let mut stats = sim_worker::Stats::default();
    for _ in 0..50 {
        let s = sim_worker::run(sim(&addr)).await.unwrap();
        stats.accepted += s.accepted;
        if get_job(&addr, job.id).await.status == JobStatus::Done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(stats.accepted, 5 * Config::default().redundancy);
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn protocol_violations_are_rejected(db: PgPool) {
    let addr = serve(db, Config::default()).await;
    seed_job(&addr).await;

    // Work request before hello.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));

    // Unknown message type.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut ws).await;
    ws.send(Message::text(r#"{"type":"run_code","code":"x"}"#))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));

    // Wrong protocol version.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":999,"client_version":"x",
               "device":{"backend":"native","vendor":"x","architecture":"x"}})
        .to_string(),
    ))
    .await
    .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));

    // Hoarding: one more request while holding the maximum number of leases.
    create_pi_job(&addr, 20, 100, 1).await;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut ws).await;
    for _ in 0..Config::default().max_leases_per_worker {
        ws.send(Message::text(r#"{"type":"request_work"}"#))
            .await
            .unwrap();
        assert!(matches!(
            next(&mut ws).await,
            CoordinatorMessage::Assign { .. }
        ));
    }
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));
}

/// Far larger than what a connection reads at once, and two at a time: each arrives whole.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn large_messages_arrive_whole(db: PgPool) {
    let addr = serve(db, unverified()).await;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    let padded = |message: &str| Message::text(format!("{}{message}", " ".repeat(3 << 20)));
    let greeting = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
        "device":{"backend":"native","vendor":"x","architecture":"x"}});
    ws.feed(padded(&greeting.to_string())).await.unwrap();
    ws.feed(padded("not JSON")).await.unwrap();
    ws.flush().await.unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Welcome { .. }
    ));
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control { .. }
    ));
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn idle_connections_are_closed(db: PgPool) {
    let config = Config {
        idle_timeout: Duration::from_millis(200),
        ..Config::default()
    };
    let addr = serve(db, config).await;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut ws).await;
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Error { .. }
    ));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn pings_do_not_keep_a_silent_worker_connected(db: PgPool) {
    let config = Config {
        idle_timeout: Duration::from_millis(300),
        ..Config::default()
    };
    let addr = serve(db, config).await;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut ws).await;
    // Only WebSocket pings, as a proxy might send for a worker that is gone.
    let started = std::time::Instant::now();
    let closing = loop {
        ws.send(Message::Ping(Vec::new().into())).await.unwrap();
        match tokio::time::timeout(Duration::from_millis(50), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => break t,
            Ok(Some(Ok(_))) | Err(_) => {}
            other => panic!("connection ended without a message: {other:?}"),
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "still connected"
        );
    };
    let msg: CoordinatorMessage = serde_json::from_str(&closing).unwrap();
    assert!(matches!(msg, CoordinatorMessage::Error { .. }), "{msg:?}");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_organiser_can_stop_a_job(db: PgPool) {
    let config = Config {
        submit_token: Some("pw".into()),
        ..unverified()
    };
    let addr = serve(db, config).await;
    let client = reqwest::Client::new();
    let job: JobSummary = client
        .post(format!("http://{addr}/api/jobs"))
        .header("authorization", "Bearer pw")
        .json(&sim_worker::pi_job(50, 1000, 3))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cancel = |auth: &'static str| {
        client
            .post(format!("http://{addr}/api/jobs/{}/cancel", job.id))
            .header("authorization", auth)
            .send()
    };
    assert_eq!(cancel("Bearer guess").await.unwrap().status(), 401);

    let res = cancel("Bearer pw").await.unwrap();
    assert_eq!(res.status(), 200);
    let stopped: JobSummary = res.json().await.unwrap();
    assert_eq!(stopped.status, JobStatus::Failed);
    assert_eq!(stopped.error.as_deref(), Some(coordinator::db::CANCELLED));

    // None of its units are handed out any more.
    let stats = sim_worker::run(sim(&addr)).await.unwrap();
    assert_eq!(stats.completed, 0);
    // Stopping it again changes nothing; an unknown job is not found.
    assert_eq!(cancel("Bearer pw").await.unwrap().status(), 200);
    let missing = client
        .post(format!(
            "http://{addr}/api/jobs/{}/cancel",
            uuid::Uuid::now_v7()
        ))
        .header("authorization", "Bearer pw")
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn rest_api_validates_input(db: PgPool) {
    let addr = serve(db, Config::default()).await;
    let client = reqwest::Client::new();
    let post = |body: serde_json::Value| {
        client
            .post(format!("http://{addr}/api/jobs"))
            .json(&body)
            .send()
    };
    assert_eq!(
        post(json!({"template":"miner","params":{}}))
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        post(json!({"template":"pi","params":{"units":0,"samples_per_unit":1,"seed":0}}))
            .await
            .unwrap()
            .status(),
        400
    );
    let missing = reqwest::get(format!("http://{addr}/api/jobs/{}", uuid::Uuid::now_v7()))
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    let health = reqwest::get(format!("http://{addr}/healthz"))
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn submitting_needs_the_password_when_set(db: PgPool) {
    let config = Config {
        submit_token: Some("correct horse".into()),
        ..Config::default()
    };
    let addr = serve(db, config).await;
    let client = reqwest::Client::new();
    let post = |auth: Option<&str>| {
        let mut req = client
            .post(format!("http://{addr}/api/jobs"))
            .json(&sim_worker::pi_job(4, 1024, 1));
        if let Some(auth) = auth {
            req = req.header("authorization", auth);
        }
        req.send()
    };
    for wrong in [
        None,
        Some("Bearer wrong"),
        Some("correct horse"),
        Some("Bearer "),
    ] {
        let res = post(wrong).await.unwrap();
        assert_eq!(res.status(), 401, "{wrong:?}");
        let body: protocol::ApiError = res.json().await.unwrap();
        assert!(!body.error.is_empty());
    }
    assert_eq!(
        post(Some("Bearer correct horse")).await.unwrap().status(),
        201
    );
    // Reading stays open: the render page and dashboard are public.
    let jobs = reqwest::get(format!("http://{addr}/api/jobs"))
        .await
        .unwrap();
    assert_eq!(jobs.status(), 200);
    let jobs: Vec<JobSummary> = jobs.json().await.unwrap();
    assert_eq!(jobs.len(), 1);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn dashboard_streams_live_events(db: PgPool) {
    let addr = serve(db, unverified()).await;
    let (mut dash, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    assert!(matches!(
        next_event(&mut dash).await,
        DashboardEvent::Snapshot { workers, jobs } if workers.is_empty() && jobs.is_empty()
    ));

    let job = create_pi_job(&addr, 2, 1000, 5).await;
    assert!(matches!(
        next_event(&mut dash).await,
        DashboardEvent::JobUpdated { job: j } if j.id == job.id && j.status == JobStatus::Queued
    ));

    sim_worker::run(sim(&addr)).await.unwrap();

    let mut saw = (false, false, 0, false, false);
    while !saw.4 {
        match next_event(&mut dash).await {
            DashboardEvent::WorkerJoined { .. } => saw.0 = true,
            DashboardEvent::JobUpdated { job: j } if j.status == JobStatus::Running => saw.1 = true,
            DashboardEvent::UnitsCompleted {
                units,
                jobs,
                workers,
            } => {
                saw.2 += units;
                assert!(
                    jobs.iter()
                        .all(|j| j.job_id == job.id && j.units_total == 2)
                );
                assert_eq!(workers.iter().map(|w| w.units).sum::<u32>(), units);
            }
            DashboardEvent::JobUpdated { job: j } if j.status == JobStatus::Done => saw.3 = true,
            DashboardEvent::WorkerLeft { units_returned, .. } => {
                // It finished everything it held.
                assert_eq!(units_returned, 0);
                saw.4 = true;
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(saw, (true, true, 2, true, true));
}

/// A device that computes many units at once (spec 0022: a native agent on many cores)
/// says so in `hello` and may hold half as many again; one that says nothing keeps the
/// default, and neither may take more than `welcome` said.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_device_on_many_cores_may_hold_more_units(db: PgPool) {
    let addr = serve(db.clone(), unverified()).await;
    let job = create_pi_job(&addr, 60, 100, 7).await;
    let connect = async |parallel: Option<u32>| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        let mut hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,
            "client_version":"test","device":{"backend":"native","vendor":"x","architecture":"x"}});
        if let Some(p) = parallel {
            hello["parallel"] = json!(p);
        }
        ws.send(Message::text(hello.to_string())).await.unwrap();
        let CoordinatorMessage::Welcome { max_leases, .. } = next(&mut ws).await else {
            panic!("expected welcome");
        };
        assert!(matches!(
            next(&mut ws).await,
            CoordinatorMessage::Control { .. }
        ));
        (ws, max_leases)
    };
    let fill = async |ws: &mut Ws, n: u32| {
        for _ in 0..n {
            ws.send(Message::text(r#"{"type":"request_work"}"#))
                .await
                .unwrap();
            assert!(matches!(next(ws).await, CoordinatorMessage::Assign { .. }));
        }
        ws.send(Message::text(r#"{"type":"request_work"}"#))
            .await
            .unwrap();
        assert!(matches!(next(ws).await, CoordinatorMessage::Error { .. }));
    };

    let (mut plain, limit) = connect(None).await;
    assert_eq!(limit, Some(8));
    fill(&mut plain, 8).await;
    let (mut many, limit) = connect(Some(16)).await;
    assert_eq!(limit, Some(24));
    fill(&mut many, 24).await;
    let (mut claims_more, limit) = connect(Some(10_000)).await;
    assert_eq!(limit, Some(protocol::MAX_LEASES_CEILING));
    let _ = claims_more.close(None).await;
    drop((plain, many));

    // A worker on 16 cores fills them and keeps the rest of its allowance fetched ahead:
    // 24 units held at once, through the welcome's top-up.
    let mut opts = sim(&addr);
    opts.parallel = 16;
    opts.in_flight = 24;
    opts.delay = Duration::from_millis(1500);
    opts.max_units = Some(24);
    let worker = tokio::spawn(sim_worker::run(opts));
    let mut most = 0i64;
    for _ in 0..40 {
        let (held,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM leases l JOIN units u ON u.id = l.unit_id
              WHERE u.job_id = $1 AND l.completed_at IS NULL AND l.released_at IS NULL",
        )
        .bind(job.id)
        .fetch_one(&db)
        .await
        .unwrap();
        most = most.max(held);
        if most >= 24 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(most, 24, "units held at once by the 16-core worker");
    // It stops asking at 24 completed but finishes the units it holds, without ever
    // being refused for asking too many.
    let stats = worker.await.unwrap().unwrap();
    assert!((24..=47).contains(&stats.completed), "{}", stats.completed);
}

/// The native agent's update directory (spec 0022, step 7): its files as they are, nothing
/// outside it, and nothing at all when the coordinator has none.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_agent_update_directory_is_served_as_is(db: PgPool) {
    let root = std::env::temp_dir().join(format!("swarm-updates-{}", uuid::Uuid::new_v4()));
    let dir = root.join("updates");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(root.join("secret"), b"outside").unwrap();
    let binary: Vec<u8> = (0..=255u8).cycle().take(300_000).collect();
    std::fs::write(dir.join("manifest.json"), br#"{"version":"0.2.0"}"#).unwrap();
    std::fs::write(dir.join("swarm-agent-0.2.0-linux-x86_64"), &binary).unwrap();
    let addr = serve(
        db.clone(),
        Config {
            agent_updates: Some(dir.clone()),
            ..Config::default()
        },
    )
    .await;
    let get = async |path: &str| reqwest::get(format!("http://{addr}{path}")).await.unwrap();

    let res = get("/agent/update/manifest.json").await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.bytes().await.unwrap().as_ref(),
        br#"{"version":"0.2.0"}"#
    );
    let res = get("/agent/update/swarm-agent-0.2.0-linux-x86_64").await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.bytes().await.unwrap().as_ref(), binary.as_slice());
    for outside in [
        "/agent/update/../secret",
        "/agent/update/%2e%2e/secret",
        "/agent/update/missing",
    ] {
        let res = get(outside).await;
        assert_eq!(res.status(), 404, "{outside}");
        assert!(!res.text().await.unwrap().contains("outside"), "{outside}");
    }
    assert_eq!(get("/agent/update/").await.status(), 404, "no listing");

    let without = serve(db, Config::default()).await;
    let res = reqwest::get(format!("http://{without}/agent/update/manifest.json"))
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    std::fs::remove_dir_all(root).unwrap();
}

/// The installer for a computer room (spec 0051): one file, under a name that holds a
/// network's code, and nothing under any other name.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_lab_installer_is_one_file_under_each_networks_name(db: PgPool) {
    let dir = std::env::temp_dir().join(format!("swarm-lab-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = Config {
        agent_updates: Some(dir.clone()),
        ..Config::default()
    };
    let addr = serve(db, config).await;
    let get = async |path: &str| reqwest::get(format!("http://{addr}{path}")).await.unwrap();
    let manifest = |path: &str| {
        let lab = json!([{"name": "swarm-lab.msi", "path": path, "size": 9, "sha256": "ab"}]);
        let m = json!({"version": "0.2.0", "platforms": {"windows-lab": lab}});
        std::fs::write(dir.join("manifest.json"), m.to_string()).unwrap();
    };

    // No release with one yet.
    assert_eq!(get("/api/lab-installer").await.status(), 404);
    assert_eq!(
        get("/api/lab-installer/Royak-7kq2m9xwpa.msi")
            .await
            .status(),
        404
    );

    std::fs::write(dir.join("swarm-lab-0.2.0.msi"), b"installer").unwrap();
    manifest("swarm-lab-0.2.0.msi");
    let info: serde_json::Value = get("/api/lab-installer").await.json().await.unwrap();
    assert_eq!(info, json!({"version": "0.2.0", "size": 9, "sha256": "ab"}));
    for code in ["7kq2m9xwpa", "abcdefghjk"] {
        let res = get(&format!("/api/lab-installer/Royak-{code}.msi")).await;
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["content-type"], "application/x-msi");
        assert_eq!(
            res.headers()["content-disposition"],
            format!("attachment; filename=\"Royak-{code}.msi\"")
        );
        assert_eq!(res.bytes().await.unwrap().as_ref(), b"installer");
    }
    for other in [
        "manifest.json",
        "Royak.msi",
        "Royak-7kq2m9xwpa.exe",
        "Other-7kq2m9xwpa.msi",
        "Royak-7kq2m9xwpa%20(1).msi",
        "Royak-7kq2m9xwpa%22.msi",
    ] {
        let res = get(&format!("/api/lab-installer/{other}")).await;
        assert_eq!(res.status(), 404, "{other}");
    }
    // A manifest cannot point outside its directory.
    manifest("../secret.msi");
    assert_eq!(get("/api/lab-installer").await.status(), 404);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Device keys (spec 0023, L4): a device proves its key on each connection, with a nonce
/// of that connection and the host it came to; ids bound to a key, or derived from one,
/// need it.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn devices_prove_their_keys(db: PgPool) {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use worker_core::DeviceKey;
    let addr = serve(db.clone(), unverified()).await;
    create_pi_job(&addr, 4, 100, 3).await;
    let b64 = |b: &[u8]| URL_SAFE_NO_PAD.encode(b);

    // A keyed worker computes as any other; its id is its key's.
    let key = std::sync::Arc::new(DeviceKey::generate().unwrap().0);
    let mut opts = sim(&addr);
    opts.device_key = Some(key.clone());
    let stats = sim_worker::run(opts).await.unwrap();
    assert!(stats.completed >= 4);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT public_key FROM clients WHERE id = $1")
        .bind(key.device_id())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored, key.public_key());

    // Hello with a key and an optional id; returns the socket and the challenge's nonce.
    let hello = async |key: &DeviceKey, id: Option<uuid::Uuid>| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        let mut msg = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,
            "client_version":"test","device":{"backend":"native","vendor":"x","architecture":"x"},
            "key": b64(key.public_key())});
        if let Some(id) = id {
            msg["client_id"] = json!(id);
        }
        ws.send(Message::text(msg.to_string())).await.unwrap();
        let CoordinatorMessage::Challenge { nonce } = next(&mut ws).await else {
            panic!("expected a challenge");
        };
        (ws, nonce)
    };
    let prove = async |ws: &mut Ws, signature: Vec<u8>| {
        ws.send(Message::text(
            json!({"type":"proof","signature": b64(&signature)}).to_string(),
        ))
        .await
        .unwrap();
        next(ws).await
    };
    let welcomed = |m: &CoordinatorMessage| matches!(m, CoordinatorMessage::Welcome { .. });
    let refused = |m: &CoordinatorMessage, why: &str| matches!(m, CoordinatorMessage::Error { message } if message.contains(why));
    let signed = |key: &DeviceKey, host: &str, nonce: &str| {
        key.sign(&protocol::device_proof_message(host, nonce))
            .unwrap()
    };

    // The right proof.
    let (mut ws, nonce) = hello(&key, None).await;
    assert!(welcomed(&prove(&mut ws, signed(&key, &addr, &nonce)).await));
    // A proof for another host: what a fake coordinator relaying the challenge would get.
    let (mut ws, nonce) = hello(&key, None).await;
    let m = prove(&mut ws, signed(&key, "fake.example", &nonce)).await;
    assert!(refused(&m, "does not check out"), "{m:?}");
    // A proof from another connection.
    let (_first, old_nonce) = hello(&key, None).await;
    let (mut ws, _) = hello(&key, None).await;
    let m = prove(&mut ws, signed(&key, &addr, &old_nonce)).await;
    assert!(refused(&m, "does not check out"), "{m:?}");
    // Not a signature, and work asked for instead of a proof.
    let (mut ws, _) = hello(&key, None).await;
    assert!(refused(
        &prove(&mut ws, vec![0; 64]).await,
        "does not check out"
    ));
    let (mut ws, _) = hello(&key, None).await;
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(refused(&next(&mut ws).await, "expected proof"));

    // Someone else's key-derived id, with one's own key.
    let stranger = DeviceKey::generate().unwrap().0;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
               "device":{"backend":"native","vendor":"x","architecture":"x"},
               "client_id": key.device_id(), "key": b64(stranger.public_key())})
        .to_string(),
    ))
    .await
    .unwrap();
    assert!(refused(&next(&mut ws).await, "another key"));

    // Without a key: refused for a key-derived id.
    let keyless = async |id: uuid::Uuid| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        ws.send(Message::text(
            json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
                   "device":{"backend":"native","vendor":"x","architecture":"x"},
                   "client_id": id})
            .to_string(),
        ))
        .await
        .unwrap();
        next(&mut ws).await
    };
    assert!(refused(&keyless(key.device_id()).await, "with its key"));

    // An id from before keys: still fine without a key until a key claims it; then that
    // key alone may use it.
    let earlier = uuid::Uuid::new_v4();
    assert!(welcomed(&keyless(earlier).await));
    let (mut ws, nonce) = hello(&key, Some(earlier)).await;
    assert!(welcomed(&prove(&mut ws, signed(&key, &addr, &nonce)).await));
    assert!(refused(&keyless(earlier).await, "with its key"));
    let (mut ws, nonce) = hello(&stranger, Some(earlier)).await;
    let m = prove(&mut ws, signed(&stranger, &addr, &nonce)).await;
    assert!(refused(&m, "another key"), "{m:?}");
    let (mut ws, nonce) = hello(&key, Some(earlier)).await;
    assert!(welcomed(&prove(&mut ws, signed(&key, &addr, &nonce)).await));
}

/// Behind a proxy that passes its upstream's address as `Host` (the host's Caddy), a
/// device's proof names the public host: accepted when it is one of the coordinator's
/// own, refused for any other (spec 0023, L4).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn key_proofs_may_name_the_public_host(db: PgPool) {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let addr = serve(
        db,
        Config {
            public_hosts: vec!["swarm.example".into()],
            ..unverified()
        },
    )
    .await;
    let key = worker_core::DeviceKey::generate().unwrap().0;
    let attempt = async |host: &str| {
        let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
            .await
            .unwrap();
        ws.send(Message::text(
            json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
                   "device":{"backend":"native","vendor":"x","architecture":"x"},
                   "key": URL_SAFE_NO_PAD.encode(key.public_key())})
            .to_string(),
        ))
        .await
        .unwrap();
        let CoordinatorMessage::Challenge { nonce } = next(&mut ws).await else {
            panic!("expected a challenge");
        };
        let sig = key
            .sign(&protocol::device_proof_message(host, &nonce))
            .unwrap();
        ws.send(Message::text(
            json!({"type":"proof","signature": URL_SAFE_NO_PAD.encode(sig)}).to_string(),
        ))
        .await
        .unwrap();
        next(&mut ws).await
    };
    assert!(matches!(
        attempt("Swarm.Example:443").await,
        CoordinatorMessage::Welcome { .. }
    ));
    assert!(matches!(
        attempt(&addr).await,
        CoordinatorMessage::Welcome { .. }
    ));
    assert!(matches!(
        attempt("evil.example").await,
        CoordinatorMessage::Error { .. }
    ));
}

/// A sequence search through the whole system (spec 0024): split, computed by two
/// simulated devices that must agree exactly, aggregated, and one hit aligned on request.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_sequence_search_runs_on_the_swarm(db: PgPool) {
    use protocol::templates::sw::{Alignment, JobResult};
    let addr = serve(db, without_honeypots()).await;
    let mut state = 11u32;
    let mut dna = |n: usize| -> String {
        (0..n)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                b"ACGT"[state as usize % 4] as char
            })
            .collect()
    };
    let gene = dna(800);
    let mut fasta = String::new();
    for k in 0..300 {
        let seq = if k == 123 {
            format!("{}{}{}", dna(100), &gene[100..700], dna(100))
        } else {
            dna(200 + (k * 53) % 3000)
        };
        fasta.push_str(&format!(">seq{k} test sequence\n{seq}\n"));
    }
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&json!({"template": "sw", "params": {
            "alphabet": "dna", "database": fasta, "top": 5,
            "queries": [{"name": "gene", "sequence": gene}, {"name": "other", "sequence": dna(5000)}],
        }}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let job: JobSummary = res.json().await.unwrap();
    assert!(job.units_total >= 2, "{} units", job.units_total);
    // The job keeps the database's hash, not the database.
    assert_eq!(job.params["database"].as_str().unwrap().len(), 64);
    assert_eq!(job.params["sequences"], 300);

    let workers: Vec<_> = (0..2)
        .map(|_| tokio::spawn(sim_worker::run(sim(&addr))))
        .collect();
    for w in workers {
        w.await.unwrap().unwrap();
    }
    let done = get_job(&addr, job.id).await;
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    let result: JobResult = serde_json::from_value(done.result.unwrap()).unwrap();
    let best = &result.queries[0].hits[0];
    assert_eq!(
        (best.target, best.name.as_str()),
        (123, "seq123 test sequence")
    );
    assert_eq!(best.score, 600 * 2, "600 identical letters at +2");
    assert_eq!(result.queries[1].hits.len(), 5);

    let al: Alignment = reqwest::get(format!(
        "http://{addr}/api/networks/{}/jobs/{}/alignment?query=0&hit=0",
        coordinator::auth::PUBLIC_NETWORK,
        job.id
    ))
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(al.score, 1200);
    assert!(al.query_start <= 101 && al.query_end >= 700, "{al:?}");
    assert!(al.identities >= 600);
    let missing = reqwest::get(format!(
        "http://{addr}/api/networks/{}/jobs/{}/alignment?query=0&hit=9",
        coordinator::auth::PUBLIC_NETWORK,
        job.id
    ))
    .await
    .unwrap();
    assert_eq!(missing.status(), 404);
}

/// Python tests on the swarm (spec 0025): checked by devices with the sandbox only, two
/// of them agreeing; a device without it gets none; a checker claiming passes it did not
/// see loses to the honest ones. Needs CPython for WASI (`SWARM_PYTHON_WASI`); skipped
/// without it unless `SWARM_REQUIRE_SANDBOX=1`.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn python_tests_are_checked_by_two_sandboxes(db: PgPool) {
    use protocol::templates::pytest::JobResult;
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
    let addr = serve(db.clone(), without_honeypots()).await;
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&json!({"template": "pytest", "params": {"tasks": [
            {"id": "add", "solution": "def add(a, b):\n    return a + b\n",
             "tests": "def test_one():\n    assert add(1, 2) == 3\n\ndef test_neg():\n    assert add(-1, -1) == -2\n"},
            {"id": "off-by-one", "solution": "def last(xs):\n    return xs[len(xs)]\n",
             "tests": "def test_last():\n    assert last([1, 2, 3]) == 3\n"},
            {"id": "broken", "solution": "def f(:\n",
             "tests": "def test_f():\n    assert f() == 1\n"},
        ]}}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let job: JobSummary = res.json().await.unwrap();

    // A device without the sandbox: nothing for it.
    let stats = sim_worker::run(sim(&addr)).await.unwrap();
    assert_eq!(
        stats.completed, 0,
        "a device without the sandbox got a unit"
    );

    // Two honest checkers and one that claims everything passes.
    let with_python = |cheat| {
        let mut o = sim(&addr);
        o.python = Some(python.clone());
        o.cheat = cheat;
        o
    };
    let workers = [
        sim_worker::Cheat::Honest,
        sim_worker::Cheat::Constant { rate: 1.0 },
        sim_worker::Cheat::Honest,
    ]
    .map(|c| tokio::spawn(sim_worker::run(with_python(c))));
    for (i, w) in workers.into_iter().enumerate() {
        match w.await.unwrap() {
            Ok(_) => {}
            // The cheater may still be connected when it is outvoted.
            Err(e) if i == 1 && e.to_string().contains("blocked") => {}
            Err(e) => panic!("worker {i}: {e:#}"),
        }
    }
    // A disagreement asks one more device; a simulated one leaves as soon as it finds
    // nothing to do, possibly before the tie-break exists, so honest ones keep coming.
    let mut done = get_job(&addr, job.id).await;
    for _ in 0..5 {
        if done.status != JobStatus::Running {
            break;
        }
        sim_worker::run(with_python(sim_worker::Cheat::Honest))
            .await
            .unwrap();
        done = get_job(&addr, job.id).await;
    }
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    let r: JobResult = serde_json::from_value(done.result.unwrap()).unwrap();
    assert_eq!(r.solved, 1);
    let by_id = |id: &str| r.tasks.iter().find(|t| t.id == id).unwrap();
    assert!(by_id("add").solved);
    assert_eq!((by_id("add").passed, by_id("add").total), (2, 2));
    let off = by_id("off-by-one");
    assert!(!off.solved);
    assert_eq!(off.results[0].outcome, "error");
    assert!(off.results[0].message.contains("IndexError"), "{off:?}");
    let broken = by_id("broken");
    assert_eq!(broken.results[0].name, "(loading)");
    assert!(
        broken.results[0].message.contains("SyntaxError"),
        "{broken:?}"
    );
}

/// Code written by a model, then checked (spec 0025): a device holding the model writes
/// each task once (no quorum: writes differ between GPUs); the finished job creates a
/// `pytest` job that two sandboxes run with the hidden tests too. A solution that passes
/// only the visible tests is not solved. Needs CPython for WASI like the test above.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn written_code_is_checked_with_the_hidden_tests(db: PgPool) {
    use protocol::templates::code;
    use protocol::templates::pytest::{JobResult as Checked, Outcome as TestOutcome};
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
    let catalog: code::Catalog =
        serde_json::from_str(include_str!("../../../templates/code/catalog.json")).unwrap();
    let model = catalog.models[0].id.clone();
    let addr = serve(db.clone(), without_honeypots()).await;
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(
            &json!({"template": "code", "params": {"model": model, "tasks": [
                {"id": "add", "statement": "Write add(a, b) that returns a + b.",
                 "visible": "def test_small():\n    assert add(1, 2) == 3\n",
                 "hidden": "def test_big():\n    assert add(10**20, 1) == 10**20 + 1\n"},
                {"id": "abs", "statement": "Write absolute(x) that returns |x|.",
                 "visible": "def test_positive():\n    assert absolute(3) == 3\n",
                 "hidden": "def test_negative():\n    assert absolute(-3) == 3\n"},
            ]}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let job: JobSummary = res.json().await.unwrap();
    assert_eq!(job.quorum, 1, "writes are not compared");

    // The writer: right for `add`, and for `abs` only what the visible test checks.
    let writer = sim_worker::Writer(std::sync::Arc::new(|p: &code::UnitParams| {
        assert!(!p.visible.contains("test_big") && !p.visible.contains("test_negative"));
        let solution = match p.id.as_str() {
            "add" => "def add(a, b):\n    return a + b\n",
            _ => "def absolute(x):\n    return x\n",
        };
        code::UnitOutput {
            solution: solution.into(),
            rounds: 1,
            visible: vec![TestOutcome {
                name: "test_visible".into(),
                outcome: "pass".into(),
                message: String::new(),
            }],
            tokens: 50,
        }
    }));
    let mut w = sim(&addr);
    w.writer = Some((model.clone(), writer));
    sim_worker::run(w).await.unwrap();
    let written = get_job(&addr, job.id).await;
    assert_eq!(written.status, JobStatus::Done, "{:?}", written.error);
    let written: code::JobResult = serde_json::from_value(written.result.unwrap()).unwrap();
    let check = written.check_job.expect("the checks were created");

    // Two sandboxes check, with the hidden tests.
    let checkers = [0, 1].map(|_| {
        let mut o = sim(&addr);
        o.python = Some(python.clone());
        tokio::spawn(sim_worker::run(o))
    });
    for c in checkers {
        c.await.unwrap().unwrap();
    }
    let checked = get_job(&addr, check).await;
    assert_eq!(checked.template, "pytest");
    assert_eq!(checked.status, JobStatus::Done, "{:?}", checked.error);
    let r: Checked = serde_json::from_value(checked.result.unwrap()).unwrap();
    let by_id = |id: &str| r.tasks.iter().find(|t| t.id == id).unwrap();
    assert!(by_id("add").solved);
    assert_eq!((by_id("add").passed, by_id("add").total), (2, 2));
    assert!(!by_id("abs").solved);
    assert_eq!((by_id("abs").passed, by_id("abs").total), (1, 2));
    assert_eq!(r.solved, 1);
}

async fn seed_job(addr: &str) {
    create_pi_job(addr, 3, 100, 0).await;
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn hello(ws: &mut Ws) {
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
               "device":{"backend":"native","vendor":"x","architecture":"x"}})
        .to_string(),
    ))
    .await
    .unwrap();
    assert!(matches!(next(ws).await, CoordinatorMessage::Welcome { .. }));
    // What the network allows this device (spec 0010): the public network, running.
    assert!(matches!(
        next(ws).await,
        CoordinatorMessage::Control {
            control: protocol::DeviceControl::Running,
            max_power: 100
        }
    ));
}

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

async fn next_event(ws: &mut Ws) -> DashboardEvent {
    serde_json::from_str(&next_text(ws).await).unwrap()
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    (info.width, info.height, rgba)
}

async fn image(addr: &str, id: uuid::Uuid) -> reqwest::Response {
    reqwest::get(format!("http://{addr}/api/jobs/{id}/image.png"))
        .await
        .unwrap()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn several_workers_render_an_image(db: PgPool) {
    let addr = serve(db.clone(), Config::default()).await;
    let (width, height, spp, passes, seed) = (40, 24, 2, 2, 9);
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&sim_worker::pt_job(width, height, 16, spp, passes, seed))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let job: JobSummary = res.json().await.unwrap();

    // Viewing the image before any work starts the live accumulator: nothing rendered.
    let before = image(&addr, job.id).await;
    assert_eq!(before.status(), 200);
    assert_eq!(before.headers()["content-type"], "image/png");
    let (w, h, rgba) = decode_png(&before.bytes().await.unwrap());
    assert_eq!((w, h), (width, height));
    assert!(rgba.chunks(4).all(|px| px[3] == 0));

    let workers: Vec<_> = (0..3)
        .map(|_| tokio::spawn(sim_worker::run(sim(&addr))))
        .collect();
    for w in workers {
        w.await.unwrap().unwrap();
    }
    let job = get_job(&addr, job.id).await;
    assert_eq!(job.status, JobStatus::Done);
    let result: protocol::templates::pt::JobResult =
        serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.samples_per_pixel, spp * passes);

    // The live image equals one rendered on a single machine (up to 8-bit rounding,
    // since passes add their sums separately).
    let live = image(&addr, job.id).await.bytes().await.unwrap();
    let (_, _, rgba) = decode_png(&live);
    let mut whole = vec![0.0; (width * height * 3) as usize];
    kernels::pt::render_tile(
        &kernels::pt::TileParams {
            width,
            height,
            x: 0,
            y: 0,
            w: width,
            h: height,
            spp: spp * passes,
            pass: 0,
            seed,
        },
        &mut whole,
    );
    for (px, sums) in rgba.chunks(4).zip(whole.chunks(3)) {
        assert_eq!(px[3], 255);
        for c in 0..3 {
            let mean = sums[c] / (spp * passes) as f32;
            let expected = (mean.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as i32;
            assert!(
                (i32::from(px[c]) - expected).abs() <= 1,
                "{px:?} vs {sums:?}"
            );
        }
    }

    // A coordinator that rebuilds the image from the database gets the same picture.
    let other = serve(db, Config::default()).await;
    assert_eq!(image(&other, job.id).await.bytes().await.unwrap(), live);

    // Only path-tracer jobs have images.
    let pi_job = create_pi_job(&addr, 1, 10, 0).await;
    assert_eq!(image(&addr, pi_job.id).await.status(), 404);
    assert_eq!(image(&addr, uuid::Uuid::now_v7()).await.status(), 404);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_hung_worker_loses_its_unit_to_a_healthy_one(db: PgPool) {
    let config = Config {
        lease_ttl: Duration::from_secs(1),
        max_lease_duration: Duration::from_secs(2),
        reap_interval: Duration::from_millis(200),
        no_work_retry: Duration::from_millis(200),
        ..unverified()
    };
    let addr = serve(db.clone(), config).await;
    let job = create_pi_job(&addr, 1, 1000, 4).await;

    // Takes the only unit, then stays connected and keeps sending heartbeats for it,
    // but never sends a result: a GPU that hung inside a tab, say.
    let (mut hung, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    hello(&mut hung).await;
    hung.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    let CoordinatorMessage::Assign {
        lease_id, params, ..
    } = next(&mut hung).await
    else {
        panic!("expected an assignment");
    };
    let beats = tokio::spawn(async move {
        for _ in 0..20 {
            let beat = json!({"type": "heartbeat", "lease_ids": [lease_id]}).to_string();
            if hung.send(Message::text(beat)).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        hung
    });

    // A healthy worker waits for work; it gets the unit once the lease reaches its
    // maximum lifetime and the reaper returns it to the queue.
    let healthy = sim_worker::run(sim_worker::Options {
        max_units: Some(1),
        exit_when_idle: false,
        ..sim(&addr)
    });
    let stats = tokio::time::timeout(Duration::from_secs(10), healthy)
        .await
        .expect("the unit was never handed to the healthy worker")
        .unwrap();
    assert_eq!(stats.accepted, 1);
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);

    let reason: String = sqlx::query_scalar("SELECT release_reason FROM leases WHERE id = $1")
        .bind(lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(reason, "expired");

    // The hung worker's result, if it ever comes, is not counted.
    let mut hung = beats.await.unwrap();
    let output = sim_worker::compute(pi::ID, pi::VERSION, &params).unwrap();
    hung.send(Message::text(
        json!({"type": "result", "lease_id": lease_id, "output": output, "elapsed_ms": 1})
            .to_string(),
    ))
    .await
    .unwrap();
    let reply = next(&mut hung).await;
    assert!(
        matches!(
            reply,
            CoordinatorMessage::Ack {
                accepted: false,
                ..
            }
        ),
        "unexpected {reply:?}"
    );
}

async fn client_banned(db: &PgPool, client_id: uuid::Uuid) -> bool {
    sqlx::query_scalar("SELECT banned_at IS NOT NULL FROM clients WHERE id = $1")
        .bind(client_id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Runs fresh honest workers (each a new client) until the job is decided.
async fn finish_with_honest_workers(addr: &str, job: uuid::Uuid) -> JobSummary {
    for _ in 0..40 {
        let workers: Vec<_> = (0..3)
            .map(|_| tokio::spawn(sim_worker::run(sim(addr))))
            .collect();
        for w in workers {
            w.await.unwrap().unwrap();
        }
        let j = get_job(addr, job).await;
        if j.status != JobStatus::Running && j.status != JobStatus::Queued {
            return j;
        }
    }
    panic!("job {job} did not finish");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_honest_majority_outvotes_cheaters_and_bans_them(db: PgPool) {
    let addr = serve(db.clone(), Config::default()).await;
    let (units, samples, seed) = (30, 20_000, 77);
    let job = create_pi_job(&addr, units, samples, seed).await;
    // The projector watches: it must see the cheaters caught.
    let (dash, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    tokio::spawn(record_events(dash, seen.clone()));

    // Two workers that always make up their results, alongside honest ones.
    let cheaters: Vec<uuid::Uuid> = (0..2).map(|_| uuid::Uuid::now_v7()).collect();
    let cheating: Vec<_> = cheaters
        .iter()
        .map(|id| {
            tokio::spawn(sim_worker::run(sim_worker::Options {
                client_id: Some(*id),
                cheat: sim_worker::Cheat::Random { rate: 1.0 },
                ..sim(&addr)
            }))
        })
        .collect();
    let job = finish_with_honest_workers(&addr, job.id).await;
    for c in cheating {
        // Blocked mid-session, or done: either way it stops.
        let _ = c.await.unwrap();
    }

    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    let expected: u64 = (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum();
    assert_eq!(result.inside, expected, "a made-up result got through");
    for id in &cheaters {
        assert!(client_banned(&db, *id).await, "cheater {id} was not banned");
    }
    // A banned client cannot reconnect.
    let blocked = sim_worker::run(sim_worker::Options {
        client_id: Some(cheaters[0]),
        ..sim(&addr)
    })
    .await;
    assert!(blocked.unwrap_err().to_string().contains("blocked"));

    // Each cheater appeared on the dashboard as banned, once, with its wrong results,
    // whether it was outvoted while connected or only after it left; and it left.
    // Nobody else was banned.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let seen = seen.lock().unwrap().clone();
    let banned: Vec<uuid::Uuid> = seen
        .iter()
        .filter_map(|e| match e {
            DashboardEvent::WorkerBanned {
                worker,
                wrong_results,
                ..
            } => {
                assert!(*wrong_results >= 1);
                Some(worker.id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(banned.len(), cheaters.len(), "{banned:?}");
    assert_eq!(
        banned
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        banned.len()
    );
    for worker in &banned {
        assert!(seen.iter().any(
            |e| matches!(e, DashboardEvent::WorkerLeft { worker_id, .. } if worker_id == worker)
        ));
    }
}

/// Keeps every dashboard event in `seen`.
async fn record_events(mut dash: Ws, seen: std::sync::Arc<std::sync::Mutex<Vec<DashboardEvent>>>) {
    while let Some(Ok(frame)) = dash.next().await {
        if let Message::Text(t) = frame {
            seen.lock().unwrap().push(serde_json::from_str(&t).unwrap());
        }
    }
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn colluders_are_caught_by_honeypots_and_their_work_redone(db: PgPool) {
    // One coordinator without honeypots, one where every request from an untrusted
    // client is a honeypot; both serve the same database.
    let plain = serve(
        db.clone(),
        Config {
            honeypot_rate: 0.0,
            new_client_honeypot_rate: 0.0,
            ..Config::default()
        },
    )
    .await;
    let traps = serve(
        db.clone(),
        Config {
            honeypot_rate: 1.0,
            new_client_honeypot_rate: 1.0,
            ..Config::default()
        },
    )
    .await;

    // A finished, verified job provides the known answers.
    let seeded = create_pi_job(&plain, 6, 5_000, 1).await;
    assert_eq!(
        finish_with_honest_workers(&plain, seeded.id).await.status,
        JobStatus::Done
    );

    // Two colluders return the same wrong answer, so they agree with each other and get
    // units of the next job accepted.
    let (units, samples, seed) = (10, 5_000, 2);
    let job = create_pi_job(&plain, units, samples, seed).await;
    let colluders: Vec<uuid::Uuid> = (0..2).map(|_| uuid::Uuid::now_v7()).collect();
    let collude = |addr: String, client: uuid::Uuid, max_units: u32| {
        tokio::spawn(async move {
            sim_worker::run(sim_worker::Options {
                client_id: Some(client),
                cheat: sim_worker::Cheat::Constant { rate: 1.0 },
                max_units: Some(max_units),
                ..sim(&addr)
            })
            .await
        })
    };
    let first: Vec<_> = colluders
        .iter()
        .map(|c| collude(plain.clone(), *c, 4))
        .collect();
    for c in first {
        c.await.unwrap().unwrap();
    }
    let fooled = get_job(&plain, job.id).await.units_done;
    assert!(
        fooled > 0,
        "the colluders should have fooled the vote on some units"
    );

    // Through the second coordinator they only get honeypots, fail them, and are banned.
    let second: Vec<_> = colluders
        .iter()
        .map(|c| collude(traps.clone(), *c, 30))
        .collect();
    for c in second {
        let _ = c.await.unwrap();
    }
    for id in &colluders {
        assert!(
            client_banned(&db, *id).await,
            "colluder {id} was not banned"
        );
    }
    // What they decided is back in the queue...
    assert!(get_job(&plain, job.id).await.units_done < fooled);

    // ...and honest workers finish the job exactly.
    let job = finish_with_honest_workers(&plain, job.id).await;
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    let expected: u64 = (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum();
    assert_eq!(result.inside, expected, "a colluders' result survived");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_largest_tiles_can_be_delivered(db: PgPool) {
    // One 128 × 128 tile: its result is about 262 KiB on the wire.
    let addr = serve(db, unverified()).await;
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&sim_worker::pt_job(128, 128, 128, 1, 1, 3))
        .send()
        .await
        .unwrap();
    let job: JobSummary = res.json().await.unwrap();
    let stats = sim_worker::run(sim(&addr)).await.unwrap();
    assert_eq!(stats.accepted, 1);
    let job = get_job(&addr, job.id).await;
    assert_eq!(job.status, JobStatus::Done, "{:?}", job.error);
}

/// Like [`serve`], with the coordinator's own address known, so the chaos panel can add
/// cheaters that connect to it (spec 0008).
async fn serve_with_self_url(db: PgPool, config: Config) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let state = State::new(
        db,
        Config {
            self_url: Some(format!("ws://{addr}/ws/worker")),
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

/// A raw worker connection after its hello, and its worker id.
async fn joined_worker(addr: &str) -> (Ws, uuid::Uuid) {
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
               "device":{"backend":"native","vendor":"x","architecture":"x"}})
        .to_string(),
    ))
    .await
    .unwrap();
    let worker_id = match next(&mut ws).await {
        CoordinatorMessage::Welcome { worker_id, .. } => worker_id,
        other => panic!("expected welcome, got {other:?}"),
    };
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control { .. }
    ));
    (ws, worker_id)
}

async fn chaos(addr: &str, path: &str, auth: Option<&str>) -> reqwest::Response {
    let mut req = reqwest::Client::new().post(format!("http://{addr}/api/chaos/{path}"));
    if let Some(auth) = auth {
        req = req.header("authorization", format!("Bearer {auth}"));
    }
    req.send().await.unwrap()
}

/// Whether the connection ends within `within`, by close frame or by dropping.
async fn ends_within(ws: &mut Ws, within: Duration) -> bool {
    tokio::time::timeout(within, async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .is_ok()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_chaos_panel_switches_a_device_off(db: PgPool) {
    let config = Config {
        submit_token: Some("pw".into()),
        ..unverified()
    };
    let addr = serve(db, config).await;
    let (mut dash, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    assert!(matches!(
        next_event(&mut dash).await,
        DashboardEvent::Snapshot { .. }
    ));
    let (mut ws, worker_id) = joined_worker(&addr).await;
    assert!(matches!(
        next_event(&mut dash).await,
        DashboardEvent::WorkerJoined { worker } if worker.id == worker_id
    ));

    let kill = format!("workers/{worker_id}/kill");
    assert_eq!(chaos(&addr, &kill, None).await.status(), 401);
    assert_eq!(chaos(&addr, &kill, Some("wrong")).await.status(), 401);
    let unknown = format!("workers/{}/kill", uuid::Uuid::now_v7());
    assert_eq!(chaos(&addr, &unknown, Some("pw")).await.status(), 404);

    assert_eq!(chaos(&addr, &kill, Some("pw")).await.status(), 204);
    assert!(ends_within(&mut ws, Duration::from_secs(2)).await);
    assert!(matches!(
        next_event(&mut dash).await,
        DashboardEvent::WorkerLeft { worker_id: w, .. } if w == worker_id
    ));
    assert_eq!(chaos(&addr, &kill, Some("pw")).await.status(), 404);

    // Without its own address this coordinator cannot add cheaters.
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/chaos/cheaters"))
        .header("authorization", "Bearer pw")
        .json(&json!({"count": 1, "collude": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_device_cut_off_is_noticed_by_its_silence_and_its_unit_goes_elsewhere(db: PgPool) {
    let config = Config {
        idle_timeout: Duration::from_millis(600),
        ..unverified()
    };
    let addr = serve(db, config).await;
    let job = create_pi_job(&addr, 1, 1000, 3).await;
    let (mut ws, worker_id) = joined_worker(&addr).await;
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Assign { .. }
    ));

    let cut = format!("workers/{worker_id}/cut");
    assert_eq!(chaos(&addr, &cut, None).await.status(), 204);
    // The device still talks, but nothing gets through any more.
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), ws.next())
            .await
            .is_err(),
        "a cut-off device got an answer"
    );
    // Once silent for the idle timeout the session ends and the unit is free again.
    assert!(ends_within(&mut ws, Duration::from_secs(3)).await);
    sim_worker::run(sim(&addr)).await.unwrap();
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn cheaters_from_the_chaos_panel_are_caught(db: PgPool) {
    let config = Config {
        no_work_retry: Duration::from_millis(100),
        ..Config::default()
    };
    let addr = serve_with_self_url(db, config).await;
    // A finished, verified job provides known answers, as earlier jobs do on a server.
    let seeded = create_pi_job(&addr, 6, 5_000, 1).await;
    finish_with_honest_workers(&addr, seeded.id).await;
    let (units, samples, seed) = (20, 20_000, 88);
    let job = create_pi_job(&addr, units, samples, seed).await;
    let (dash, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    tokio::spawn(record_events(dash, seen.clone()));

    let add = |body: serde_json::Value| {
        reqwest::Client::new()
            .post(format!("http://{addr}/api/chaos/cheaters"))
            .json(&body)
            .send()
    };
    for count in [0, 4] {
        let res = add(json!({"count": count, "collude": false}))
            .await
            .unwrap();
        assert_eq!(res.status(), 400, "count {count}");
    }
    assert_eq!(
        add(json!({"count": 2, "collude": true}))
            .await
            .unwrap()
            .status(),
        202
    );
    finish_with_honest_workers(&addr, job.id).await;

    // Colluders agree with each other, so they may get a unit or two accepted; they do
    // not agree with known answers, which catches both.
    let banned = || {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, DashboardEvent::WorkerBanned { .. }))
            .count()
    };
    let started = std::time::Instant::now();
    while banned() < 2 {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "cheaters not caught: {} of 2",
            banned()
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Whatever they decided is computed again, and the result is exact.
    let job = finish_with_honest_workers(&addr, job.id).await;
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    let expected: u64 = (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum();
    assert_eq!(result.inside, expected, "a made-up result survived");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_network_sweep_is_trained_verified_and_ranked(db: PgPool) {
    use protocol::templates::nn;
    let addr = serve(db.clone(), Config::default()).await;
    let params = json!({"dataset": "glyphs", "steps": 60, "hidden": [8, 16], "layers": [1],
                        "learning_rate": [0.05, 0.3], "batch": [16], "seeds": 2, "seed": 9});
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs"))
        .json(&json!({"template": "nn", "params": params}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let job: JobSummary = res.json().await.unwrap();

    // A device that makes up every network trains alongside honest ones.
    let cheater = uuid::Uuid::now_v7();
    let cheating = tokio::spawn(sim_worker::run(sim_worker::Options {
        client_id: Some(cheater),
        cheat: sim_worker::Cheat::Random { rate: 1.0 },
        ..sim(&addr)
    }));
    let job = finish_with_honest_workers(&addr, job.id).await;
    let _ = cheating.await.unwrap();

    assert_eq!(job.status, JobStatus::Done);
    let result: nn::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.rows.len(), 4);
    assert!(
        result
            .rows
            .windows(2)
            .all(|w| w[0].accuracy >= w[1].accuracy)
    );
    // Every score is exactly what the reference trains: nothing made up got through.
    let units = coordinator::templates::get("nn")
        .unwrap()
        .template
        .split(&params)
        .unwrap();
    for row in &result.rows {
        let runs: Vec<f64> = units
            .iter()
            .map(|u| serde_json::from_value::<nn::UnitParams>(u.clone()).unwrap())
            .filter(|u| u.config == row.config)
            .map(|u| {
                let (out, _) = coordinator::templates::nn::train_unit(&u).unwrap();
                f64::from(out.correct) / f64::from(result.validation)
            })
            .collect();
        assert_eq!(row.runs, 2);
        assert_eq!(
            row.accuracy,
            runs.iter().sum::<f64>() / 2.0,
            "config {}",
            row.config
        );
    }
    assert!(
        client_banned(&db, cheater).await,
        "the cheater was not banned"
    );

    // The console's live leaderboard agrees with the result, and the best model can be
    // downloaded: retrained by the coordinator, it is exactly the devices' network.
    let base = format!(
        "http://{addr}/api/networks/{}/jobs/{}",
        coordinator::auth::PUBLIC_NETWORK,
        job.id
    );
    let live: nn::JobResult = reqwest::get(format!("{base}/leaderboard"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(live, result);
    let model: serde_json::Value = reqwest::get(format!("{base}/model.json"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let best = &result.rows[0];
    assert_eq!(model["hidden"], best.hidden);
    assert_eq!(model["network"].as_array().unwrap().len(), 2);
    assert_eq!(
        model["network"][0]["weights"].as_array().unwrap().len(),
        196 * best.hidden as usize
    );
    let accuracy = model["accuracy"].as_f64().unwrap();
    assert!(best.min <= accuracy && accuracy <= best.max);
}

/// Anyone can fetch an accepted unit of the public network and recompute it (spec 0021):
/// the answer is the kernel's own, and a unit of a kernel the site no longer ships is not
/// offered, because a visitor's browser could not reproduce it.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_accepted_unit_can_be_fetched_and_recomputed(db: PgPool) {
    let addr = serve(db.clone(), unverified()).await;
    let url = format!("http://{addr}/api/audit/sample");
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 404);

    let job = create_pi_job(&addr, 6, 1024, 3).await;
    for _ in 0..50 {
        sim_worker::run(sim(&addr)).await.unwrap();
        if get_job(&addr, job.id).await.status == JobStatus::Done {
            break;
        }
    }
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);

    let res = reqwest::get(&url).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let sample: AuditSample = res.json().await.unwrap();
    assert_eq!(sample.job_id, job.id);
    assert_eq!(sample.template, "pi");
    assert_eq!(
        Some(sample.sha256.clone()),
        coordinator::templates::get("pi").unwrap().sha256.clone()
    );
    let params: pi::UnitParams = serde_json::from_value(sample.params).unwrap();
    let accepted: pi::UnitOutput = serde_json::from_value(sample.output).unwrap();
    let recomputed = kernels::pi::count_inside(kernels::pi::UnitParams {
        seed: params.seed,
        unit_index: params.unit_index,
        samples: params.samples,
    });
    assert_eq!(accepted.inside, recomputed);

    sqlx::query("UPDATE jobs SET template_sha256 = 'an older kernel'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 404);
}

/// The home page's totals when no device is online: decided units and finished jobs of
/// every network, and browser devices only, not the server's simulated workers.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn stats_count_decided_units_finished_jobs_and_browser_devices(db: PgPool) {
    let addr = serve(db, unverified()).await;
    let stats = || async {
        let res = reqwest::get(format!("http://{addr}/api/stats"))
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["cache-control"], "public, max-age=30");
        res.json::<PlatformStats>().await.unwrap()
    };
    let empty = stats().await;
    assert_eq!(
        (empty.units_decided, empty.jobs_done, empty.devices),
        (0, 0, 0)
    );

    // A simulated (native) worker finishes a job: its units count, it does not.
    let job = create_pi_job(&addr, 6, 1024, 3).await;
    for _ in 0..50 {
        sim_worker::run(sim(&addr)).await.unwrap();
        if get_job(&addr, job.id).await.status == JobStatus::Done {
            break;
        }
    }
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);
    let done = stats().await;
    assert_eq!(
        (done.units_decided, done.jobs_done, done.devices),
        (6, 1, 0)
    );

    // A browser (here: one that says it computes with WebAssembly) joins and counts.
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    ws.send(Message::text(
        json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
               "device":{"backend":"wasm","vendor":"x","architecture":"x"}})
        .to_string(),
    ))
    .await
    .unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Welcome { .. }
    ));
    assert_eq!(stats().await.devices, 1);
}

/// A worker connected by hand, saying whether it understands `cancel` (spec 0029).
async fn raw_worker(addr: &str, cancels: bool) -> Ws {
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/worker"))
        .await
        .unwrap();
    let mut hello = json!({"type":"hello","protocol_version":PROTOCOL_VERSION,"client_version":"test",
           "device":{"backend":"native","vendor":"x","architecture":"x"}});
    if cancels {
        hello["cancels"] = true.into();
    }
    ws.send(Message::text(hello.to_string())).await.unwrap();
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Welcome { .. }
    ));
    assert!(matches!(
        next(&mut ws).await,
        CoordinatorMessage::Control { .. }
    ));
    ws
}

async fn take_unit(ws: &mut Ws) -> (uuid::Uuid, serde_json::Value) {
    ws.send(Message::text(r#"{"type":"request_work"}"#))
        .await
        .unwrap();
    let CoordinatorMessage::Assign {
        lease_id, params, ..
    } = next(ws).await
    else {
        panic!("expected an assignment");
    };
    (lease_id, params)
}

async fn release_reason(db: &PgPool, lease_id: uuid::Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT release_reason FROM leases WHERE id = $1")
        .bind(lease_id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Stragglers (spec 0029): once a backup decides a unit, the slow device is told to stop
/// its copy; the copy is released without a verdict, and a result sent anyway is ignored.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_slow_copy_is_called_off_once_a_backup_decides_its_unit(db: PgPool) {
    let config = Config {
        straggler_after: Duration::from_millis(300),
        no_work_retry: Duration::from_millis(200),
        ..unverified()
    };
    let addr = serve(db.clone(), config).await;
    let job = create_pi_job(&addr, 4, 1000, 11).await;
    let mut slow = raw_worker(&addr, true).await;
    let (lease_id, params) = take_unit(&mut slow).await;

    // A fast device does the other three units, then the slow one's as a backup.
    let fast = sim_worker::run(sim_worker::Options {
        max_units: Some(4),
        exit_when_idle: false,
        ..sim(&addr)
    });
    let stats = tokio::time::timeout(Duration::from_secs(10), fast)
        .await
        .expect("no backup copy")
        .unwrap();
    assert_eq!(stats.accepted, 4);
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);

    let reply = next(&mut slow).await;
    assert_eq!(reply, CoordinatorMessage::Cancel { lease_id });
    assert_eq!(
        release_reason(&db, lease_id).await.as_deref(),
        Some("cancelled")
    );

    // A result that crossed the cancel on the wire changes nothing.
    let output = sim_worker::compute(pi::ID, pi::VERSION, &params).unwrap();
    slow.send(Message::text(
        json!({"type": "result", "lease_id": lease_id, "output": output, "elapsed_ms": 1})
            .to_string(),
    ))
    .await
    .unwrap();
    assert_eq!(
        next(&mut slow).await,
        CoordinatorMessage::Ack {
            lease_id,
            accepted: false
        }
    );
    let verdict: Option<String> = sqlx::query_scalar("SELECT verdict FROM leases WHERE id = $1")
        .bind(lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(verdict, None, "a cancelled copy is never judged");
}

/// Stopping a job calls off its copies still out (spec 0029), on devices that
/// understand `cancel` only: an older one finishes its copy as before.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn stopping_a_job_calls_off_its_copies(db: PgPool) {
    let addr = serve(db.clone(), unverified()).await;
    let job = create_pi_job(&addr, 2, 1000, 12).await;
    let mut new = raw_worker(&addr, true).await;
    let mut old = raw_worker(&addr, false).await;
    let (new_lease, _) = take_unit(&mut new).await;
    let (old_lease, _) = take_unit(&mut old).await;

    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api/jobs/{}/cancel", job.id))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);

    assert_eq!(
        next(&mut new).await,
        CoordinatorMessage::Cancel {
            lease_id: new_lease
        }
    );
    assert_eq!(
        release_reason(&db, new_lease).await.as_deref(),
        Some("cancelled")
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(500), old.next())
            .await
            .is_err(),
        "a device without `cancels` was sent something"
    );
    assert_eq!(release_reason(&db, old_lease).await, None);
}

/// A slow native device (`worker-core`) stops waiting on a unit called off, takes new
/// work and leaves; the job does not wait for it (spec 0029).
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_slow_agent_stops_a_unit_called_off(db: PgPool) {
    let config = Config {
        straggler_after: Duration::from_millis(300),
        no_work_retry: Duration::from_millis(200),
        ..unverified()
    };
    let addr = serve(db.clone(), config).await;
    let job = create_pi_job(&addr, 6, 1000, 13).await;
    let slow = tokio::spawn(sim_worker::run(sim_worker::Options {
        in_flight: 1,
        delay: Duration::from_secs(60),
        ..sim(&addr)
    }));
    // The slow device holds its unit before the fast one starts.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let fast = sim_worker::run(sim_worker::Options {
        max_units: Some(6),
        exit_when_idle: false,
        ..sim(&addr)
    });
    let started = std::time::Instant::now();
    let fast = tokio::time::timeout(Duration::from_secs(10), fast)
        .await
        .expect("no backup copy")
        .unwrap();
    assert_eq!(fast.accepted, 6);
    assert_eq!(get_job(&addr, job.id).await.status, JobStatus::Done);
    let slow = tokio::time::timeout(Duration::from_secs(10), slow)
        .await
        .expect("the slow device kept waiting on its unit")
        .unwrap()
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(slow.cancelled, 1);
    assert_eq!(slow.completed, 0);
}

/// A device leaves while the database cannot be told (spec 0069): as soon as it can, the
/// device counts as gone and its unit is free, without a restart.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_departure_the_database_missed_is_recorded_later(db: PgPool) {
    let config = Config {
        reap_interval: Duration::from_millis(200),
        ..unverified()
    };
    let addr = serve(db.clone(), config).await;
    create_pi_job(&addr, 4, 1024, 1).await;
    sqlx::raw_sql(
        "CREATE FUNCTION away() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'no space left on device'; END $$;
         CREATE TRIGGER away_workers BEFORE UPDATE OF disconnected_at ON workers
             FOR EACH ROW EXECUTE FUNCTION away();",
    )
    .execute(&db)
    .await
    .unwrap();
    // It leaves after its first unit.
    sim_worker::run(sim_worker::Options {
        max_units: Some(1),
        exit_when_idle: false,
        ..sim(&addr)
    })
    .await
    .unwrap();
    let connected = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM workers WHERE disconnected_at IS NULL")
            .fetch_one(&db)
            .await
            .unwrap()
    };
    // Several turns of the reaper fail as well, and forget nothing.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(connected().await, 1);

    sqlx::raw_sql("DROP TRIGGER away_workers ON workers")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..50 {
        if connected().await == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the device still counts as connected");
}

/// The channels that only tell take nothing to speak of: anyone can open them.
#[sqlx::test]
async fn a_listener_that_sends_much_is_cut_off(db: PgPool) {
    let addr = serve(db, Config::default()).await;
    let (mut ws, _) = connect_async(format!("ws://{addr}/ws/dashboard"))
        .await
        .unwrap();
    ws.next().await.unwrap().unwrap(); // the snapshot

    let _ = ws.send(Message::Text("x".repeat(64 * 1024).into())).await;
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = ws.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the connection stayed open");
}
