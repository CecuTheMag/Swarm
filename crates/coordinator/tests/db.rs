//! Scheduling and completion invariants, tested against a real PostgreSQL.
//! Each test gets a fresh database with migrations applied.

use coordinator::{
    Config,
    auth::PUBLIC_NETWORK,
    db::{self, Completion},
    templates,
};
use protocol::{Backend, DeviceInfo, JobStatus, templates::pi};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashSet, time::Duration};
use uuid::Uuid;

/// Scheduling as in spec 0001: one result decides a unit, no honeypots. Verification
/// (spec 0004) has its own tests with `verifying()`.
fn cfg() -> Config {
    Config {
        redundancy: 1,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        ..Config::default()
    }
}

/// A worker connection of a new client.
async fn worker(db: &PgPool) -> Uuid {
    worker_of(db, Uuid::now_v7()).await
}

/// A worker connection of the given client.
async fn worker_of(db: &PgPool, client_id: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    let device = DeviceInfo {
        backend: Backend::Native,
        vendor: "test".into(),
        architecture: "test".into(),
        max_buffer_size: None,
        capabilities: Vec::new(),
    };
    let registration = db::insert_worker(
        db,
        id,
        &device,
        "test",
        client_id,
        db::Joining {
            network_id: PUBLIC_NETWORK,
            approval: false,
            community: true,
        },
    )
    .await
    .unwrap();
    assert!(
        matches!(registration, db::Registration::Registered { .. }),
        "client is not banned"
    );
    id
}

async fn pi_job(db: &PgPool, units: u32, samples: u32, seed: u32) -> (Uuid, Value) {
    let params = json!({ "units": units, "samples_per_unit": samples, "seed": seed });
    let t = templates::get(pi::ID).unwrap();
    let job = db::create_job(
        db,
        db::NewJob::new(
            PUBLIC_NETWORK,
            t,
            &params,
            t.template.split(&params).unwrap(),
            1,
        ),
    )
    .await
    .unwrap();
    assert_eq!(job.status, JobStatus::Queued);
    assert_eq!(job.units_total, units);
    (job.id, params)
}

