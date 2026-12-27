//! Rubbish from devices and uploads (spec 0056). What a stranger may send is taken from
//! something real and spoiled: numbers at their edges, texts of the wrong length, fields
//! gone or doubled. Nothing may panic, take long, or be kept larger than it should be.
//!
//! `SWARM_RUBBISH` is how many spoiled samples each kind gets (the nightly run asks for
//! many), `SWARM_RUBBISH_SEED` repeats a run that found something.

use base64::{Engine, engine::general_purpose::STANDARD};
use coordinator::{Config, State, templates};
use futures_util::{SinkExt, StreamExt};
use protocol::{JobStatus, JobSummary, PROTOCOL_VERSION, WorkerMessage, templates as kinds};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
mod spoil;
use spoil::{number, rng, spoiled};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

/// Runs `f`, which may refuse but neither panic nor take long.
fn survives<T>(what: &str, input: &Value, f: impl FnOnce() -> T) -> T {
    let since = Instant::now();
    let done = catch_unwind(AssertUnwindSafe(f));
    let say = || input.to_string().chars().take(3_000).collect::<String>();
    let Ok(done) = done else {
        panic!("{what} panicked on {}", say());
    };
    let took = since.elapsed();
    assert!(
        took < Duration::from_secs(5),
        "{what} took {took:?} on {}",
        say()
    );
    done
}

/// Jobs as a person or a program may send them, and answers as a device may.
#[test]
fn no_kind_of_job_falls_over_a_spoiled_job_or_answer() {
    let rng = &mut rng();
    let rounds = number("SWARM_RUBBISH", 1_500);
    let samples = spoil::jobs();
    let mut known: Vec<&str> = samples.iter().map(|s| s.0).collect();
    known.push(kinds::program::ID); // Its answers are bytes; its module is spoiled below.
    known.sort_unstable();
    let mut there = templates::ids();
    there.sort_unstable();
    assert_eq!(known, there, "a kind of job without a sample");

    for (id, params, answer) in samples {
        let kind = templates::get(id).unwrap().template;
        let units = kind.split(&params).unwrap_or_else(|e| panic!("{id}: {e}"));
        let unit = &units[0];
        let stored = kind.stored_params(&params);
        if let (Some(sha), Some(bytes)) = (kind.needs_blob(&stored), kind.blob(&params)) {
            kind.load_blob(&sha, &bytes).unwrap();
        }
        let answer = answer.unwrap_or_else(|| {
            let blob = kind.blob(&params).unwrap_or_default();
            match id {
                "tt" => worker_core::compute_timetable(&blob, unit),
                "sw" => worker_core::compute_alignment(&blob, unit),
                _ => worker_core::compute(id, kind.version(), unit),
            }
            .unwrap()
        });
        kind.check_output(&stored, unit, &answer)
            .unwrap_or_else(|e| panic!("{id}: the honest answer: {e}"));

        let mut accepted = 0;
        for _ in 0..rounds {
            let bad = spoiled(&answer, rng);
            let checked = survives(&format!("{id}: check_output"), &bad, || {
                kind.check_output(&stored, unit, &bad)
            });
            // Only answers that pass are compared, and only those reach the result.
            if checked.is_ok() {
                accepted += 1;
                survives(&format!("{id}: agree"), &bad, || {
                    kind.agree(unit, &answer, &bad) && kind.agree(unit, &bad, &bad)
                });
                let mut all = vec![answer.clone(); units.len()];
                all[0] = bad.clone();
                let _ = survives(&format!("{id}: aggregate"), &bad, || {
                    kind.aggregate(&stored, &all)
                });
            }
        }
        for _ in 0..rounds / 3 {
            let bad = spoiled(&params, rng);
            let split = survives(&format!("{id}: split"), &bad, || kind.split(&bad));
            if let Ok(units) = split {
                assert!(units.len() <= 200_000, "{id}: {} units", units.len());
                survives(&format!("{id}: blob and needs"), &bad, || {
                    (kind.stored_params(&bad), kind.blob(&bad), kind.needs(&bad))
                });
            }
        }
        println!("{id}: {accepted} of {rounds} spoiled answers were still possible ones");
    }
}

