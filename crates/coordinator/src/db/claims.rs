//! Which unit a device gets next: waiting units, second copies of slow ones, honeypots.

use super::*;

pub struct Claim {
    pub lease_id: Uuid,
    pub unit_id: Uuid,
    pub job_id: Uuid,
    pub template: TemplateRef,
    pub params: Value,
    pub expires_at: OffsetDateTime,
    /// Set when this claim moved the job from queued to running.
    pub job_started: Option<JobSummary>,
}

/// A worker's client and its standing, and whether the worker runs community programs.
#[derive(FromRow)]
pub(super) struct ClientStanding {
    pub(super) id: Uuid,
    pub(super) correct: i32,
    pub(super) incorrect: i32,
    pub(super) banned: bool,
    pub(super) community: bool,
}

pub(super) async fn client_of(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
) -> sqlx::Result<ClientStanding> {
    // Workers registered before spec 0004 have no client: each is its own, untrusted.
    let row: Option<ClientStanding> = sqlx::query_as(
        "SELECT coalesce(c.id, w.id) AS id, coalesce(c.correct, 0) AS correct,
                coalesce(c.incorrect, 0) AS incorrect,
                coalesce(c.banned_at IS NOT NULL, false) AS banned, w.community
         FROM workers w LEFT JOIN clients c ON c.id = w.client_id WHERE w.id = $1",
    )
    .bind(worker_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.unwrap_or(ClientStanding {
        id: worker_id,
        correct: 0,
        incorrect: 0,
        banned: false,
        community: true,
    }))
}

/// Leases a unit to `worker_id`, or returns `None` if there is nothing for it (or its
/// client is banned).
///
/// Units are taken in job order. A unit stays claimable until enough copies are out
/// to reach its `target` number of results, so redundant copies run in parallel, and a
/// client never gets a unit it holds or has answered: one client cannot verify itself.
/// A client whose lease of a unit was released may get it again.
/// `SKIP LOCKED` lets concurrent claimers pass over rows another transaction is taking.
/// Sometimes the answer is a copy of an already verified unit instead (a honeypot), and
/// a trusted client may get a unit to compute alone (spec 0004).
///
/// A device works for its own network; when that has nothing pending and `lend` is set,
/// for the public network (spec 0010). Honeypots come from either, never from another
/// client's network. Program units of the public network go only to devices that allow
/// community programs (spec 0012).
pub async fn claim_unit(
    db: &PgPool,
    worker_id: Uuid,
    network_id: Uuid,
    lend: bool,
    cfg: &Config,
) -> sqlx::Result<Option<Claim>> {
    let mut tx = db.begin().await?;
    let client = client_of(&mut tx, worker_id).await?;
    if client.banned {
        return Ok(None);
    }
    let trusted = cfg.is_trusted(client.correct, client.incorrect);

    // A newcomer proves itself while there is no work too: that ends once it is trusted.
    if !trusted
        && fastrand::f64() < cfg.new_client_honeypot_rate
        && let Some(claim) = claim_honeypot(&mut tx, worker_id, client.id, network_id, cfg).await?
    {
        tx.commit().await?;
        return Ok(Some(claim));
    }

    let own_programs = network_id != PUBLIC_NETWORK || client.community;
    let mut unit = pending_unit(&mut tx, client.id, worker_id, network_id, own_programs).await?;
    if unit.is_none() && lend && network_id != PUBLIC_NETWORK {
        unit = pending_unit(
            &mut tx,
            client.id,
            worker_id,
            PUBLIC_NETWORK,
            client.community,
        )
        .await?;
    }
    // A trusted client is checked in place of real work only. Asked every few seconds, an idle
    // one would otherwise compute known answers for as long as it is connected.
    if trusted
        && unit.is_some()
        && fastrand::f64() < cfg.honeypot_rate
        && let Some(claim) = claim_honeypot(&mut tx, worker_id, client.id, network_id, cfg).await?
    {
        // The unit stays as it was, for the next device that asks.
        tx.commit().await?;
        return Ok(Some(claim));
    }
    if unit.is_none() {
        unit =
            straggling_unit(&mut tx, client.id, worker_id, network_id, own_programs, cfg).await?;
        if let Some(u) = &unit {
            tracing::info!(%worker_id, unit_id = %u.id, job_id = %u.job_id, "backup copy of a straggling unit");
        }
    }
    let Some(PendingUnit {
        id: unit_id,
        job_id,
        params: Kept(params),
        target,
        quorum,
    }) = unit
    else {
        return Ok(None);
    };

    let (active, results) = unit_copies(&mut tx, unit_id).await?;
    let solo = quorum > 1
        && trusted
        && active == 0
        && results == 0
        && target == quorum
        && fastrand::f64() >= cfg.spot_check_rate;
    if solo || active + results + 1 >= i64::from(target) {
        sqlx::query("UPDATE units SET status = 'leased' WHERE id = $1")
            .bind(unit_id)
            .execute(&mut *tx)
            .await?;
    }

    let (lease_id, expires_at) =
        insert_lease(&mut tx, unit_id, worker_id, cfg, false, solo).await?;

    let job_started: Option<JobRow> = sqlx::query_as(concat!(
        "UPDATE jobs SET status = 'running' WHERE id = $1 AND status = 'queued'
         RETURNING ",
        job_columns!(),
        ""
    ))
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let template = template_ref(&mut tx, job_id).await?;
    tx.commit().await?;

    Ok(Some(Claim {
        lease_id,
        unit_id,
        job_id,
        template,
        params,
        expires_at,
        job_started: job_started.map(Into::into),
    }))
}

