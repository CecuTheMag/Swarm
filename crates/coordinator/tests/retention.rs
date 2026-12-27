//! Spec 0039: a network that asked for it has the parts of its old jobs deleted, and
//! nothing people see of them changes.

use coordinator::{Config, auth::PUBLIC_NETWORK, db, render::Renders, retention, templates};
use protocol::{Backend, DeviceInfo, JobStatus, JobSummary};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn cfg() -> Config {
    Config {
        redundancy: 1,
        honeypot_rate: 0.0,
        new_client_honeypot_rate: 0.0,
        ..Config::default()
    }
}

async fn worker(db: &PgPool, network_id: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    db::insert_worker(
        db,
        id,
        &DeviceInfo {
            backend: Backend::Native,
            vendor: "test".into(),
            architecture: "test".into(),
            max_buffer_size: None,
            capabilities: Vec::new(),
        },
        "test",
        Uuid::now_v7(),
        db::Joining {
            network_id,
            approval: false,
            community: true,
        },
    )
    .await
    .unwrap();
    id
}

async fn create(db: &PgPool, network: Uuid, template: &str, params: Value) -> Uuid {
    create_checked(db, network, template, params, 1).await
}

/// A job whose units need `quorum` agreeing results.
async fn create_checked(
    db: &PgPool,
    network: Uuid,
    template: &str,
    params: Value,
    quorum: u32,
) -> Uuid {
    let t = templates::get(template).unwrap();
    let units = t.template.split(&params).unwrap();
    db::create_job(db, db::NewJob::new(network, t, &params, units, quorum))
        .await
        .unwrap()
        .id
}

/// Computes up to `units` units of what `network` has queued.
async fn compute(db: &PgPool, network: Uuid, units: usize) {
    let w = worker(db, network).await;
    for _ in 0..units {
        let Some(c) = db::claim_unit(db, w, network, false, &cfg()).await.unwrap() else {
            break;
        };
        let out = sim_worker::compute(&c.template.id, c.template.version, &c.params).unwrap();
        db::complete_lease(db, w, c.lease_id, &out, 1, &cfg())
            .await
            .unwrap();
    }
}

fn picture(seed: u32) -> Value {
    json!({"width": 64, "height": 64, "tile": 8, "spp": 1, "passes": 1, "seed": seed})
}

fn pi(units: u32) -> Value {
    json!({"units": units, "samples_per_unit": 1000, "seed": 3})
}

async fn keep(db: &PgPool, network: Uuid, days: Option<i32>) {
    sqlx::query("UPDATE networks SET keep_units_days = $2 WHERE id = $1")
        .bind(network)
        .bind(days)
        .execute(db)
        .await
        .unwrap();
}

async fn age(db: &PgPool, job: Uuid, days: i32) {
    sqlx::query("UPDATE jobs SET finished_at = now() - make_interval(days => $2) WHERE id = $1")
        .bind(job)
        .bind(days)
        .execute(db)
        .await
        .unwrap();
}

async fn seqs(db: &PgPool, job: Uuid) -> Vec<i32> {
    sqlx::query_scalar("SELECT seq FROM units WHERE job_id = $1 ORDER BY seq")
        .bind(job)
        .fetch_all(db)
        .await
        .unwrap()
}

async fn job(db: &PgPool, id: Uuid) -> JobSummary {
    db::get_job(db, id).await.unwrap().unwrap()
}