/// A program's module with any of its bytes changed: refused, or as safe as another.
#[test]
fn a_spoiled_program_is_refused_or_runs_out() {
    let rng = &mut rng();
    let good = programs::fixtures::fnv();
    for _ in 0..number("SWARM_RUBBISH", 1_500) {
        let mut module = good.clone();
        for _ in 0..rng.usize(1..6) {
            match rng.u8(..4) {
                0 => module.truncate(rng.usize(..=module.len())),
                1 => module.insert(rng.usize(..=module.len()), rng.u8(..)),
                _ => {
                    if let Some(b) = rng.choice(&mut module) {
                        *b = rng.u8(..);
                    }
                }
            }
        }
        let say = json!(STANDARD.encode(&module));
        if survives("programs::check", &say, || programs::check(&module)).is_ok() {
            let _ = survives("programs::run", &say, || {
                programs::run(&module, b"input", 100_000)
            });
        }
    }
}

static PANICS: AtomicU32 = AtomicU32::new(0);
static ERRORS: AtomicU32 = AtomicU32::new(0);

/// Counts what the server logs as an error: rubbish is the sender's fault, not the server's.
struct CountErrors;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CountErrors {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if *event.metadata().level() == tracing::Level::ERROR {
            ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn message(m: &WorkerMessage) -> Value {
    serde_json::to_value(m).unwrap()
}

/// Strangers on the public network's open door, all at once, while an honest device works.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_live_server_outlasts_rubbish(db: PgPool) {
    tracing_subscriber::registry()
        .with(EnvFilter::new("coordinator=warn"))
        .with(tracing_subscriber::fmt::layer().with_test_writer())
        .with(CountErrors)
        .init();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICS.fetch_add(1, Ordering::Relaxed);
        before(info);
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let state = State::new(
        db.clone(),
        Config {
            open_public: true,
            redundancy: 2,
            honeypot_rate: 0.0,
            new_client_honeypot_rate: 0.0,
            trust_min_correct: u32::MAX,
            no_work_retry: Duration::from_millis(50),
            ..Config::default()
        },
    );
    coordinator::spawn_reaper(state.clone());
    coordinator::spawn_progress(state.clone());
    let app = coordinator::router(state);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let job: JobSummary = http
        .post(format!("http://{addr}/api/jobs"))
        .json(&sim_worker::pi_job(40, 50_000, 7))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let hello = json!({ "type": "hello", "protocol_version": PROTOCOL_VERSION,
        "client_version": "rubbish", "cancels": true, "parallel": 2,
        "device": { "backend": "wasm", "vendor": "v", "architecture": "a",
            "max_buffer_size": 1024, "capabilities": ["python"] } });
    let lease = Uuid::now_v7();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let hour = json!({ "hour": now / 3600 * 3600 - 3600, "on": 60, "idle": 30, "in_use": 30, "computing": 10,
        "on_battery": 0, "idle_after_minutes": 5 });
    let later = [
        message(&WorkerMessage::RequestWork),
        message(&WorkerMessage::Heartbeat {
            lease_ids: vec![lease],
        }),
        message(&WorkerMessage::Result {
            lease_id: lease,
            output: json!({ "inside": 804 }),
            elapsed_ms: 5,
        }),
        message(&WorkerMessage::Failed {
            lease_id: lease,
            reason: "x".into(),
            unfit: false,
        }),
        json!({ "type": "telemetry", "hours": [hour, hour] }),
        json!({ "type": "partial", "lease_id": lease, "delta": { "content": "a" } }),
        json!({ "type": "diagnose", "request_id": lease, "report": { "check": "gpu",
            "symptom": "s", "tried": [], "log": "l", "os": "linux", "version": "1" } }),
        json!({ "type": "incident", "incident": { "id": lease, "at": 1, "check": "gpu",
            "symptom": "s", "actions": [], "by": "rule", "healed": true, "seconds": 1 } }),
    ];
    for m in later.iter().chain([&hello]) {
        serde_json::from_value::<WorkerMessage>(m.clone()).unwrap_or_else(|e| panic!("{m}: {e}"));
    }

    // Two of three come to a school's network, which keeps more of what its devices say.
    sqlx::query("INSERT INTO networks (id, name, join_code) VALUES ($1, 'Lab', 'labcode123')")
        .bind(Uuid::now_v7())
        .execute(&db)
        .await
        .unwrap();