fn reference_inside(units: u32, samples: u32, seed: u32) -> u64 {
    (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum()
}

async fn unit_status(db: &PgPool, unit_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM units WHERE id = $1")
        .bind(unit_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn claims_are_exclusive_under_concurrency(db: PgPool) {
    pi_job(&db, 20, 10, 1).await;
    let mut tasks = Vec::new();
    for _ in 0..40 {
        let db = db.clone();
        let w = worker(&db).await;
        tasks.push(tokio::spawn(async move {
            db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
                .await
                .unwrap()
        }));
    }
    let mut units = HashSet::new();
    let mut empty = 0;
    for t in tasks {
        match t.await.unwrap() {
            Some(c) => assert!(units.insert(c.unit_id), "unit handed out twice"),
            None => empty += 1,
        }
    }
    assert_eq!(units.len(), 20);
    assert_eq!(empty, 20);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn claims_follow_job_then_unit_order(db: PgPool) {
    let (first, _) = pi_job(&db, 3, 10, 1).await;
    let (second, _) = pi_job(&db, 2, 10, 2).await;
    let w = worker(&db).await;
    let mut order = Vec::new();
    while let Some(c) = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
    {
        let p: pi::UnitParams = serde_json::from_value(c.params).unwrap();
        order.push((c.job_id, p.unit_index));
    }
    assert_eq!(
        order,
        vec![(first, 0), (first, 1), (first, 2), (second, 0), (second, 1)]
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn job_result_equals_single_machine_reference(db: PgPool) {
    let (units, samples, seed) = (10, 20_000, 42);
    let (job_id, _) = pi_job(&db, units, samples, seed).await;
    let w = worker(&db).await;

    let first = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    let started = first
        .job_started
        .as_ref()
        .expect("first claim starts the job");
    assert_eq!(started.status, JobStatus::Running);

    let mut claim = Some(first);
    let mut finished = None;
    while let Some(c) = claim {
        let output = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
        match db::complete_lease(&db, w, c.lease_id, &output, 1, &cfg())
            .await
            .unwrap()
        {
            Completion::Decided { job_finished, .. } => finished = finished.or(job_finished),
            other => panic!("unexpected {other:?}"),
        }
        claim = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
            .await
            .unwrap();
    }

    let job = finished.expect("last completion finishes the job");
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.units_done, units);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.inside, reference_inside(units, samples, seed));
    assert_eq!(result.total, u64::from(units * samples));

    let stored = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(stored.status, JobStatus::Done);
    assert!(stored.finished_at.is_some());
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn concurrent_completions_finish_job_exactly_once(db: PgPool) {
    let units = 50;
    let (job_id, _) = pi_job(&db, units, 100, 7).await;
    let mut claims = Vec::new();
    for _ in 0..units {
        let w = worker(&db).await;
        claims.push((
            w,
            db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
                .await
                .unwrap()
                .unwrap(),
        ));
    }
    let tasks: Vec<_> = claims
        .into_iter()
        .map(|(w, c)| {
            let db = db.clone();
            tokio::spawn(async move {
                let out =
                    sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
                db::complete_lease(&db, w, c.lease_id, &out, 1, &cfg())
                    .await
                    .unwrap()
            })
        })
        .collect();

    let mut finished = 0;
    let mut counts = HashSet::new();
    for t in tasks {
        match t.await.unwrap() {
            Completion::Decided {
                units_done,
                job_finished,
                ..
            } => {
                assert!(counts.insert(units_done), "progress count repeated");
                finished += usize::from(job_finished.is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(finished, 1);
    assert_eq!(counts.len(), units as usize);
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!((job.status, job.units_done), (JobStatus::Done, units));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn foreign_and_repeated_results_are_rejected(db: PgPool) {
    pi_job(&db, 2, 100, 1).await;
    let (owner, other) = (worker(&db).await, worker(&db).await);
    let c = db::claim_unit(&db, owner, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();

    let foreign = db::complete_lease(&db, other, c.lease_id, &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(foreign, Completion::StaleLease));
    let unknown = db::complete_lease(&db, owner, Uuid::now_v7(), &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(unknown, Completion::StaleLease));

    let first = db::complete_lease(&db, owner, c.lease_id, &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(first, Completion::Decided { units_done: 1, .. }));
    let again = db::complete_lease(&db, owner, c.lease_id, &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(again, Completion::StaleLease));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn invalid_output_returns_unit_to_queue(db: PgPool) {
    pi_job(&db, 1, 100, 1).await;
    let w = worker(&db).await;
    prove_all(&db).await; // An unproven one would wait a minute between tries.
    for bad in [json!({ "inside": 101 }), json!({ "nope": 1 }), json!("x")] {
        let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
            .await
            .unwrap()
            .expect("unit is back in the queue");
        let r = db::complete_lease(&db, w, c.lease_id, &bad, 1, &cfg())
            .await
            .unwrap();
        assert!(matches!(r, Completion::InvalidOutput { .. }), "{bad}");
        assert_eq!(unit_status(&db, c.unit_id).await, "pending");
    }
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn departed_worker_leases_are_requeued(db: PgPool) {
    pi_job(&db, 2, 100, 1).await;
    let (gone, next) = (worker(&db).await, worker(&db).await);
    let c = db::claim_unit(&db, gone, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        db::release_worker_leases(&db, gone, &cfg())
            .await
            .unwrap()
            .leases,
        1
    );
    assert_eq!(unit_status(&db, c.unit_id).await, "pending");
    assert_eq!(
        db::release_worker_leases(&db, gone, &cfg())
            .await
            .unwrap()
            .leases,
        0
    );

    // The released unit is handed out again, and a late result from the
    // departed worker no longer counts.
    let again = db::claim_unit(&db, next, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.unit_id, c.unit_id);
    let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
    let late = db::complete_lease(&db, gone, c.lease_id, &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(late, Completion::StaleLease));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn failed_unit_is_released_only_by_its_owner(db: PgPool) {
    pi_job(&db, 1, 100, 1).await;
    let (owner, other) = (worker(&db).await, worker(&db).await);
    let c = db::claim_unit(&db, owner, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        db::release_lease(&db, other, c.lease_id, &cfg())
            .await
            .unwrap()
            .leases,
        0
    );
    assert_eq!(unit_status(&db, c.unit_id).await, "leased");
    assert_eq!(
        db::release_lease(&db, owner, c.lease_id, &cfg())
            .await
            .unwrap()
            .leases,
        1
    );
    assert_eq!(unit_status(&db, c.unit_id).await, "pending");
}

async fn expires_at(db: &PgPool, lease_id: Uuid) -> time::OffsetDateTime {
    sqlx::query_scalar("SELECT expires_at FROM leases WHERE id = $1")
        .bind(lease_id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Moves a lease's clock back as if it had been issued `age` ago and last renewed
/// `since_renewal` ago.
async fn age_lease(db: &PgPool, lease_id: Uuid, age: Duration, since_renewal: Duration) {
    sqlx::query(
        "UPDATE leases SET issued_at = now() - $2, expires_at = now() - $3 + interval '60 seconds'
         WHERE id = $1",
    )
    .bind(lease_id)
    .bind(age)
    .bind(since_renewal)
    .execute(db)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn heartbeat_extends_only_own_active_leases(db: PgPool) {
    pi_job(&db, 1, 100, 1).await;
    let (owner, other) = (worker(&db).await, worker(&db).await);
    let short = Config {
        lease_ttl: Duration::from_secs(5),
        ..cfg()
    };
    let c = db::claim_unit(&db, owner, PUBLIC_NETWORK, false, &short)
        .await
        .unwrap()
        .unwrap();
    let before = expires_at(&db, c.lease_id).await;
    let long = Config {
        lease_ttl: Duration::from_secs(300),
        ..cfg()
    };
    db::heartbeat(&db, other, &[c.lease_id], &long)
        .await
        .unwrap();
    assert_eq!(expires_at(&db, c.lease_id).await, before);
    db::heartbeat(&db, owner, &[c.lease_id], &long)
        .await
        .unwrap();
    assert!(expires_at(&db, c.lease_id).await > before + time::Duration::minutes(4));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn heartbeats_cannot_extend_a_lease_past_its_maximum_lifetime(db: PgPool) {
    pi_job(&db, 1, 100, 1).await;
    let w = worker(&db).await;
    let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    // A worker that stays connected and keeps sending heartbeats, but has held the
    // unit for longer than allowed: its heartbeat no longer renews the lease.
    age_lease(
        &db,
        c.lease_id,
        cfg().max_lease_duration + Duration::from_secs(1),
        Duration::ZERO,
    )
    .await;
    db::heartbeat(&db, w, &[c.lease_id], &cfg()).await.unwrap();
    assert!(expires_at(&db, c.lease_id).await < time::OffsetDateTime::now_utc());

    let reaped = db::reap_expired(&db, &cfg()).await.unwrap();
    assert_eq!(reaped.leases, 1);
    assert_eq!(unit_status(&db, c.unit_id).await, "pending");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn expired_leases_are_reaped_and_late_results_ignored(db: PgPool) {
    pi_job(&db, 2, 100, 1).await;
    let (slow, next) = (worker(&db).await, worker(&db).await);
    let c = db::claim_unit(&db, slow, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    let live = db::claim_unit(&db, slow, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();

    // Nothing has expired yet.
    assert_eq!(db::reap_expired(&db, &cfg()).await.unwrap().leases, 0);
    // One lease missed its heartbeats.
    age_lease(
        &db,
        c.lease_id,
        Duration::from_secs(90),
        Duration::from_secs(61),
    )
    .await;
    assert_eq!(db::reap_expired(&db, &cfg()).await.unwrap().leases, 1);
    assert_eq!(unit_status(&db, c.unit_id).await, "pending");
    assert_eq!(unit_status(&db, live.unit_id).await, "leased");
    let reason: String = sqlx::query_scalar("SELECT release_reason FROM leases WHERE id = $1")
        .bind(c.lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(reason, "expired");

    // Another worker gets the unit; the slow worker's late result does not count.
    let again = db::claim_unit(&db, next, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.unit_id, c.unit_id);
    let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
    let late = db::complete_lease(&db, slow, c.lease_id, &out, 1, &cfg())
        .await
        .unwrap();
    assert!(matches!(late, Completion::StaleLease));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_unit_released_too_often_fails_its_job(db: PgPool) {
    let (job_id, _) = pi_job(&db, 3, 100, 1).await;
    let limited = Config {
        max_releases: 2,
        ..cfg()
    };
    let w = worker(&db).await;
    prove_all(&db).await;

    // The first unit keeps failing on every worker that tries it.
    let first = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &limited)
        .await
        .unwrap()
        .unwrap();
    let r = db::release_lease(&db, w, first.lease_id, &limited)
        .await
        .unwrap();
    assert!(r.failed_jobs.is_empty());
    let second = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &limited)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.unit_id, first.unit_id);
    // Meanwhile another unit of the job is being computed.
    let other = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &limited)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(other.unit_id, first.unit_id);

    let r = db::release_lease(&db, w, second.lease_id, &limited)
        .await
        .unwrap();
    assert_eq!(r.failed_jobs.len(), 1);
    let job = &r.failed_jobs[0];
    assert_eq!((job.id, job.status), (job_id, JobStatus::Failed));
    assert!(
        job.error.as_deref().unwrap().contains("unit 0"),
        "{:?}",
        job.error
    );
    assert!(job.finished_at.is_some());

    // Nothing more of the job is handed out, and results still in flight are stale.
    assert!(
        db::claim_unit(&db, w, PUBLIC_NETWORK, false, &limited)
            .await
            .unwrap()
            .is_none()
    );
    let out =
        sim_worker::compute(&other.template.id, other.template.version, &other.params).unwrap();
    let late = db::complete_lease(&db, w, other.lease_id, &out, 1, &limited)
        .await
        .unwrap();
    assert!(matches!(late, Completion::StaleLease));
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().status,
        JobStatus::Failed
    );
}

/// Makes the client of every worker so far a proven one, whose failures count.
async fn prove_all(db: &PgPool) {
    sqlx::query("UPDATE clients SET correct = 20")
        .execute(db)
        .await
        .unwrap();
}

/// Takes the next unit for `w` and gives it back as failed; the job if that failed it.
async fn fail_next(
    db: &PgPool,
    w: Uuid,
    cfg: &Config,
) -> Option<(Uuid, Vec<protocol::JobSummary>)> {
    let c = db::claim_unit(db, w, PUBLIC_NETWORK, false, cfg)
        .await
        .unwrap()?;
    let r = db::release_lease(db, w, c.lease_id, cfg).await.unwrap();
    Some((c.unit_id, r.failed_jobs))
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn one_broken_device_does_not_fail_a_job_others_can_compute(db: PgPool) {
    let (job_id, _) = pi_job(&db, 1, 100, 1).await;
    let limited = Config {
        max_releases: 2,
        ..cfg()
    };
    let broken = worker(&db).await;
    let healthy = worker(&db).await;

    // It fails the only unit and asks again at once: the other device goes first.
    let (unit, failed) = fail_next(&db, broken, &limited).await.unwrap();
    assert!(failed.is_empty());
    assert!(fail_next(&db, broken, &limited).await.is_none());

    // A minute later it may try again, and use up the last try: the job waits for the
    // device that has not tried.
    sqlx::query("UPDATE leases SET released_at = released_at - interval '2 minutes'")
        .execute(&db)
        .await
        .unwrap();
    let (again, failed) = fail_next(&db, broken, &limited).await.unwrap();
    assert_eq!(again, unit);
    assert!(failed.is_empty(), "given up with a device left to try");

    let c = db::claim_unit(&db, healthy, PUBLIC_NETWORK, false, &limited)
        .await
        .unwrap()
        .unwrap();
    let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
    db::complete_lease(&db, healthy, c.lease_id, &out, 1, &limited)
        .await
        .unwrap();
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().status,
        JobStatus::Done
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_unit_every_device_fails_or_nobody_takes_for_long_is_given_up(db: PgPool) {
    let limited = Config {
        max_releases: 2,
        ..cfg()
    };
    let (first, second) = (worker(&db).await, worker(&db).await);
    prove_all(&db).await;

    // Both devices fail it: nobody is left to try.
    let (job_id, _) = pi_job(&db, 1, 100, 1).await;
    let (_, failed) = fail_next(&db, first, &limited).await.unwrap();
    assert!(failed.is_empty());
    let (_, failed) = fail_next(&db, second, &limited).await.unwrap();
    assert_eq!(failed[0].id, job_id);

    // A device that never takes the unit does not keep its job waiting for ever.
    let (job_id, _) = pi_job(&db, 1, 100, 2).await;
    let (_, failed) = fail_next(&db, first, &limited).await.unwrap();
    assert!(failed.is_empty());
    sqlx::query("UPDATE leases SET released_at = released_at - interval '11 minutes'")
        .execute(&db)
        .await
        .unwrap();
    let (_, failed) = fail_next(&db, first, &limited).await.unwrap();
    assert_eq!(failed[0].id, job_id);

    // Nor does one that could not compute it: a GPU too small for the job.
    let (job_id, _) = pi_job(&db, 1, 100, 3).await;
    sqlx::query("UPDATE jobs SET min_gpu_buffer = 1000 WHERE id = $1")
        .bind(job_id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE workers SET max_buffer_size = 2000 WHERE id = $1")
        .bind(first)
        .execute(&db)
        .await
        .unwrap();
    let (_, failed) = fail_next(&db, first, &limited).await.unwrap();
    assert!(failed.is_empty());
    let (_, failed) = fail_next(&db, first, &limited).await.unwrap();
    assert_eq!(failed[0].id, job_id);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn strangers_cannot_end_a_public_job_by_giving_it_back(db: PgPool) {
    let limited = Config {
        max_releases: 2,
        ..cfg()
    };
    let (job_id, _) = pi_job(&db, 1, 100, 1).await;

    // Alone, one gets it once a minute, however often it asks.
    let stranger = worker(&db).await;
    let (_, failed) = fail_next(&db, stranger, &limited).await.unwrap();
    assert!(failed.is_empty());
    assert!(fail_next(&db, stranger, &limited).await.is_none());
    // New ones all the time do not end the job either, also past `give_up_after`.
    for minutes in [0, 0, 0, 11, 11] {
        sqlx::query("UPDATE leases SET released_at = released_at - make_interval(mins => $1)")
            .bind(minutes)
            .execute(&db)
            .await
            .unwrap();
        let (_, failed) = fail_next(&db, worker(&db).await, &limited).await.unwrap();
        assert!(failed.is_empty());
    }

    // Whoever computes it finishes the job.
    let honest = worker(&db).await;
    let c = db::claim_unit(&db, honest, PUBLIC_NETWORK, false, &limited)
        .await
        .unwrap()
        .unwrap();
    let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
    db::complete_lease(&db, honest, c.lease_id, &out, 1, &limited)
        .await
        .unwrap();
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);

    // One nobody can compute ends after a day.
    let (job_id, _) = pi_job(&db, 1, 100, 2).await;
    fail_next(&db, stranger, &limited).await.unwrap();
    sqlx::query("UPDATE leases SET released_at = released_at - interval '25 hours'")
        .execute(&db)
        .await
        .unwrap();
    let (_, failed) = fail_next(&db, stranger, &limited).await.unwrap();
    assert_eq!(failed[0].id, job_id);
}

// ---- Verification (spec 0004) -------------------------------------------------------

/// Two agreeing results per unit, no random honeypots or spot checks unless a test
/// turns them on.
fn verifying() -> Config {
    Config {
        redundancy: 2,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        spot_check_rate: 0.0,
        ..Config::default()
    }
}

async fn pi_job_with(db: &PgPool, cfg: &Config, units: u32, samples: u32, seed: u32) -> Uuid {
    let params = json!({ "units": units, "samples_per_unit": samples, "seed": seed });
    let t = templates::get(pi::ID).unwrap();
    db::create_job(
        db,
        db::NewJob::new(
            PUBLIC_NETWORK,
            t,
            &params,
            t.template.split(&params).unwrap(),
            cfg.redundancy,
        ),
    )
    .await
    .unwrap()
    .id
}

fn honest(c: &db::Claim) -> Value {
    sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap()
}

fn wrong(c: &db::Claim) -> Value {
    json!({ "inside": honest(c)["inside"].as_u64().unwrap() + 1 })
}

async fn standing(db: &PgPool, worker_id: Uuid) -> (i32, i32, bool) {
    sqlx::query_as(
        "SELECT c.correct, c.incorrect, c.banned_at IS NOT NULL
         FROM workers w JOIN clients c ON c.id = w.client_id WHERE w.id = $1",
    )
    .bind(worker_id)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn set_standing(db: &PgPool, worker_id: Uuid, correct: i32, incorrect: i32) {
    sqlx::query(
        "UPDATE clients SET correct = $2, incorrect = $3
         WHERE id = (SELECT client_id FROM workers WHERE id = $1)",
    )
    .bind(worker_id)
    .bind(correct)
    .bind(incorrect)
    .execute(db)
    .await
    .unwrap();
}

/// Two new honest clients compute the one unit of `job`, the next in the queue.
async fn two_agree(db: &PgPool, job: Uuid, cfg: &Config) {
    for _ in 0..2 {
        let w = worker(db).await;
        let c = db::claim_unit(db, w, PUBLIC_NETWORK, false, cfg)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c.job_id, job);
        complete(db, w, &c, &honest(&c), cfg).await;
    }
}

async fn complete(db: &PgPool, w: Uuid, c: &db::Claim, out: &Value, cfg: &Config) -> Completion {
    db::complete_lease(db, w, c.lease_id, out, 1, cfg)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn two_clients_must_agree(db: PgPool) {
    let cfg = verifying();
    let job_id = pi_job_with(&db, &cfg, 1, 1000, 3).await;
    let (a, b) = (worker(&db).await, worker(&db).await);

    // Both copies are handed out at once, to different clients.
    let ca = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unit_status(&db, ca.unit_id).await, "pending");
    assert!(
        db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .is_none()
    );
    let cb = db::claim_unit(&db, b, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cb.unit_id, ca.unit_id);
    assert_eq!(unit_status(&db, ca.unit_id).await, "leased");

    // One result alone decides nothing.
    let first = complete(&db, a, &ca, &honest(&ca), &cfg).await;
    assert!(matches!(first, Completion::Recorded));
    assert!(first.accepted());
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().units_done,
        0
    );

    let second = complete(&db, b, &cb, &honest(&cb), &cfg).await;
    assert!(matches!(
        second,
        Completion::Decided {
            agreed: true,
            job_finished: Some(_),
            ..
        }
    ));
    assert_eq!(standing(&db, a).await, (1, 0, false));
    assert_eq!(standing(&db, b).await, (1, 0, false));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_client_cannot_verify_itself_from_another_connection(db: PgPool) {
    let cfg = verifying();
    pi_job_with(&db, &cfg, 1, 1000, 3).await;
    let client = Uuid::now_v7();
    let (tab1, tab2) = (worker_of(&db, client).await, worker_of(&db, client).await);
    db::claim_unit(&db, tab1, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert!(
        db::claim_unit(&db, tab2, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_dispute_asks_for_a_tiebreaker_and_the_majority_wins(db: PgPool) {
    let cfg = verifying();
    let job_id = pi_job_with(&db, &cfg, 1, 1000, 8).await;
    let (a, cheat, c) = (worker(&db).await, worker(&db).await, worker(&db).await);
    let ca = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let cx = db::claim_unit(&db, cheat, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    // No third copy while two are out.
    assert!(
        db::claim_unit(&db, c, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .is_none()
    );

    assert!(matches!(
        complete(&db, a, &ca, &honest(&ca), &cfg).await,
        Completion::Recorded
    ));
    assert!(matches!(
        complete(&db, cheat, &cx, &wrong(&cx), &cfg).await,
        Completion::Disputed { .. }
    ));

    // A third client breaks the tie.
    let cc = db::claim_unit(&db, c, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cc.unit_id, ca.unit_id);
    let decided = complete(&db, c, &cc, &honest(&cc), &cfg).await;
    let Completion::Decided {
        output,
        agreed: true,
        ..
    } = decided
    else {
        panic!("expected a decision, got {decided:?}");
    };
    assert_eq!(output, honest(&ca));
    assert_eq!(standing(&db, a).await, (1, 0, false));
    assert_eq!(standing(&db, cheat).await, (0, 1, false));
    assert_eq!(standing(&db, c).await, (1, 0, false));

    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.inside, reference_inside(1, 1000, 8));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn results_that_never_agree_fail_the_job(db: PgPool) {
    let cfg = Config {
        max_extra_results: 1,
        ..verifying()
    };
    let job_id = pi_job_with(&db, &cfg, 2, 1000, 8).await;
    let mut last = None;
    for k in 0..3u64 {
        let w = worker(&db).await;
        // Proven (their results count), not trusted (one result does not decide).
        sqlx::query("UPDATE clients SET correct = 20, incorrect = 5")
            .execute(&db)
            .await
            .unwrap();
        let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        let out = json!({ "inside": 100 + k });
        last = Some(complete(&db, w, &c, &out, &cfg).await);
    }
    let Some(Completion::Unresolved { job: Some(job) }) = last else {
        panic!("expected the job to fail, got {last:?}");
    };
    assert_eq!((job.id, job.status), (job_id, JobStatus::Failed));
    assert!(job.error.unwrap().contains("never agreed"));
    // Nobody is blamed: it is unknown which result was right.
    let blamed: i64 = sqlx::query_scalar("SELECT count(*) FROM leases WHERE verdict IS NOT NULL")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(blamed, 0);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn strangers_cannot_end_a_public_job_with_made_up_results(db: PgPool) {
    let cfg = verifying();
    let job_id = pi_job_with(&db, &cfg, 1, 1000, 8).await;
    let mut out = Value::Null;
    // Many more made-up answers than a unit may ask for, all different; then two honest.
    for k in 0..22u64 {
        let w = worker(&db).await;
        let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        out = if k < 20 {
            json!({ "inside": 100 + k })
        } else {
            sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap()
        };
        complete(&db, w, &c, &out, &cfg).await;
    }
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done, "{:?}", job.error);
    assert_eq!(job.result.unwrap()["inside"], out["inside"]);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn late_results_count_for_reputation(db: PgPool) {
    let cfg = verifying();
    // Two units, so the job is still running when the late results arrive.
    pi_job_with(&db, &cfg, 2, 1000, 2).await;
    let (a, b, late_good, late_bad) = (
        worker(&db).await,
        worker(&db).await,
        worker(&db).await,
        worker(&db).await,
    );
    let ca = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let cb = db::claim_unit(&db, b, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    // Two extra copies of the same unit are out (as after a dispute)...
    sqlx::query("UPDATE units SET target = 4, status = 'pending' WHERE id = $1")
        .bind(ca.unit_id)
        .execute(&db)
        .await
        .unwrap();
    let cg = db::claim_unit(&db, late_good, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let cx = db::claim_unit(&db, late_bad, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert!(cg.unit_id == ca.unit_id && cx.unit_id == ca.unit_id);
    sqlx::query("UPDATE units SET target = 2 WHERE id = $1")
        .bind(ca.unit_id)
        .execute(&db)
        .await
        .unwrap();
    // ...when the first two decide it.
    complete(&db, a, &ca, &honest(&ca), &cfg).await;
    assert!(matches!(
        complete(&db, b, &cb, &honest(&cb), &cfg).await,
        Completion::Decided { .. }
    ));

    let good = complete(&db, late_good, &cg, &honest(&cg), &cfg).await;
    let bad = complete(&db, late_bad, &cx, &wrong(&cx), &cfg).await;
    assert!(matches!(good, Completion::Late { agreed: true, .. }) && good.accepted());
    assert!(matches!(bad, Completion::Late { agreed: false, .. }) && !bad.accepted());
    assert_eq!(standing(&db, late_good).await, (1, 0, false));
    assert_eq!(standing(&db, late_bad).await, (0, 1, false));
    // The decided output is untouched.
    let output: Value = sqlx::query_scalar("SELECT output FROM units WHERE id = $1")
        .bind(ca.unit_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(output, honest(&ca));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn honeypots_are_checked_against_the_known_answer(db: PgPool) {
    let cfg = verifying();
    // A verified, finished job provides the known answers.
    pi_job_with(&db, &cfg, 2, 1000, 5).await;
    let (a, b) = (worker(&db).await, worker(&db).await);
    for _ in 0..2 {
        let ca = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        let cb = db::claim_unit(&db, b, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        complete(&db, a, &ca, &honest(&ca), &cfg).await;
        complete(&db, b, &cb, &honest(&cb), &cfg).await;
    }

    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    let (good, bad) = (worker(&db).await, worker(&db).await);
    let cg = db::claim_unit(&db, good, PUBLIC_NETWORK, false, &traps)
        .await
        .unwrap()
        .unwrap();
    let cb = db::claim_unit(&db, bad, PUBLIC_NETWORK, false, &traps)
        .await
        .unwrap()
        .unwrap();
    for c in [&cg, &cb] {
        assert_eq!(unit_status(&db, c.unit_id).await, "done", "a verified unit");
    }
    let g = complete(&db, good, &cg, &honest(&cg), &traps).await;
    let x = complete(&db, bad, &cb, &wrong(&cb), &traps).await;
    assert!(matches!(g, Completion::Honeypot { correct: true, .. }));
    assert!(matches!(x, Completion::Honeypot { correct: false, .. }));
    // The worker cannot tell: both are acknowledged as accepted.
    assert!(g.accepted() && x.accepted());
    assert_eq!(standing(&db, good).await, (1, 0, false));
    assert_eq!(standing(&db, bad).await, (0, 1, false));

    // A honeypot copy that is never answered costs its unit nothing.
    let ct = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
        .await
        .unwrap()
        .unwrap();
    db::reap_expired(&db, &traps).await.unwrap();
    sqlx::query("UPDATE leases SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(ct.lease_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(db::reap_expired(&db, &traps).await.unwrap().leases, 1);
    let (status, releases): (String, i32) =
        sqlx::query_as("SELECT status, releases FROM units WHERE id = $1")
            .bind(ct.unit_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!((status.as_str(), releases), ("done", 0));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn honeypots_come_only_from_jobs_computed_with_todays_kernel(db: PgPool) {
    let cfg = verifying();
    let job = pi_job_with(&db, &cfg, 2, 1000, 5).await;
    let (a, b) = (worker(&db).await, worker(&db).await);
    for _ in 0..2 {
        let ca = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        let cb = db::claim_unit(&db, b, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        complete(&db, a, &ca, &honest(&ca), &cfg).await;
        complete(&db, b, &cb, &honest(&cb), &cfg).await;
    }
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    assert!(
        db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
            .is_some(),
        "the finished job provides honeypots"
    );

    // The kernel changed since: its known answers no longer apply.
    sqlx::query("UPDATE jobs SET template_sha256 = 'an older kernel' WHERE id = $1")
        .bind(job)
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..20 {
        let claim = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap();
        assert!(
            claim.is_none(),
            "a known answer from another kernel was handed out"
        );
    }
}

/// A job may accept one result per unit, and a trusted client works alone: nobody checked
/// those answers. Taken for known, a cheater's would get every honest newcomer banned.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_answer_only_one_client_gave_is_never_a_known_answer(db: PgPool) {
    let cfg = verifying();
    let once = Config {
        redundancy: 1,
        ..cfg.clone()
    };
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    // One made up by a cheater in a job of single results, one by a trusted client alone.
    let cheater = worker(&db).await;
    let veteran = worker(&db).await;
    set_standing(&db, veteran, 40, 0).await;
    for (w, rules, seed) in [(cheater, &once, 21), (veteran, &cfg, 22)] {
        let job = pi_job_with(&db, rules, 8, 1000, seed).await;
        while let Some(c) = db::claim_unit(&db, w, PUBLIC_NETWORK, false, rules)
            .await
            .unwrap()
        {
            complete(&db, w, &c, &wrong(&c), rules).await;
        }
        let done = db::get_job(&db, job).await.unwrap().unwrap();
        assert_eq!(done.units_done, 8);
    }
    for _ in 0..20 {
        let claim = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap();
        assert!(claim.is_none(), "an answer nobody checked was handed out");
    }

    // Among units a trusted client did alone, the one two clients agreed on is found.
    let job = pi_job_with(&db, &cfg, 16, 1000, 23).await;
    let spot = Config {
        spot_check_rate: 1.0,
        ..cfg.clone()
    };
    let checked = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &spot)
        .await
        .unwrap()
        .unwrap();
    complete(&db, veteran, &checked, &honest(&checked), &spot).await;
    let second = worker(&db).await;
    let copy = db::claim_unit(&db, second, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(copy.unit_id, checked.unit_id);
    complete(&db, second, &copy, &honest(&copy), &cfg).await;
    while let Some(c) = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
    {
        complete(&db, veteran, &c, &honest(&c), &cfg).await;
    }
    assert_eq!(db::get_job(&db, job).await.unwrap().unwrap().units_done, 16);
    let mut found = 0;
    for _ in 0..60 {
        if let Some(c) = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
        {
            assert_eq!(c.unit_id, checked.unit_id);
            found += 1;
        }
    }
    assert!(found > 0, "the verified unit was never used");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn honeypots_are_drawn_from_the_whole_job(db: PgPool) {
    // A finished job of 64 units, each verified by two clients.
    let cfg = verifying();
    pi_job_with(&db, &cfg, 64, 1000, 8).await;
    for w in [worker(&db).await, worker(&db).await] {
        while let Some(c) = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
        {
            complete(&db, w, &c, &honest(&c), &cfg).await;
        }
    }

    // With nothing else to do, every new client asking for work gets a known unit, and
    // over many clients they come from all over the job.
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..verifying()
    };
    let mut seqs = std::collections::BTreeSet::new();
    for _ in 0..100 {
        let c = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
            .expect("a honeypot for a client that has answered nothing");
        let seq: i32 = sqlx::query_scalar("SELECT seq FROM units WHERE id = $1")
            .bind(c.unit_id)
            .fetch_one(&db)
            .await
            .unwrap();
        seqs.insert(seq);
    }
    assert!(seqs.len() > 32, "{} distinct units", seqs.len());
    assert!(*seqs.last().unwrap() >= 56, "{seqs:?}");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_trusted_client_is_checked_in_place_of_work_and_never_while_idle(db: PgPool) {
    let cfg = verifying();
    let known = pi_job_with(&db, &cfg, 8, 1000, 8).await;
    for w in [worker(&db).await, worker(&db).await] {
        while let Some(c) = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
        {
            complete(&db, w, &c, &honest(&c), &cfg).await;
        }
    }
    let always = Config {
        honeypot_rate: 1.0,
        ..verifying()
    };
    let veteran = worker(&db).await;
    set_standing(&db, veteran, 40, 0).await;

    // No work: nothing, not a check of what is long known.
    let idle = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &always)
        .await
        .unwrap();
    assert!(idle.is_none());

    // Work: a check in its place, and the unit still waits for the next device.
    let fresh = pi_job_with(&db, &cfg, 1, 1000, 9).await;
    let check = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &always)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(check.job_id, known);
    let next = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.job_id, fresh);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn trusted_clients_work_alone_except_for_spot_checks(db: PgPool) {
    let cfg = verifying();
    pi_job_with(&db, &cfg, 2, 1000, 6).await;
    let veteran = worker(&db).await;
    set_standing(&db, veteran, 40, 0).await;

    // Trusted and not spot-checked: one copy, decided by its result alone.
    let c = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unit_status(&db, c.unit_id).await, "leased");
    let done = complete(&db, veteran, &c, &honest(&c), &cfg).await;
    assert!(matches!(done, Completion::Decided { .. }));
    let verdict: String = sqlx::query_scalar("SELECT verdict FROM leases WHERE id = $1")
        .bind(c.lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(verdict, "trusted");
    // An unverified result earns nothing.
    assert_eq!(standing(&db, veteran).await, (40, 0, false));

    // Always spot-checked: the unit still needs a second client.
    let always = Config {
        spot_check_rate: 1.0,
        ..cfg.clone()
    };
    let c = db::claim_unit(&db, veteran, PUBLIC_NETWORK, false, &always)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unit_status(&db, c.unit_id).await, "pending");
    assert!(matches!(
        complete(&db, veteran, &c, &honest(&c), &always).await,
        Completion::Recorded
    ));

    // Without enough correct results there is no trust: never a solo copy.
    let newcomer = worker(&db).await;
    set_standing(&db, newcomer, 5, 0).await;
    pi_job_with(&db, &cfg, 1, 1000, 7).await;
    let c = db::claim_unit(&db, newcomer, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let solo: bool = sqlx::query_scalar("SELECT solo FROM leases WHERE id = $1")
        .bind(c.lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!solo);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_banned_client_is_blocked_and_what_it_decided_is_redone(db: PgPool) {
    let cfg = verifying();
    // A trusted client computes two units of a running job alone...
    let job_id = pi_job_with(&db, &cfg, 3, 1000, 9).await;
    let mole = worker(&db).await;
    set_standing(&db, mole, 20, 0).await;
    for _ in 0..2 {
        let c = db::claim_unit(&db, mole, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        complete(&db, mole, &c, &wrong(&c), &cfg).await;
    }
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().units_done,
        2
    );

    // ...then turns out to be lying: its record collapses and the next wrong answer
    // gets it banned.
    set_standing(&db, mole, 1, 2).await;
    let honest_client = worker(&db).await;
    let ch = db::claim_unit(&db, honest_client, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let cm = db::claim_unit(&db, mole, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ch.unit_id, cm.unit_id);
    complete(&db, honest_client, &ch, &honest(&ch), &cfg).await;
    let caught = complete(&db, mole, &cm, &wrong(&cm), &cfg).await;
    assert!(matches!(caught, Completion::Disputed { .. }), "{caught:?}");
    // Disputes do not blame anyone yet; a third client decides.
    let third = worker(&db).await;
    let ct = db::claim_unit(&db, third, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let decided = complete(&db, third, &ct, &honest(&ct), &cfg).await;
    assert_eq!(decided.reopened(), &[job_id]);
    assert!(standing(&db, mole).await.2, "the client is banned");

    // The two units it decided alone are back in the queue.
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!((job.status, job.units_done), (JobStatus::Running, 1));
    // It gets no more work, and cannot reconnect.
    assert!(
        db::claim_unit(&db, mole, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .is_none()
    );
    let client: Uuid = sqlx::query_scalar("SELECT client_id FROM workers WHERE id = $1")
        .bind(mole)
        .fetch_one(&db)
        .await
        .unwrap();
    let device = DeviceInfo {
        backend: Backend::Native,
        vendor: "test".into(),
        architecture: "test".into(),
        max_buffer_size: None,
        capabilities: Vec::new(),
    };
    assert!(matches!(
        db::insert_worker(
            &db,
            Uuid::now_v7(),
            &device,
            "test",
            client,
            db::Joining {
                network_id: PUBLIC_NETWORK,
                approval: false,
                community: true,
            },
        )
        .await
        .unwrap(),
        db::Registration::Banned
    ));

    // Honest clients finish the job, and the result is exact.
    for _ in 0..4 {
        let (x, y) = (worker(&db).await, worker(&db).await);
        let (Some(cx), Some(cy)) = (
            db::claim_unit(&db, x, PUBLIC_NETWORK, false, &cfg)
                .await
                .unwrap(),
            db::claim_unit(&db, y, PUBLIC_NETWORK, false, &cfg)
                .await
                .unwrap(),
        ) else {
            break;
        };
        complete(&db, x, &cx, &honest(&cx), &cfg).await;
        complete(&db, y, &cy, &honest(&cy), &cfg).await;
    }
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.inside, reference_inside(3, 1000, 9));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn colluders_who_agree_on_a_wrong_answer_are_undone_when_caught(db: PgPool) {
    let cfg = verifying();
    // A verified, finished job, for a known answer later.
    let finished = pi_job_with(&db, &cfg, 1, 1000, 11).await;
    two_agree(&db, finished, &cfg).await;
    let job_id = pi_job_with(&db, &cfg, 2, 1000, 4).await;
    let (m1, m2) = (worker(&db).await, worker(&db).await);
    // Two colluders agree on the same wrong answer for the first unit.
    let c1 = db::claim_unit(&db, m1, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let c2 = db::claim_unit(&db, m2, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    // An honest client got a third copy (as after a dispute) and answers after the
    // colluders decided the unit: it is marked as disagreeing, unfairly.
    sqlx::query("UPDATE units SET target = 3, status = 'pending' WHERE id = $1")
        .bind(c1.unit_id)
        .execute(&db)
        .await
        .unwrap();
    let h = worker(&db).await;
    let ch = db::claim_unit(&db, h, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ch.unit_id, c1.unit_id);
    sqlx::query("UPDATE units SET target = 2 WHERE id = $1")
        .bind(c1.unit_id)
        .execute(&db)
        .await
        .unwrap();
    complete(&db, m1, &c1, &wrong(&c1), &cfg).await;
    let fooled = complete(&db, m2, &c2, &wrong(&c2), &cfg).await;
    assert!(matches!(fooled, Completion::Decided { agreed: true, .. }));
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().units_done,
        1
    );
    let late = complete(&db, h, &ch, &honest(&ch), &cfg).await;
    assert!(matches!(late, Completion::Late { agreed: false, .. }));
    assert_eq!(standing(&db, h).await, (0, 1, false));
    assert_eq!(standing(&db, m2).await, (1, 0, false));

    // Honeypots expose one of them (its record is set up so that one more wrong answer
    // bans it).
    set_standing(&db, m1, 0, 2).await;
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    let trap = db::claim_unit(&db, m1, PUBLIC_NETWORK, false, &traps)
        .await
        .unwrap()
        .unwrap();
    let caught = complete(&db, m1, &trap, &wrong(&trap), &traps).await;
    assert!(matches!(
        caught,
        Completion::Honeypot { correct: false, .. }
    ));
    assert_eq!(caught.reopened(), &[job_id]);

    // The unit they faked is redone. The honest client's mark is withdrawn, and so is
    // the other colluder's credit for agreeing; the honest result counts again.
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().units_done,
        0
    );
    assert_eq!(standing(&db, h).await, (0, 0, false));
    assert_eq!(standing(&db, m2).await, (0, 0, false));
    let verdict: Option<String> = sqlx::query_scalar("SELECT verdict FROM leases WHERE id = $1")
        .bind(ch.lease_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(verdict, None);
    // One more honest result decides it, in agreement with the earlier honest one.
    let h2 = worker(&db).await;
    let c = db::claim_unit(&db, h2, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c.unit_id, c1.unit_id);
    let redone = complete(&db, h2, &c, &honest(&c), &cfg).await;
    assert!(
        matches!(redone, Completion::Decided { agreed: true, .. }),
        "{redone:?}"
    );
    assert_eq!(standing(&db, h).await, (1, 0, false));

    for _ in 0..4 {
        let (x, y) = (worker(&db).await, worker(&db).await);
        let (Some(cx), Some(cy)) = (
            db::claim_unit(&db, x, PUBLIC_NETWORK, false, &cfg)
                .await
                .unwrap(),
            db::claim_unit(&db, y, PUBLIC_NETWORK, false, &cfg)
                .await
                .unwrap(),
        ) else {
            break;
        };
        complete(&db, x, &cx, &honest(&cx), &cfg).await;
        complete(&db, y, &cy, &honest(&cy), &cfg).await;
    }
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.inside, reference_inside(2, 1000, 4));
}

// ---- Live images (spec 0003) -----------------------------------------------------------

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn images_are_shared_until_a_unit_changes_them(db: PgPool) {
    let cfg = Config {
        redundancy: 1,
        ..verifying()
    };
    // 2 × 1 tiles of 16 pixels, one pass.
    let params = json!({ "width": 32, "height": 16, "tile": 16, "spp": 1, "passes": 1, "seed": 3 });
    let t = templates::get(protocol::templates::pt::ID).unwrap();
    let job = db::create_job(
        &db,
        db::NewJob::new(
            PUBLIC_NETWORK,
            t,
            &params,
            t.template.split(&params).unwrap(),
            1,
        ),
    )
    .await
    .unwrap();
    let w = worker(&db).await;
    let first = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    complete(&db, w, &first, &honest(&first), &cfg).await;

    // Loaded from the database, then the same encoded image for every viewer.
    let renders = coordinator::render::Renders::default();
    let a = renders.png(&db, job.id).await.unwrap().unwrap();
    let b = renders.png(&db, job.id).await.unwrap().unwrap();
    assert_eq!(a.as_ptr(), b.as_ptr(), "encoded once");

    // A newly accepted unit changes the image.
    let second = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let out = honest(&second);
    complete(&db, w, &second, &out, &cfg).await;
    renders
        .unit_accepted(job.id, second.unit_id, &second.params, &out)
        .await;
    let c = renders.png(&db, job.id).await.unwrap().unwrap();
    assert_ne!(a, c);
    // The same as an image built from scratch from the database.
    let fresh = coordinator::render::Renders::default();
    assert_eq!(c, fresh.png(&db, job.id).await.unwrap().unwrap());

    // Not a path-tracer job: no image.
    let pi = pi_job_with(&db, &cfg, 1, 100, 1).await;
    assert!(renders.png(&db, pi).await.unwrap().is_none());
}

/// Spec 0052: whoever was banned for contradicting a cheater works again once the cheater
/// is caught; whoever has failures of its own does not.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_ban_lifts_the_bans_it_caused(db: PgPool) {
    let cfg = verifying();
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    // Two colluders agree on a made-up answer, which becomes a known one.
    pi_job_with(&db, &cfg, 1, 1000, 21).await;
    let (m1, m2) = (worker(&db).await, worker(&db).await);
    for m in [m1, m2] {
        let c = db::claim_unit(&db, m, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        complete(&db, m, &c, &wrong(&c), &cfg).await;
    }
    // Two more clients are one failure short of a ban, and this answer is the last one.
    let limit = cfg.ban_honeypot_failures as i32;
    let failures = |w: Uuid, n: i32| {
        let db = db.clone();
        async move {
            sqlx::query(
                "UPDATE clients SET honeypot_failures = $2, incorrect = $2
                 WHERE id = (SELECT client_id FROM workers WHERE id = $1)",
            )
            .bind(w)
            .bind(n)
            .execute(&db)
            .await
            .unwrap();
        }
    };
    let (honest_one, cheat) = (worker(&db).await, worker(&db).await);
    for w in [honest_one, cheat] {
        failures(w, limit - 1).await;
        let trap = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
            .unwrap();
        complete(&db, w, &trap, &honest(&trap), &traps).await;
        assert!(standing(&db, w).await.2, "banned by the made-up answer");
    }
    // The cheat has failed so often elsewhere that one less changes nothing.
    failures(cheat, limit + 1).await;

    // One colluder is caught on a true known answer.
    let finished = pi_job_with(&db, &cfg, 1, 1000, 22).await;
    two_agree(&db, finished, &cfg).await;
    failures(m1, limit - 1).await;
    let mut exposed = None;
    for _ in 0..64 {
        exposed = db::claim_unit(&db, m1, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap();
        if exposed.is_some() {
            break;
        }
    }
    let exposed = exposed.expect("a known answer within 64 requests");
    complete(&db, m1, &exposed, &wrong(&exposed), &traps).await;
    assert!(standing(&db, m1).await.2, "the colluder is banned");

    assert!(!standing(&db, honest_one).await.2, "the ban is lifted");
    assert!(standing(&db, cheat).await.2, "failures of its own remain");
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_ban_reopens_a_finished_job_and_withdraws_its_poisoned_known_answers(db: PgPool) {
    let cfg = verifying();
    // Two colluders agree on the only unit of a job, which finishes with their answer.
    let job_id = pi_job_with(&db, &cfg, 1, 1000, 21).await;
    let (m1, m2) = (worker(&db).await, worker(&db).await);
    let c1 = db::claim_unit(&db, m1, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    let c2 = db::claim_unit(&db, m2, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    complete(&db, m1, &c1, &wrong(&c1), &cfg).await;
    complete(&db, m2, &c2, &wrong(&c2), &cfg).await;
    assert_eq!(
        db::get_job(&db, job_id).await.unwrap().unwrap().status,
        JobStatus::Done
    );

    // Its unit is now a known answer, and a wrong one: an honest client fails it.
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    let h = worker(&db).await;
    let trap = db::claim_unit(&db, h, PUBLIC_NETWORK, false, &traps)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(trap.unit_id, c1.unit_id);
    let unfair = complete(&db, h, &trap, &honest(&trap), &traps).await;
    assert!(matches!(
        unfair,
        Completion::Honeypot { correct: false, .. }
    ));
    let honeypot_failures = |w: Uuid| {
        let db = db.clone();
        async move {
            sqlx::query_scalar::<_, i32>(
                "SELECT c.honeypot_failures FROM workers w JOIN clients c ON c.id = w.client_id
                 WHERE w.id = $1",
            )
            .bind(w)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    assert_eq!(
        (standing(&db, h).await, honeypot_failures(h).await),
        ((0, 1, false), 1)
    );

    // A correct known answer from another job exposes one colluder.
    let finished = pi_job_with(&db, &cfg, 1, 1000, 22).await;
    two_agree(&db, finished, &cfg).await;
    set_standing(&db, m1, 0, 2).await;
    // A known answer is drawn from a random finished job, a few times: drawing only the
    // job m1 already answered leaves it without one this time, and it asks again, as a
    // device does (one try in sixteen).
    let mut exposed = None;
    for _ in 0..64 {
        exposed = db::claim_unit(&db, m1, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap();
        if exposed.is_some() {
            break;
        }
    }
    let exposed = exposed.expect("a known answer within 64 requests");
    let caught = complete(&db, m1, &exposed, &wrong(&exposed), &traps).await;
    assert!(standing(&db, m1).await.2, "the colluder is banned");
    assert_eq!(caught.reopened(), &[job_id]);

    // The finished job runs again without its result, and the honest client's failure
    // is withdrawn.
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(
        (job.status, job.units_done, job.result, job.finished_at),
        (JobStatus::Running, 0, None, None)
    );
    assert_eq!(
        (standing(&db, h).await, honeypot_failures(h).await),
        ((0, 0, false), 0)
    );

    // Honest clients decide the unit anew (the other colluder, not caught yet, still has
    // its say and is outvoted), and the result is exact. The first is the one that was
    // given the unit as a known answer: in a small network there may be no other.
    for i in 0..3 {
        let x = if i == 0 { h } else { worker(&db).await };
        let Some(cx) = db::claim_unit(&db, x, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
        else {
            break;
        };
        assert_eq!(cx.unit_id, c1.unit_id);
        complete(&db, x, &cx, &honest(&cx), &cfg).await;
    }
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);
    let result: pi::JobResult = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(result.inside, reference_inside(1, 1000, 21));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_owner_can_accept_results_that_wait_for_a_second_device(db: PgPool) {
    // Spec 0018: one device answered every unit, the second never came; the units wait.
    let cfg = verifying();
    let job_id = pi_job_with(&db, &cfg, 3, 1000, 3).await;
    let a = worker(&db).await;
    let mut taken = Vec::new();
    for _ in 0..3 {
        let c = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .unwrap();
        let done = complete(&db, a, &c, &honest(&c), &cfg).await;
        assert!(
            matches!(done, Completion::Recorded),
            "one result decides nothing"
        );
        taken.push(c.unit_id);
    }
    // It cannot check itself, so nothing is left to claim and the job does not move.
    assert!(
        db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
            .await
            .unwrap()
            .is_none()
    );
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!((job.units_done, job.status), (0, JobStatus::Running));

    let decided = db::accept_unchecked(&db, job_id, &cfg).await.unwrap();
    assert_eq!(decided.len(), 3);
    assert!(
        decided
            .iter()
            .all(|(w, c)| *w == a && matches!(c, Completion::Decided { agreed: true, .. }))
    );
    // Its answers were taken as they are, not checked: none is a known answer.
    let traps = Config {
        new_client_honeypot_rate: 1.0,
        ..cfg.clone()
    };
    for _ in 0..20 {
        let claim = db::claim_unit(&db, worker(&db).await, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap();
        assert!(claim.is_none(), "an answer nobody checked was handed out");
    }
    // The last one finished the job, with the answer the device gave.
    let finished: Vec<_> = decided
        .iter()
        .filter_map(|(_, c)| match c {
            Completion::Decided { job_finished, .. } => job_finished.as_ref(),
            _ => None,
        })
        .collect();
    assert_eq!(finished.len(), 1);
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!((job.units_done, job.status), (3, JobStatus::Done));
    for unit in taken {
        assert_eq!(unit_status(&db, unit).await, "done");
    }
    // Accepting is not agreeing: it earns no reputation, and nothing is left to accept.
    assert_eq!(standing(&db, a).await, (0, 0, false));
    assert!(
        db::accept_unchecked(&db, job_id, &cfg)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn accepting_leaves_units_without_a_result_and_banned_clients_out(db: PgPool) {
    let cfg = verifying();
    let job_id = pi_job_with(&db, &cfg, 2, 1000, 3).await;
    let (a, cheat) = (worker(&db).await, worker(&db).await);
    // `a` answers the first unit; the second is only leased, with no result yet.
    let first = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    complete(&db, a, &first, &honest(&first), &cfg).await;
    let second = db::claim_unit(&db, a, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    // Another client answered the first unit's second copy wrongly and is banned: its
    // result must never be the one accepted.
    let wrong_one = db::claim_unit(&db, cheat, PUBLIC_NETWORK, false, &cfg)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(wrong_one.unit_id, first.unit_id);
    db::complete_lease(&db, cheat, wrong_one.lease_id, &wrong(&wrong_one), 1, &cfg)
        .await
        .unwrap();
    sqlx::query("UPDATE clients SET banned_at = now() WHERE id = (SELECT client_id FROM workers WHERE id = $1)")
        .bind(cheat)
        .execute(&db)
        .await
        .unwrap();

    let decided = db::accept_unchecked(&db, job_id, &cfg).await.unwrap();
    // The first unit is decided with `a`'s result; the second has none and stays open.
    assert_eq!(decided.len(), 1);
    assert_eq!(decided[0].0, a);
    assert_eq!(unit_status(&db, first.unit_id).await, "done");
    assert_ne!(unit_status(&db, second.unit_id).await, "done");
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!((job.units_done, job.status), (1, JobStatus::Running));
}

/// A device's model serves two write units at once (spec 0025): it gets no third until
/// one is done, and devices without the model get none.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_model_gets_no_more_units_than_its_slots(db: PgPool) {
    use protocol::templates::code;
    let catalog: code::Catalog =
        serde_json::from_str(include_str!("../../../templates/code/catalog.json")).unwrap();
    let model = &catalog.models[0].id;
    let tasks: Vec<Value> = (0..4)
        .map(|i| {
            json!({"id": format!("t{i}"), "statement": "Write f().",
                   "visible": "def test_a():\n    assert f() == 1\n",
                   "hidden": "def test_b():\n    assert f() == 1\n"})
        })
        .collect();
    let params = json!({"model": model, "tasks": tasks});
    let t = templates::get(code::ID).unwrap();
    db::create_job(
        &db,
        db::NewJob::new(
            PUBLIC_NETWORK,
            t,
            &params,
            t.template.split(&params).unwrap(),
            2,
        ),
    )
    .await
    .unwrap();

    let plain = worker(&db).await;
    assert!(
        db::claim_unit(&db, plain, PUBLIC_NETWORK, false, &cfg())
            .await
            .unwrap()
            .is_none()
    );

    let writer = Uuid::now_v7();
    let device = DeviceInfo {
        backend: Backend::Native,
        vendor: "test".into(),
        architecture: "test".into(),
        max_buffer_size: None,
        capabilities: vec![code::needs(model)],
    };
    db::insert_worker(
        &db,
        writer,
        &device,
        "test",
        Uuid::now_v7(),
        db::Joining {
            network_id: PUBLIC_NETWORK,
            approval: false,
            community: true,
        },
    )
    .await
    .unwrap();
    let mut claimed = Vec::new();
    while let Some(c) = db::claim_unit(&db, writer, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
    {
        claimed.push(c);
        assert!(claimed.len() <= 4);
    }
    assert_eq!(claimed.len(), code::SLOTS as usize);
    // One done: room for one more.
    let done =
        json!({"solution": "def f():\n    return 1\n", "rounds": 1, "visible": [], "tokens": 1});
    db::complete_lease(&db, writer, claimed[0].lease_id, &done, 10, &cfg())
        .await
        .unwrap();
    assert!(
        db::claim_unit(&db, writer, PUBLIC_NETWORK, false, &cfg())
            .await
            .unwrap()
            .is_some()
    );
}

/// A timetable with shifts (spec 0062) waits for a device whose solver knows them, and
/// that is not one that must have agreed to run others' code.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_timetable_with_shifts_only_goes_to_a_device_that_knows_them(db: PgPool) {
    use protocol::templates::tt;
    let mut school = timetable::sample::school(1, 2);
    school.classes[0].max_per_day = Some(7);
    let params = json!({"school": school, "searches": 1, "iterations": 10_000, "seed": 1});
    let t = templates::get(tt::ID).unwrap();
    let units = t.template.split(&params).unwrap();
    let job = db::create_job(&db, db::NewJob::new(PUBLIC_NETWORK, t, &params, units, 1))
        .await
        .unwrap();
    let claim = async |w| {
        db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
            .await
            .unwrap()
    };
    let old = worker_with(&db, vec!["python".into()]).await;
    assert!(claim(old).await.is_none());
    // Said on the job until an able device is there.
    let waits = async || db::get_job(&db, job.id).await.unwrap().unwrap().no_device;
    assert!(waits().await);
    let new = worker_with(&db, vec![tt::SHIFTS.into()]).await;
    sqlx::query("UPDATE workers SET community = false WHERE id = $1")
        .bind(new)
        .execute(&db)
        .await
        .unwrap();
    assert!(!waits().await);
    assert!(claim(new).await.is_some());
}

/// A device that holds the given capabilities, of a new client.
async fn worker_with(db: &PgPool, capabilities: Vec<String>) -> Uuid {
    let id = Uuid::now_v7();
    let device = DeviceInfo {
        backend: Backend::Native,
        vendor: "test".into(),
        architecture: "test".into(),
        max_buffer_size: None,
        capabilities,
    };
    db::insert_worker(
        db,
        id,
        &device,
        "test",
        Uuid::now_v7(),
        db::Joining {
            network_id: PUBLIC_NETWORK,
            approval: false,
            community: true,
        },
    )
    .await
    .unwrap();
    id
}

async fn claim(db: &PgPool, worker: Uuid) -> Option<db::Claim> {
    db::claim_unit(db, worker, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
}

/// Stragglers (spec 0029): once a job has nothing pending, a unit out far longer than
/// the job's pace gets one backup copy on an idle device, which decides it.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_straggling_unit_gets_one_backup_copy_in_its_jobs_tail(db: PgPool) {
    let (job_id, _) = pi_job(&db, 4, 1000, 3).await;
    let (slow, fast, idle, other) = (
        worker(&db).await,
        worker(&db).await,
        worker(&db).await,
        worker(&db).await,
    );
    let held = claim(&db, slow).await.unwrap();
    // Out for long, but the job still has units pending: those come first.
    age_lease(&db, held.lease_id, Duration::from_secs(60), Duration::ZERO).await;
    let mut timed = 0;
    while let Some(c) = claim(&db, fast).await {
        assert_ne!(c.unit_id, held.unit_id, "a backup while units were pending");
        db::complete_lease(&db, fast, c.lease_id, &honest(&c), 100, &cfg())
            .await
            .unwrap();
        timed += 1;
        if timed == 3 {
            break;
        }
    }
    assert_eq!(timed, 3);

    // Nothing pending, the job's pace known (100 ms), the unit out for a minute.
    let backup = claim(&db, idle).await.expect("a backup copy");
    assert_eq!(backup.unit_id, held.unit_id);
    assert!(claim(&db, other).await.is_none(), "a second backup");
    assert!(
        claim(&db, slow).await.is_none(),
        "a copy for its own holder"
    );
    let done = db::complete_lease(&db, idle, backup.lease_id, &honest(&backup), 100, &cfg())
        .await
        .unwrap();
    assert!(matches!(
        done,
        Completion::Decided {
            job_finished: Some(_),
            ..
        }
    ));
    let job = db::get_job(&db, job_id).await.unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Done);
}

/// No backup before the job's pace is known, nor before `straggler_after`.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn no_backup_before_the_thresholds(db: PgPool) {
    let (_, _) = pi_job(&db, 3, 1000, 5).await;
    let (slow, fast, idle) = (worker(&db).await, worker(&db).await, worker(&db).await);
    let held = claim(&db, slow).await.unwrap();
    for _ in 0..2 {
        let c = claim(&db, fast).await.unwrap();
        db::complete_lease(&db, fast, c.lease_id, &honest(&c), 100, &cfg())
            .await
            .unwrap();
    }
    // Two units timed: the pace is not known yet.
    age_lease(&db, held.lease_id, Duration::from_secs(600), Duration::ZERO).await;
    assert!(claim(&db, idle).await.is_none(), "a backup without a pace");

    let (_, _) = pi_job(&db, 4, 1000, 6).await;
    let held = claim(&db, slow).await.unwrap();
    for _ in 0..3 {
        let c = claim(&db, fast).await.unwrap();
        db::complete_lease(&db, fast, c.lease_id, &honest(&c), 100, &cfg())
            .await
            .unwrap();
    }
    // Three times the pace is far exceeded, `straggler_after` not yet.
    age_lease(&db, held.lease_id, Duration::from_secs(5), Duration::ZERO).await;
    assert!(
        claim(&db, idle).await.is_none(),
        "a backup before straggler_after"
    );
    age_lease(&db, held.lease_id, Duration::from_secs(11), Duration::ZERO).await;
    assert_eq!(claim(&db, idle).await.unwrap().unit_id, held.unit_id);
}

/// Code written by a model is not compared (spec 0029): the slow writer's late program
/// is superseded, not wrong, and its standing does not change. Devices without the
/// model get no backup.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_late_program_is_superseded_not_wrong(db: PgPool) {
    use protocol::templates::code;
    let catalog: code::Catalog =
        serde_json::from_str(include_str!("../../../templates/code/catalog.json")).unwrap();
    let model = &catalog.models[0].id;
    let tasks: Vec<Value> = (0..5)
        .map(|i| {
            json!({"id": format!("t{i}"), "statement": "Write f().",
                   "visible": "def test_a():\n    assert f() == 1\n",
                   "hidden": "def test_b():\n    assert f() == 1\n"})
        })
        .collect();
    let params = json!({"model": model, "tasks": tasks});
    let t = templates::get(code::ID).unwrap();
    db::create_job(
        &db,
        db::NewJob::new(
            PUBLIC_NETWORK,
            t,
            &params,
            t.template.split(&params).unwrap(),
            1,
        ),
    )
    .await
    .unwrap();
    let written =
        |solution: &str| json!({"solution": solution, "rounds": 1, "visible": [], "tokens": 1});

    let slow = worker_with(&db, vec![code::needs(model)]).await;
    let fast = worker_with(&db, vec![code::needs(model)]).await;
    let plain = worker(&db).await;
    let held = claim(&db, slow).await.unwrap();
    let also_held = claim(&db, slow).await.unwrap();
    for _ in 0..3 {
        let c = claim(&db, fast).await.unwrap();
        db::complete_lease(
            &db,
            fast,
            c.lease_id,
            &written("def f():\n    return 1\n"),
            1000,
            &cfg(),
        )
        .await
        .unwrap();
    }
    for lease in [held.lease_id, also_held.lease_id] {
        age_lease(&db, lease, Duration::from_secs(30), Duration::ZERO).await;
    }
    assert!(
        claim(&db, plain).await.is_none(),
        "a backup without the model"
    );
    let backup = claim(&db, fast).await.expect("a backup copy");
    let backed = if backup.unit_id == held.unit_id {
        held.lease_id
    } else {
        also_held.lease_id
    };
    db::complete_lease(
        &db,
        fast,
        backup.lease_id,
        &written("def f():\n    return 1\n"),
        1000,
        &cfg(),
    )
    .await
    .unwrap();

    // The slow writer's program comes later, and differs.
    let late = db::complete_lease(
        &db,
        slow,
        backed,
        &written("def f():\n    x = 1\n    return x\n"),
        60_000,
        &cfg(),
    )
    .await
    .unwrap();
    assert!(
        matches!(late, Completion::Late { agreed: true, .. }),
        "{late:?}"
    );
    let verdict: Option<String> = sqlx::query_scalar("SELECT verdict FROM leases WHERE id = $1")
        .bind(backed)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(verdict.as_deref(), Some("superseded"));
    assert_eq!(standing(&db, slow).await, (0, 0, false));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn finished_jobs_lose_their_copies_of_results_after_a_week_but_keep_the_results(db: PgPool) {
    let (done_job, _) = pi_job(&db, 3, 10_000, 7).await;
    let w = worker(&db).await;
    while let Some(c) = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
    {
        let output = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
        db::complete_lease(&db, w, c.lease_id, &output, 1, &cfg())
            .await
            .unwrap();
    }
    // A job still running: one unit computed, the rest not.
    let (running_job, _) = pi_job(&db, 2, 10_000, 8).await;
    let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &cfg())
        .await
        .unwrap()
        .unwrap();
    let output = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
    db::complete_lease(&db, w, c.lease_id, &output, 1, &cfg())
        .await
        .unwrap();
    let copies = |job: Uuid| {
        let db = db.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leases l JOIN units u ON u.id = l.unit_id
                 WHERE u.job_id = $1 AND l.output IS NOT NULL",
            )
            .bind(job)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    let week = Duration::from_secs(7 * 86_400);
    assert_eq!(
        db::compact_finished(&db, week).await.unwrap(),
        0,
        "finished just now"
    );
    assert_eq!(copies(done_job).await, 3);

    sqlx::query("UPDATE jobs SET finished_at = now() - interval '8 days' WHERE id = $1")
        .bind(done_job)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(db::compact_finished(&db, week).await.unwrap(), 3);
    assert_eq!(copies(done_job).await, 0);
    assert_eq!(
        copies(running_job).await,
        1,
        "a running job keeps its copies"
    );
    // The accepted results and the job's result stay.
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM units WHERE job_id = $1 AND output IS NOT NULL")
            .bind(done_job)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(kept, 3);
    let job = db::get_job(&db, done_job).await.unwrap().unwrap();
    assert!(job.result.is_some());
}

/// Stopping a job while a device delivers a part of it: the delivery holds its unit and
/// then updates the job, so stopping must not hold the job while it waits for the unit.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_job_stops_while_a_result_is_being_recorded(db: PgPool) {
    let (job_id, _) = pi_job(&db, 3, 1000, 7).await;
    let mut delivery = db.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM units WHERE job_id = $1 AND seq = 1 FOR UPDATE")
        .bind(job_id)
        .execute(&mut *delivery)
        .await
        .unwrap();
    let stop = tokio::spawn({
        let db = db.clone();
        async move { db::cancel_job(&db, job_id).await }
    });
    // Until stopping waits for the unit the delivery holds.
    let waiting = "SELECT count(*) FROM pg_locks l JOIN pg_stat_activity a USING (pid)
                   WHERE NOT l.granted AND a.datname = current_database()";
    while sqlx::query_scalar::<_, i64>(waiting)
        .fetch_one(&db)
        .await
        .unwrap()
        == 0
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sqlx::query("UPDATE units SET status = 'done' WHERE job_id = $1 AND seq = 1")
        .bind(job_id)
        .execute(&mut *delivery)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET units_done = units_done + 1 WHERE id = $1")
        .bind(job_id)
        .execute(&mut *delivery)
        .await
        .expect("the delivery is not the one given up");
    delivery.commit().await.unwrap();

    let job = stop.await.unwrap().expect("stopped at once").unwrap();
    assert_eq!(job.error.as_deref(), Some(db::CANCELLED));
    assert_eq!(job.units_done, 1, "the delivered part counts");
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM units WHERE job_id = $1 AND status IN ('pending', 'leased')",
    )
    .bind(job_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(open, 0, "nothing more is handed out");
}

/// A copy is called off only while its unit is decided or failed (spec 0029): never one
/// still needed, such as a unit a ban has reopened, and only once.
#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn only_copies_nobody_needs_are_cancelled(db: PgPool) {
    let (job_id, _) = pi_job(&db, 2, 1000, 7).await;
    let (w, other) = (worker(&db).await, worker(&db).await);
    let held = claim(&db, w).await.unwrap();
    assert_eq!(
        db::open_copies_of_unit(&db, held.unit_id).await.unwrap(),
        vec![(held.lease_id, w)]
    );
    assert_eq!(db::open_copies_of_job(&db, job_id).await.unwrap().len(), 1);

    // Still needed (as a reopened unit is): not cancelled.
    assert!(!db::cancel_lease(&db, w, held.lease_id).await.unwrap());
    // Decided by another copy: cancelled, by its holder only, once.
    sqlx::query("UPDATE units SET status = 'done' WHERE id = $1")
        .bind(held.unit_id)
        .execute(&db)
        .await
        .unwrap();
    assert!(!db::cancel_lease(&db, other, held.lease_id).await.unwrap());
    assert!(db::cancel_lease(&db, w, held.lease_id).await.unwrap());
    assert!(!db::cancel_lease(&db, w, held.lease_id).await.unwrap());
    let (reason, releases): (String, i32) = sqlx::query_as(
        "SELECT l.release_reason, u.releases FROM leases l JOIN units u ON u.id = l.unit_id
         WHERE l.id = $1",
    )
    .bind(held.lease_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(reason, "cancelled");
    assert_eq!(releases, 0, "a cancelled copy charges its unit no try");
    assert!(
        db::open_copies_of_unit(&db, held.unit_id)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test]
async fn one_device_keeps_only_its_newest_incidents(db: PgPool) {
    use coordinator::heal;
    use protocol::heal::{By, Check, Incident};

    let device_id: Uuid = {
        let connection = worker(&db).await;
        sqlx::query_scalar("SELECT device_id FROM workers WHERE id = $1")
            .bind(connection)
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let network = Uuid::now_v7();
    sqlx::query("INSERT INTO networks (id, name, join_code) VALUES ($1, 'lab', 'incidents')")
        .bind(network)
        .execute(&db)
        .await
        .unwrap();

    let start = time::OffsetDateTime::now_utc().unix_timestamp() * 1000 - 60_000;
    for n in 0..heal::PER_DEVICE + 5 {
        let incident = Incident {
            id: Uuid::now_v7(),
            at: start + n,
            check: Check::ALL[0],
            symptom: format!("fault {n}"),
            actions: Vec::new(),
            by: By::Rule,
            cause: None,
            explanation: None,
            healed: true,
            seconds: 1,
        };
        heal::store(&db, network, device_id, incident)
            .await
            .unwrap();
    }

    let (kept, oldest): (i64, String) = sqlx::query_as(
        "SELECT count(*), (array_agg(symptom ORDER BY at))[1] FROM incidents WHERE device_id = $1",
    )
    .bind(device_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!((kept, oldest.as_str()), (heal::PER_DEVICE, "fault 5"));
}