/// How long the public network keeps a unit that only unproven devices gave back.
pub(super) const STRANGERS_GIVE_UP_HOURS: i32 = 24;
/// Results there that may disagree when too few are from proven devices.
pub(super) const STRANGERS_RESULTS: usize = 40;

/// A unit a client may take, with what deciding it needs.
#[derive(FromRow)]
struct PendingUnit {
    id: Uuid,
    job_id: Uuid,
    params: Kept,
    target: i32,
    quorum: i32,
}

/// Whether the device (`$2`, of client `$1`) may take unit `u` of job `j`; programs and
/// Python-test units only with `$4`, at most `$5` model units at once.
macro_rules! device_fits {
    () => {
        concat!(
            "
           -- Code written by others (a network's programs, Python tests: spec 0012,
           -- 0025) only where the device agreed to run it.
           -- (A timetable's newer rules, spec 0062, are nobody's code.)
           AND ((j.program_id IS NULL AND (j.needs IS NULL OR j.needs LIKE 'tt:%')) OR $4)
           -- A language model only for a device whose GPU can hold it (spec 0017).
           AND (j.min_gpu_buffer IS NULL OR j.min_gpu_buffer <=
                (SELECT w.max_buffer_size FROM workers w WHERE w.id = $2))
           -- Units that need a capability only for a device that has it (spec 0025).
           AND (j.needs IS NULL OR
                (SELECT w.capabilities FROM workers w WHERE w.id = $2) @> ARRAY[j.needs])
           -- A model's units no more at once than the device's model serves (spec 0025).
           AND (j.needs IS NULL OR j.needs NOT LIKE 'model:%' OR $5 > (
                SELECT count(*) FROM leases l
                JOIN units lu ON lu.id = l.unit_id JOIN jobs lj ON lj.id = lu.job_id
                WHERE l.worker_id = $2 AND l.completed_at IS NULL AND l.released_at IS NULL
                  AND lj.needs LIKE 'model:%'))
           -- A chat request another device should answer (spec 0027): only after its
           -- time, or once that device is gone or paused.
           AND (j.prefer_device IS NULL OR j.prefer_until < now()
                OR j.prefer_device = (SELECT w.device_id FROM workers w WHERE w.id = $2)
                OR NOT EXISTS (SELECT 1 FROM workers pw
                               JOIN devices pd ON pd.id = pw.device_id
                               WHERE pw.device_id = j.prefer_device
                                 AND pw.disconnected_at IS NULL AND NOT pd.paused))
           -- Nor for one that computes the job's model wrongly.
           AND NOT EXISTS (SELECT 1 FROM workers w WHERE w.id = $2 AND j.id = ANY(w.unfit_jobs))
           -- One answer from each client. An answer given to the unit as a known one decided
           -- nothing: once a ban reopens the unit, the device may be the only one left.
           AND NOT EXISTS (
               SELECT 1 FROM leases l JOIN workers w ON w.id = l.worker_id
               WHERE l.unit_id = u.id AND l.released_at IS NULL
                 AND NOT (l.honeypot AND l.completed_at IS NOT NULL)
                 AND (w.client_id = $1 OR l.worker_id = $2)
           )
           -- A device that just gave the unit back lets the others try it first (spec
           -- 0002): one broken device must not use up all of a unit's tries. In the public
           -- network an unproven one waits even when there is no other.
           AND (u.releases = 0 OR NOT EXISTS (
                   SELECT 1 FROM leases gl JOIN workers gw ON gw.id = gl.worker_id
                   WHERE gl.unit_id = u.id AND gl.released_at > now() - interval '1 minute'
                     AND gl.release_reason IN ('failed', 'invalid', 'expired', 'disconnected')
                     AND (gw.client_id = $1 OR gl.worker_id = $2))
                OR (NOT ",
            untried_device!(),
            " AND (NOT ",
            open_to_all!(),
            " OR EXISTS (SELECT 1 FROM clients c WHERE c.id = $1 AND ",
            proven!(),
            "))))"
        )
    };
}

const PENDING_UNIT: &str = concat!(
    "SELECT u.id, u.job_id, u.params, u.target, j.quorum FROM units u
     JOIN jobs j ON j.id = u.job_id
     WHERE u.network_id = $3 AND u.status = 'pending'",
    device_fits!(),
    "
     -- A chat request first: someone is waiting for it (spec 0027).
     ORDER BY j.template = 'chat' DESC, u.created_at, u.job_id, u.seq
     LIMIT 1
     FOR UPDATE OF u SKIP LOCKED"
);

/// A unit out on a device far slower than its job's pace, in a job with nothing pending
/// (spec 0029). `$6`: the least time out, in seconds.
///
/// Every idle device asks this every few seconds, so the steps are materialized: a job's pace
/// is worked out once, not for each of its late units, and only units that are due are looked
/// at further. Left to itself, PostgreSQL does so only once it has statistics, which a new
/// database does not have.
const STRAGGLING_UNIT: &str = concat!(
    "WITH out AS MATERIALIZED (
             SELECT l.unit_id, min(l.issued_at) AS since FROM leases l
             WHERE l.completed_at IS NULL AND l.released_at IS NULL AND NOT l.honeypot
             GROUP BY l.unit_id
             HAVING min(l.issued_at) < now() - make_interval(secs => $6)
         ), late AS MATERIALIZED (
             SELECT u.id, u.job_id, out.since FROM out JOIN units u ON u.id = out.unit_id
             WHERE u.network_id = $3 AND u.status = 'leased'
         ), tail AS MATERIALIZED (
             -- The job's pace: the median of some of its timed units.
             SELECT j.id, pace.median_ms
             FROM (SELECT DISTINCT job_id FROM late) of_late
             JOIN jobs j ON j.id = of_late.job_id
             CROSS JOIN LATERAL (
                 SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY t.elapsed_ms) AS median_ms,
                        count(*) AS timed
                 FROM (SELECT l.elapsed_ms FROM units tu JOIN leases l ON l.unit_id = tu.id
                       WHERE tu.job_id = j.id AND l.elapsed_ms IS NOT NULL AND NOT l.honeypot
                       ORDER BY tu.seq LIMIT 64) t
             ) pace
             WHERE j.status = 'running' AND pace.timed >= 3
               -- Its tail: nothing of it is waiting for a device.
               AND NOT EXISTS (SELECT 1 FROM units p WHERE p.job_id = j.id AND p.status = 'pending')
         ), due AS MATERIALIZED (
             SELECT late.id, late.since FROM late JOIN tail ON tail.id = late.job_id
             WHERE late.since < now() - make_interval(secs => 3 * tail.median_ms / 1000.0)
         )
         SELECT u.id, u.job_id, u.params, u.target, j.quorum FROM due
         JOIN units u ON u.id = due.id
         JOIN jobs j ON j.id = u.job_id
         WHERE u.status = 'leased' AND j.status = 'running'
           -- No backup out yet: no more copies than the unit needs.
           AND (SELECT count(*) FROM leases l
                WHERE l.unit_id = u.id AND NOT l.honeypot AND l.released_at IS NULL
                  AND (l.completed_at IS NULL OR l.verdict IS NULL)) <= u.target",
    device_fits!(),
    "
         ORDER BY due.since
         LIMIT 1
         FOR UPDATE OF u SKIP LOCKED"
);