    let connections = number("SWARM_RUBBISH", 1_500) / 10;
    let mut rng = rng();
    let mut strangers = Vec::new();
    let at_once = Arc::new(tokio::sync::Semaphore::new(100));
    for i in 0..connections {
        let (url, hello, later) = (
            format!("ws://{addr}/ws/worker"),
            hello.clone(),
            later.clone(),
        );
        let mut rng = rng.fork();
        let at_once = at_once.clone();
        strangers.push(tokio::spawn(async move {
            let _turn = at_once.acquire().await.unwrap();
            let mut sent_whole = 0;
            let Ok((mut ws, _)) = connect_async(url).await else {
                return sent_whole;
            };
            let mut hello = hello;
            if i % 3 > 0 {
                hello["join_code"] = json!("labcode123");
            }
            let first = if i % 4 == 0 {
                spoiled(&hello, &mut rng)
            } else {
                hello
            };
            let _ = ws.send(Message::text(first.to_string())).await;
            let mut leases = Vec::new();
            for turn in 0..40 {
                // What came back, for the ids of units really given.
                while let Ok(Some(Ok(m))) =
                    tokio::time::timeout(Duration::from_millis(2), ws.next()).await
                {
                    let Ok(said) = serde_json::from_slice::<Value>(&m.into_data()) else {
                        continue;
                    };
                    if let Some(id) = said.get("lease_id") {
                        leases.push(id.clone());
                    }
                }
                // Work is asked for twice, and a third time (which is refused) seldom.
                let mut m = if turn < 2 || rng.u8(..80) == 0 {
                    later[0].clone()
                } else {
                    rng.choice(&later[1..]).unwrap().clone()
                };
                if m.get("lease_id").is_some()
                    && let Some(real) = rng.choice(&leases)
                {
                    m["lease_id"] = real.clone();
                }
                // Mostly what still reads as a message: the first that does not ends the
                // connection.
                if rng.bool() {
                    m = (0..20)
                        .map(|_| spoiled(&m, &mut rng))
                        .find(|m| serde_json::from_value::<WorkerMessage>(m.clone()).is_ok())
                        .unwrap_or(m);
                }
                let sent = match rng.u8(..80) {
                    0 => ws.send(Message::binary(vec![0; 1000])).await,
                    1 => ws.send(Message::text("{".repeat(5_000))).await,
                    _ => ws.send(Message::text(m.to_string())).await,
                };
                if sent.is_err() {
                    break;
                }
                sent_whole += 1;
            }
            // Read out what is left, so that nothing sent is thrown away unread.
            let _ = ws.close(None).await;
            while let Ok(Some(Ok(_))) =
                tokio::time::timeout(Duration::from_secs(2), ws.next()).await
            {}
            sent_whole
        }));
    }
    let mut sent = 0;
    for s in strangers {
        sent += s.await.unwrap();
    }

    let kept: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM workers), (SELECT count(*) FROM device_hours),
                (SELECT count(*) FROM leases)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    println!("{sent} messages; workers, hours of telemetry, leases: {kept:?}");

    // The honest finish the job, and rightly.
    let honest: Vec<_> = (0..3)
        .map(|_| {
            tokio::spawn(sim_worker::run(sim_worker::Options {
                url: format!("ws://{addr}/ws/worker"),
                deadline: Some(Instant::now() + Duration::from_secs(60)),
                ..Default::default()
            }))
        })
        .collect();
    let since = Instant::now();
    let done = loop {
        let url = format!("http://{addr}/api/jobs/{}", job.id);
        let j: JobSummary = http.get(url).send().await.unwrap().json().await.unwrap();
        if j.status != JobStatus::Queued && j.status != JobStatus::Running {
            break j;
        }
        assert!(since.elapsed() < Duration::from_secs(60), "{j:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    honest.iter().for_each(tokio::task::JoinHandle::abort);
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    let samples = u64::from(50_000_u32) * 40;
    let inside = done.result.unwrap()["inside"].as_u64().unwrap();
    let expected: u64 = (0..40)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed: 7,
                unit_index,
                samples: 50_000,
            }))
        })
        .sum();
    assert_eq!(inside, expected, "of {samples}");
    assert_eq!(PANICS.load(Ordering::Relaxed), 0, "the server panicked");
    assert_eq!(
        ERRORS.load(Ordering::Relaxed),
        0,
        "the server logged errors"
    );

    // Nothing a device said about itself is kept longer than it needs to be.
    for (column, most) in [
        ("vendor", 200),
        ("architecture", 200),
        ("client_version", 200),
        ("capabilities::text", 64 * 203),
    ] {
        let sql = format!("SELECT coalesce(max(length({column})), 0)::int FROM workers");
        let longest: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(longest <= most, "{column}: {longest} characters kept");
    }
    // And no made-up hour of telemetry got in.
    let wrong: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM device_hours WHERE minutes_idle + minutes_in_use > 60",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(wrong, 0);
}