async fn private_network(db: &PgPool) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO networks (id, name, join_code) VALUES ($1, 'Lab', $2)")
        .bind(id)
        .bind(&Uuid::new_v4().simple().to_string()[..10])
        .execute(db)
        .await
        .unwrap();
    id
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn only_old_jobs_of_networks_that_asked_lose_their_parts(db: PgPool) {
    let (asked, silent) = (private_network(&db).await, private_network(&db).await);
    let render = create(&db, asked, "pt", picture(1)).await;
    let numbers = create(&db, asked, "pi", pi(20)).await;
    let few = create(&db, asked, "pi", pi(16)).await;
    let recent = create(&db, asked, "pi", pi(20)).await;
    let other = create(&db, silent, "pi", pi(20)).await;
    compute(&db, asked, 1000).await;
    compute(&db, silent, 1000).await;
    for id in [render, numbers, few, other] {
        assert_eq!(job(&db, id).await.status, JobStatus::Done);
        age(&db, id, 31).await;
    }
    age(&db, recent, 29).await;
    // The same kind of result, but what it answered is in its units.
    let answers = create(&db, asked, "pi", pi(20)).await;
    compute(&db, asked, 1000).await;
    sqlx::query("UPDATE jobs SET template = 'program' WHERE id = $1")
        .bind(answers)
        .execute(&db)
        .await
        .unwrap();
    age(&db, answers, 400).await;

    let before = Renders::default().png(&db, render).await.unwrap().unwrap();
    let results = [job(&db, render).await, job(&db, numbers).await];

    // Off, as every network is until its owner chooses.
    let (nothing, _) = retention::thin_finished(&db).await.unwrap();
    assert_eq!(nothing, retention::Thinned::default());

    // What the owner is told would go is what goes.
    let told = retention::usage(&db, asked, Some(30)).await.unwrap();
    assert_eq!((told.jobs, told.units), (5, 64 + 20 + 16 + 20 + 20));
    keep(&db, asked, Some(30)).await;
    let (done, jobs) = retention::thin_finished(&db).await.unwrap();
    assert_eq!(done.units, u64::from(told.free_units));
    assert_eq!(done.units, (64 - 16) + (20 - 10));
    assert!(told.free_bytes > 0 && told.free_bytes < told.bytes);
    // All sixteen parts of the small job stay, and it is done with too.
    assert_eq!(told.free_jobs, 2);
    assert_eq!(jobs.len(), 3);
    let after = retention::usage(&db, asked, Some(30)).await.unwrap();
    assert_eq!((after.free_jobs, after.free_units), (0, 0));
    assert_eq!(after.bytes, told.bytes - told.free_bytes);

    assert_eq!(
        seqs(&db, render).await,
        (0..64).step_by(4).collect::<Vec<_>>()
    );
    assert_eq!(
        seqs(&db, numbers).await,
        (0..20).step_by(2).collect::<Vec<_>>()
    );
    for whole in [recent, other, answers] {
        assert_eq!(seqs(&db, whole).await.len(), 20);
    }
    assert_eq!(seqs(&db, few).await.len(), 16);

    // The picture to the byte, and the jobs as they were.
    let picture = Renders::default().png(&db, render).await.unwrap().unwrap();
    assert_eq!(before, picture);
    assert_eq!(results, [job(&db, render).await, job(&db, numbers).await]);
    let (again, _) = retention::thin_finished(&db).await.unwrap();
    assert_eq!(again, retention::Thinned::default());
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_stopped_render_keeps_its_picture_as_far_as_it_got(db: PgPool) {
    let lab = private_network(&db).await;
    let render = create(&db, lab, "pt", picture(2)).await;
    compute(&db, lab, 10).await;
    db::cancel_job(&db, render).await.unwrap();
    let before = Renders::default().png(&db, render).await.unwrap().unwrap();
    age(&db, render, 8).await;
    keep(&db, lab, Some(7)).await;

    // A render whose picture would lack a part keeps them all.
    sqlx::query("UPDATE jobs SET units_done = 11 WHERE id = $1")
        .bind(render)
        .execute(&db)
        .await
        .unwrap();
    let (left, _) = retention::thin_finished(&db).await.unwrap();
    assert_eq!(left, retention::Thinned::default());
    assert_eq!(seqs(&db, render).await.len(), 64);

    sqlx::query("UPDATE jobs SET units_done = 10 WHERE id = $1")
        .bind(render)
        .execute(&db)
        .await
        .unwrap();
    let (done, _) = retention::thin_finished(&db).await.unwrap();
    assert_eq!((done.jobs, done.units), (1, 64));
    let after = Renders::default().png(&db, render).await.unwrap().unwrap();
    assert_eq!(before, after);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn known_answers_still_come_and_a_ban_takes_the_poisoned_ones(db: PgPool) {
    let id = create_checked(&db, PUBLIC_NETWORK, "pi", pi(100), 2).await;
    compute(&db, PUBLIC_NETWORK, 100).await;
    compute(&db, PUBLIC_NETWORK, 100).await;
    age(&db, id, 8).await;
    keep(&db, PUBLIC_NETWORK, Some(7)).await;
    retention::thin_finished(&db).await.unwrap();
    let kept = seqs(&db, id).await;
    assert_eq!(kept, (0..100).step_by(7).collect::<Vec<_>>());

    // Every draw finds one of the kept units: a device is checked as often as before.
    let traps = Config {
        redundancy: 2,
        new_client_honeypot_rate: 1.0,
        ..cfg()
    };
    let mut drawn = std::collections::BTreeSet::new();
    for _ in 0..100 {
        let w = worker(&db, PUBLIC_NETWORK).await;
        let c = db::claim_unit(&db, w, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
            .expect("a known answer");
        let seq: i32 = sqlx::query_scalar("SELECT seq FROM units WHERE id = $1")
            .bind(c.unit_id)
            .fetch_one(&db)
            .await
            .unwrap();
        drawn.insert(seq);
    }
    assert!(drawn.len() > 8, "{drawn:?}");

    // One of the two who computed it all is banned. The job cannot be put together again, so its
    // result stays, and none of the client's answers is taken for a known one.
    let result = job(&db, id).await.result;
    let cheat: Uuid = sqlx::query_scalar(
        "SELECT w.id FROM leases l JOIN workers w ON w.id = l.worker_id
         WHERE NOT l.honeypot LIMIT 1",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let good = create_checked(
        &db,
        PUBLIC_NETWORK,
        "pi",
        json!({"units": 1, "samples_per_unit": 1000, "seed": 9}),
        2,
    )
    .await;
    compute(&db, PUBLIC_NETWORK, 1).await;
    compute(&db, PUBLIC_NETWORK, 1).await;
    sqlx::query(
        "UPDATE clients SET correct = 0, incorrect = 2
         WHERE id = (SELECT client_id FROM workers WHERE id = $1)",
    )
    .bind(cheat)
    .execute(&db)
    .await
    .unwrap();
    let known = loop {
        if let Some(c) = db::claim_unit(&db, cheat, PUBLIC_NETWORK, false, &traps)
            .await
            .unwrap()
        {
            break c;
        }
    };
    assert_eq!(known.job_id, good);
    let caught = db::complete_lease(&db, cheat, known.lease_id, &json!({"inside": 1}), 1, &traps)
        .await
        .unwrap();
    assert!(caught.reopened().is_empty(), "nothing to compute again");
    let after = job(&db, id).await;
    assert_eq!((after.status, after.result), (JobStatus::Done, result));
    assert_eq!(seqs(&db, id).await, Vec::<i32>::new());
}