/// The next pending unit of `network_id` this client may take, locked; program and
/// Python-test units only with `programs`.
async fn pending_unit(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    worker_id: Uuid,
    network_id: Uuid,
    programs: bool,
) -> sqlx::Result<Option<PendingUnit>> {
    sqlx::query_as(PENDING_UNIT)
        .bind(client_id)
        .bind(worker_id)
        .bind(network_id)
        .bind(programs)
        .bind(protocol::templates::code::SLOTS)
        .fetch_optional(&mut **tx)
        .await
}

/// A unit of `network_id` held up on a slow device that this one may back up, locked
/// (spec 0029).
async fn straggling_unit(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    worker_id: Uuid,
    network_id: Uuid,
    programs: bool,
    cfg: &Config,
) -> sqlx::Result<Option<PendingUnit>> {
    sqlx::query_as(STRAGGLING_UNIT)
        .bind(client_id)
        .bind(worker_id)
        .bind(network_id)
        .bind(programs)
        .bind(protocol::templates::code::SLOTS)
        .bind(cfg.straggler_after.as_secs_f64())
        .fetch_optional(&mut **tx)
        .await
}

/// A copy of a unit verified in a finished job of this network or the public one, as
/// long as this client has not answered it.
async fn claim_honeypot(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
    client_id: Uuid,
    network_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Option<Claim>> {
    // A few random picks: a client that has answered many of the known units would
    // otherwise rarely be given one.
    let mut unit = None;
    for _ in 0..HONEYPOT_PICKS {
        unit = pick_honeypot(tx, worker_id, client_id, network_id).await?;
        if unit.is_some() {
            break;
        }
    }
    let Some((unit_id, job_id, Kept(params))) = unit else {
        return Ok(None);
    };
    let template = template_ref(tx, job_id).await?;
    if template.sha256.is_empty() {
        // The job's template is no longer registered.
        return Ok(None);
    }
    let (lease_id, expires_at) = insert_lease(tx, unit_id, worker_id, cfg, true, false).await?;
    Ok(Some(Claim {
        lease_id,
        unit_id,
        job_id,
        template,
        params,
        expires_at,
        job_started: None,
    }))
}

const HONEYPOT_PICKS: usize = 4;
/// Units looked through from the drawn one on, for one that was verified: among trusted
/// clients a tenth are (`spot_check_rate`).
const HONEYPOT_REACH: i32 = 32;

/// A random verified unit of a random finished job that this client has not answered.
/// Only jobs computed with today's kernels qualify: a known answer from another kernel
/// would fail honest workers.
async fn pick_honeypot(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
    client_id: Uuid,
    network_id: Uuid,
) -> sqlx::Result<Option<(Uuid, Uuid, Kept)>> {
    sqlx::query_as(
        // A number is drawn once, with the job: a random() in the join condition would be
        // drawn again for every unit of the job, scanning them all and matching none or
        // several.
        "SELECT u.id, j.id, u.params
         -- A thinned job (spec 0039) has only every kept_every-th unit left.
         FROM (SELECT id, kept_every, floor(random() * ceil(units_total::float8 / kept_every))::int
                              * kept_every AS seq
               FROM jobs WHERE status = 'done' AND template_sha256 = ANY($3)
                 AND network_id = ANY($4)
                 -- Not language models: an honest device on another kind of GPU may
                 -- choose a different token at a near-tie, and a wrong answer to a
                 -- known unit bans (spec 0017, phase 3; a model's code, spec 0025).
                 AND template NOT IN ('ai', 'asr', 'code', 'chat')
                 -- A job of single results: nobody checked them.
                 AND quorum > 1
                 -- A known unit that needs a capability only for a device that has it.
                 AND (needs IS NULL OR
                      (SELECT w.capabilities FROM workers w WHERE w.id = $2) @> ARRAY[needs])
               ORDER BY random() LIMIT 1) j
         -- The first unit from that number on that two clients in good standing answered
         -- alike. Most units of a trusted client were done by it alone (spec 0004): were
         -- one made up, honest devices would be banned for the right answer.
         CROSS JOIN LATERAL (
             SELECT k.id, k.params FROM units k
             WHERE k.job_id = j.id AND k.status = 'done'
               AND k.seq >= j.seq AND k.seq < j.seq + $5 * j.kept_every
               AND (SELECT count(DISTINCT w.client_id) FROM leases l
                    JOIN workers w ON w.id = l.worker_id
                    JOIN clients c ON c.id = w.client_id
                    WHERE l.unit_id = k.id AND NOT l.honeypot
                      AND l.verdict IN ('agreed', 'trusted') AND c.banned_at IS NULL) > 1
               AND NOT EXISTS (
                   SELECT 1 FROM leases l JOIN workers w ON w.id = l.worker_id
                   WHERE l.unit_id = k.id AND l.released_at IS NULL
                     AND (w.client_id = $1 OR l.worker_id = $2))
             ORDER BY k.seq LIMIT 1
         ) u",
    )
    .bind(client_id)
    .bind(worker_id)
    .bind(templates::current_hashes())
    .bind([network_id, PUBLIC_NETWORK])
    .bind(HONEYPOT_REACH)
    .fetch_optional(&mut **tx)
    .await
}

async fn insert_lease(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
    worker_id: Uuid,
    cfg: &Config,
    honeypot: bool,
    solo: bool,
) -> sqlx::Result<(Uuid, OffsetDateTime)> {
    let lease_id = Uuid::now_v7();
    let expires_at = sqlx::query_scalar(
        "INSERT INTO leases (id, unit_id, worker_id, expires_at, honeypot, solo)
         VALUES ($1, $2, $3, now() + $4, $5, $6)
         RETURNING expires_at",
    )
    .bind(lease_id)
    .bind(unit_id)
    .bind(worker_id)
    .bind(cfg.lease_ttl)
    .bind(honeypot)
    .bind(solo)
    .fetch_one(&mut **tx)
    .await?;
    Ok((lease_id, expires_at))
}

/// The code a worker must run for the job's units: today's kernel of its template, or
/// the module of its program. Empty for a template no longer registered.
async fn template_ref(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
) -> sqlx::Result<TemplateRef> {
    let (id, version, stored): (String, i32, Option<String>) = sqlx::query_as(
        "SELECT template, template_version, template_sha256 FROM jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&mut **tx)
    .await?;
    let sha256 = match templates::get(&id) {
        Some(t) => t.sha256.clone().or(stored).unwrap_or_default(),
        None => String::new(),
    };
    Ok(TemplateRef {
        id,
        version: version as u32,
        sha256,
    })
}

/// Copies of a unit still out, and results that still count towards deciding it
/// (undecided, not from a banned client).
pub(super) async fn unit_copies(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as(
        "SELECT
             count(*) FILTER (WHERE l.completed_at IS NULL AND l.released_at IS NULL),
             count(*) FILTER (WHERE l.completed_at IS NOT NULL AND l.verdict IS NULL
                                    AND c.banned_at IS NULL)
         FROM leases l
         JOIN workers w ON w.id = l.worker_id
         LEFT JOIN clients c ON c.id = w.client_id
         WHERE l.unit_id = $1 AND NOT l.honeypot",
    )
    .bind(unit_id)
    .fetch_one(&mut **tx)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Devices with nothing to do ask every two seconds, each looking through all late units:
    /// what one look reads must not be the job's pace again for every one of them.
    #[sqlx::test(migrator = "crate::MIGRATOR")]
    async fn many_late_units_are_looked_through_cheaply(db: PgPool) {
        let params = json!({ "units": 400, "samples_per_unit": 10, "seed": 1 });
        let t = templates::get(protocol::templates::pi::ID).unwrap();
        let units = t.template.split(&params).unwrap();
        let job = create_job(&db, NewJob::new(PUBLIC_NETWORK, t, &params, units, 1))
            .await
            .unwrap();
        // 100 units done in 30 s each; 300 out for a minute, which is not yet three times that.
        for statement in [
            "INSERT INTO workers (id, backend, vendor, architecture, client_version)
             SELECT gen_random_uuid(), 'native', 'test', 'test', 'test' FROM generate_series(1, 300)",
            "UPDATE jobs SET status = 'running', units_done = 100",
            "UPDATE units SET status = CASE WHEN seq < 100 THEN 'done' ELSE 'leased' END",
            "INSERT INTO leases (id, unit_id, worker_id, issued_at, expires_at, completed_at, elapsed_ms, verdict)
             SELECT gen_random_uuid(), u.id, (SELECT id FROM workers LIMIT 1), now() - interval '2 minutes',
                    now(), now() - interval '1 minute', 30000, 'agreed'
             FROM units u WHERE u.seq < 100",
            "INSERT INTO leases (id, unit_id, worker_id, issued_at, expires_at)
             SELECT gen_random_uuid(), u.id, w.id, now() - interval '1 minute', now() + interval '1 minute'
             FROM (SELECT id, row_number() OVER (ORDER BY seq) AS n FROM units WHERE seq >= 100) u
             JOIN (SELECT id, row_number() OVER (ORDER BY id) AS n FROM workers) w
               ON w.n = u.n",
        ] {
            sqlx::query(statement).execute(&db).await.unwrap();
        }
        // A new database, whose tables nobody has analyzed yet, and a settled one.
        for settled in [false, true] {
            if settled {
                sqlx::query("ANALYZE").execute(&db).await.unwrap();
            }
            let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {STRAGGLING_UNIT}"
            )))
            .bind(Uuid::now_v7())
            .bind(Uuid::now_v7())
            .bind(PUBLIC_NETWORK)
            .bind(true)
            .bind(protocol::templates::code::SLOTS)
            .bind(10.0)
            .fetch_one(&db)
            .await
            .unwrap();
            let top = &plan[0]["Plan"];
            assert_eq!(
                top["Actual Rows"].as_f64(),
                Some(0.0),
                "none is late enough"
            );
            let read = top["Shared Hit Blocks"].as_u64().unwrap()
                + top["Shared Read Blocks"].as_u64().unwrap();
            println!(
                "settled {settled}: {read} pages, {} ms",
                plan[0]["Execution Time"]
            );
            assert!(read < 2_000, "{read} pages read (settled: {settled})");
        }
        assert_eq!(job.units_total, 400);
    }
}
