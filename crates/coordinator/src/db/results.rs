//! What a returned result does: the vote on a unit, trust, bans, and finishing a job.

use super::*;

#[derive(Debug)]
pub enum Completion {
    /// The result was recorded; the unit waits for more results to compare with.
    Recorded,
    /// This result decided the unit. `output` is the accepted one; `agreed` says
    /// whether this worker's result was among those that agreed.
    Decided {
        job_id: Uuid,
        /// The job's network, whose dashboards hear about the unit.
        network_id: Uuid,
        unit_id: Uuid,
        unit_params: Value,
        output: Value,
        agreed: bool,
        units_done: u32,
        units_total: u32,
        /// Present when this completion finished the job.
        job_finished: Option<JobSummary>,
        /// The job that finishing it created (spec 0025: the checks of written code).
        job_created: Option<Box<JobSummary>>,
        /// Clients this completion got banned, and what that reopened.
        bans: Bans,
    },
    /// The results disagree; the unit asks one more client to break the tie.
    Disputed { bans: Bans },
    /// The results never agreed: the unit and its job failed.
    Unresolved { job: Option<JobSummary> },
    /// A copy of a verified unit; `correct` says whether the result matched.
    Honeypot { correct: bool, bans: Bans },
    /// The unit was already decided; the result only counted for reputation.
    Late { agreed: bool, bans: Bans },
    /// The lease is unknown, not owned by this worker, or no longer active.
    StaleLease,
    /// The output failed template validation; the unit was returned to the queue
    /// (or, released too often, failed its job).
    InvalidOutput {
        reason: String,
        released: Released,
        bans: Bans,
    },
}

/// A client banned for wrong results (spec 0004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ban {
    pub client_id: Uuid,
    /// Wrong results it returned, known answers included.
    pub wrong_results: u32,
    /// Units it had helped decide that go back to the queue.
    pub units_redone: u32,
}

/// Bans caused by one completion, and the jobs whose units they reopened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bans {
    pub clients: Vec<Ban>,
    pub reopened_jobs: Vec<Uuid>,
}

impl Bans {
    fn extend(&mut self, other: Bans) {
        self.clients.extend(other.clients);
        for job in other.reopened_jobs {
            if !self.reopened_jobs.contains(&job) {
                self.reopened_jobs.push(job);
            }
        }
    }
}

impl Completion {
    /// Whether the worker is told its result was accepted. Honeypots always say yes,
    /// so they cannot be told apart from real work.
    pub fn accepted(&self) -> bool {
        match self {
            Self::Recorded | Self::Disputed { .. } | Self::Honeypot { .. } => true,
            Self::Decided { agreed, .. } | Self::Late { agreed, .. } => *agreed,
            Self::Unresolved { .. } | Self::StaleLease | Self::InvalidOutput { .. } => false,
        }
    }

    /// Clients this completion got banned, and the jobs whose results that reopened.
    pub fn bans(&self) -> Option<&Bans> {
        match self {
            Self::Decided { bans, .. }
            | Self::Disputed { bans }
            | Self::Honeypot { bans, .. }
            | Self::Late { bans, .. }
            | Self::InvalidOutput { bans, .. } => Some(bans),
            _ => None,
        }
    }

    /// Jobs whose accepted results were reopened by a ban in this completion.
    pub fn reopened(&self) -> &[Uuid] {
        self.bans().map_or(&[], |b| &b.reopened_jobs)
    }
}

/// A lease that can still be completed, with what deciding its unit needs.
#[derive(FromRow)]
struct ActiveLease {
    lease_id: Uuid,
    unit_id: Uuid,
    job_id: Uuid,
    network_id: Uuid,
    template: String,
    job_params: Kept,
    params: Kept,
    honeypot: bool,
    solo: bool,
    quorum: i32,
}

/// A well-formed answer to a lease, ready to be counted.
struct Answer<'a> {
    lease: ActiveLease,
    template: &'static templates::Registered,
    output: &'a Value,
}

/// Records a worker's result for a lease and, when enough results are in, decides the
/// unit (spec 0004). The unit row lock serialises completions of one unit; the job row
/// lock serialises progress, so exactly one completion finishes and aggregates the job.
pub async fn complete_lease(
    db: &PgPool,
    worker_id: Uuid,
    lease_id: Uuid,
    output: &Value,
    elapsed_ms: u32,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let mut tx = db.begin().await?;
    let Some(lease) = active_lease(&mut tx, worker_id, lease_id).await? else {
        return Ok(Completion::StaleLease);
    };
    let client = client_of(&mut tx, worker_id).await?;
    let completion = match check_output(&mut tx, &lease, output).await? {
        Err(reason) => refuse(&mut tx, lease_id, client.id, reason, cfg).await?,
        Ok(template) => {
            let answer = Answer {
                lease,
                template,
                output,
            };
            store_answer(&mut tx, &answer, elapsed_ms).await?;
            count_answer(&mut tx, answer, cfg).await?
        }
    };
    tx.commit().await?;
    Ok(completion)
}

/// The lease, locked, if this worker still holds it and its job still wants results.
async fn active_lease(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
    lease_id: Uuid,
) -> sqlx::Result<Option<ActiveLease>> {
    sqlx::query_as(
        "SELECT l.id AS lease_id, u.id AS unit_id, u.job_id, j.network_id, j.template,
                j.params AS job_params, u.params, l.honeypot, l.solo, j.quorum
         FROM leases l
         JOIN units u ON u.id = l.unit_id
         JOIN jobs j ON j.id = u.job_id
         WHERE l.id = $1 AND l.worker_id = $2
           AND l.completed_at IS NULL AND l.released_at IS NULL
           AND (l.honeypot OR j.status IN ('queued', 'running'))
         FOR UPDATE OF l",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_optional(&mut **tx)
    .await
}

/// The lease's template, if `output` is something it could return; otherwise why not.
async fn check_output(
    tx: &mut Transaction<'_, Postgres>,
    lease: &ActiveLease,
    output: &Value,
) -> sqlx::Result<Result<&'static templates::Registered, String>> {
    let Some(template) = templates::get(&lease.template) else {
        return Ok(Err(format!("unknown template {}", lease.template)));
    };
    load_template_blob(tx, template.template, &lease.job_params.0).await?;
    Ok(template
        .template
        .check_output(&lease.job_params.0, &lease.params.0, output)
        .map(|()| template))
}

/// A malformed output: the unit goes back to the queue, and it counts against the client.
async fn refuse(
    tx: &mut Transaction<'_, Postgres>,
    lease_id: Uuid,
    client_id: Uuid,
    reason: String,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let released = release_leases(tx, &[lease_id], ReleaseReason::Invalid, cfg).await?;
    let change = Standing {
        incorrect: 1,
        ..Standing::default()
    };
    let bans = adjust_client(tx, client_id, change, cfg).await?;
    Ok(Completion::InvalidOutput {
        reason,
        released,
        bans,
    })
}

async fn store_answer(
    tx: &mut Transaction<'_, Postgres>,
    answer: &Answer<'_>,
    elapsed_ms: u32,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE leases SET completed_at = now(), output = $2, elapsed_ms = $3 WHERE id = $1",
    )
    .bind(answer.lease.lease_id)
    .bind(Json(seal::json(answer.lease.network_id, answer.output)))
    .bind(elapsed_ms as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Locks the unit and sees what a stored answer does for it: a check of the client
/// alone, a decision by itself, or a vote among others.
async fn count_answer(
    tx: &mut Transaction<'_, Postgres>,
    answer: Answer<'_>,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let (status, accepted, target, seq): (String, Option<Kept>, i32, i32) =
        sqlx::query_as("SELECT status, output, target, seq FROM units WHERE id = $1 FOR UPDATE")
            .bind(answer.lease.unit_id)
            .fetch_one(&mut **tx)
            .await?;
    if answer.lease.honeypot || status == "done" {
        return match accepted {
            Some(Kept(known)) => compare_with_known(tx, &answer, &known, cfg).await,
            None => Ok(Completion::StaleLease),
        };
    }
    if status == "failed" {
        return Ok(Completion::StaleLease);
    }
    // A trusted client's solo unit, or no verification at all: one result decides.
    if answer.lease.solo || answer.lease.quorum <= 1 {
        let verdict = [(answer.lease.lease_id, "trusted")];
        let bans = record_verdicts(tx, &verdict, cfg).await?;
        return decide(
            tx,
            answer.template,
            answer.lease.job_id,
            answer.lease.unit_id,
            answer.lease.params.0,
            answer.output.clone(),
            true,
            bans,
        )
        .await;
    }
    vote(tx, answer, target, seq, cfg).await
}

/// A honeypot, or a result for a unit that others already decided: compared with the
/// known output, for reputation only.
async fn compare_with_known(
    tx: &mut Transaction<'_, Postgres>,
    answer: &Answer<'_>,
    known: &Value,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let (lease, template) = (&answer.lease, answer.template.template);
    let agreed = template.agree(&lease.params.0, answer.output, known);
    let verdict = match (lease.honeypot, agreed) {
        (true, true) => "honeypot_ok",
        (true, false) => "honeypot_bad",
        // Where nothing is compared (a model's code, a chat), a late result is
        // neither right nor wrong: another device was simply first (spec 0029).
        (false, _) if template.fixed_quorum() == Some(1) => "superseded",
        (false, true) => "agreed",
        (false, false) => "disagreed",
    };
    let bans = record_verdicts(tx, &[(lease.lease_id, verdict)], cfg).await?;
    Ok(if lease.honeypot {
        Completion::Honeypot {
            correct: agreed,
            bans,
        }
    } else {
        Completion::Late {
            agreed: agreed || verdict == "superseded",
            bans,
        }
    })
}

/// Decides the unit if enough of its results agree. If they do not, asks one more
/// client, or gives the unit up after too many.
async fn vote(
    tx: &mut Transaction<'_, Postgres>,
    answer: Answer<'_>,
    target: i32,
    seq: i32,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let Answer {
        lease, template, ..
    } = answer;
    let quorum = lease.quorum as usize;
    // The last: whether it counts towards giving the unit up.
    let results: Vec<(Uuid, Kept, bool)> = sqlx::query_as(concat!(
        "SELECT l.id, l.output, NOT ",
        open_to_all!(),
        " OR coalesce(",
        proven!(),
        ", false)
         FROM leases l
         JOIN units u ON u.id = l.unit_id
         JOIN workers w ON w.id = l.worker_id
         LEFT JOIN clients c ON c.id = w.client_id
         WHERE l.unit_id = $1 AND l.completed_at IS NOT NULL AND l.verdict IS NULL
           AND NOT l.honeypot AND c.banned_at IS NULL
         ORDER BY l.completed_at, l.id"
    ))
    .bind(lease.unit_id)
    .fetch_all(&mut **tx)
    .await?;
    if results.len() < quorum {
        update_assignment(tx, lease.unit_id, target).await?;
        return Ok(Completion::Recorded);
    }

    let (best, group) = largest_agreement(results.len(), |i, j| {
        template
            .template
            .agree(&lease.params.0, &results[i].1.0, &results[j].1.0)
    });
    if group.len() >= quorum {
        let verdict = |i: usize| {
            if group.contains(&i) {
                "agreed"
            } else {
                "disagreed"
            }
        };
        let verdicts: Vec<(Uuid, &str)> = results
            .iter()
            .enumerate()
            .map(|(i, (id, _, _))| (*id, verdict(i)))
            .collect();
        let agreed = verdicts.contains(&(lease.lease_id, "agreed"));
        let bans = record_verdicts(tx, &verdicts, cfg).await?;
        return decide(
            tx,
            template,
            lease.job_id,
            lease.unit_id,
            lease.params.0,
            results[best].1.0.clone(),
            agreed,
            bans,
        )
        .await;
    }

    let counted = results.iter().filter(|r| r.2).count();
    if counted >= quorum + cfg.max_extra_results as usize || results.len() >= STRANGERS_RESULTS {
        let error = format!(
            "results for unit {seq} never agreed ({} results)",
            results.len()
        );
        let job = fail_job(tx, lease.job_id, &error).await?;
        return Ok(Completion::Unresolved { job });
    }
    // No agreement yet: ask one more client.
    let target = results.len() as i32 + 1;
    sqlx::query("UPDATE units SET target = $2 WHERE id = $1")
        .bind(lease.unit_id)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    update_assignment(tx, lease.unit_id, target).await?;
    Ok(Completion::Disputed {
        bans: Bans::default(),
    })
}

/// Among `n` results (at least one), the one most others agree with, and all that do.
/// The earliest wins ties.
fn largest_agreement(n: usize, agree: impl Fn(usize, usize) -> bool) -> (usize, Vec<usize>) {
    (0..n)
        .map(|i| (i, (0..n).filter(|&j| agree(i, j)).collect::<Vec<_>>()))
        .max_by_key(|(i, group)| (group.len(), std::cmp::Reverse(*i)))
        .expect("at least one result")
}

/// Marks an undecided unit `leased` when enough copies are out to reach `target`
/// results, and `pending` (claimable) otherwise.
async fn update_assignment(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
    target: i32,
) -> sqlx::Result<()> {
    let (active, results) = unit_copies(tx, unit_id).await?;
    let status = if active + results >= i64::from(target) {
        "leased"
    } else {
        "pending"
    };
    sqlx::query("UPDATE units SET status = $2 WHERE id = $1 AND status IN ('pending', 'leased')")
        .bind(unit_id)
        .bind(status)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The first result of a unit that no other device has checked.
#[derive(FromRow)]
struct WaitingResult {
    unit_id: Uuid,
    unit_params: Kept,
    lease_id: Uuid,
    worker_id: Uuid,
    output: Kept,
    template: String,
}

/// An owner accepts, for every unit of `job_id` that holds a result and waits for a second
/// device to check it, that result as it stands (spec 0018). Each unit is decided as a
/// trusted client's solo unit is: the lease's verdict is `trusted`, which does not count
/// towards anyone's reputation. Units without any result are left alone. Returns, for each
/// unit decided, the worker whose result was taken and the completion to announce.
pub async fn accept_unchecked(
    db: &PgPool,
    job_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Vec<(Uuid, Completion)>> {
    let mut decided = Vec::new();
    loop {
        let mut tx = db.begin().await?;
        let waiting: Option<WaitingResult> = sqlx::query_as(
            "SELECT u.id AS unit_id, u.params AS unit_params, l.id AS lease_id, l.worker_id,
                    l.output, j.template
             FROM units u
             JOIN jobs j ON j.id = u.job_id
             JOIN LATERAL (
                 SELECT l.id, l.worker_id, l.output FROM leases l
                 JOIN workers w ON w.id = l.worker_id
                 LEFT JOIN clients c ON c.id = w.client_id
                 WHERE l.unit_id = u.id AND l.completed_at IS NOT NULL
                   AND l.verdict IS NULL AND NOT l.honeypot AND c.banned_at IS NULL
                 ORDER BY l.completed_at, l.id
                 LIMIT 1
             ) l ON true
             WHERE u.job_id = $1 AND u.status IN ('pending', 'leased')
               AND j.status IN ('queued', 'running')
             LIMIT 1
             FOR UPDATE OF u",
        )
        .bind(job_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(WaitingResult {
            unit_id,
            unit_params: Kept(unit_params),
            lease_id,
            worker_id,
            output: Kept(output),
            template: template_id,
        }) = waiting
        else {
            return Ok(decided);
        };
        let Some(template) = templates::get(&template_id) else {
            return Ok(decided);
        };
        let bans = record_verdicts(&mut tx, &[(lease_id, "trusted")], cfg).await?;
        let completion = decide(
            &mut tx,
            template,
            job_id,
            unit_id,
            unit_params,
            output,
            true,
            bans,
        )
        .await?;
        tx.commit().await?;
        decided.push((worker_id, completion));
    }
}

/// Accepts `output` for the unit and counts it towards the job; the completion that
/// counts the last unit aggregates the job.
#[allow(clippy::too_many_arguments)]
async fn decide(
    tx: &mut Transaction<'_, Postgres>,
    template: &templates::Registered,
    job_id: Uuid,
    unit_id: Uuid,
    unit_params: Value,
    output: Value,
    agreed: bool,
    bans: Bans,
) -> sqlx::Result<Completion> {
    let (units_done, units_total, Kept(job_params), network_id): (i32, i32, Kept, Uuid) =
        sqlx::query_as(
            "UPDATE jobs SET units_done = units_done + 1 WHERE id = $1
             RETURNING units_done, units_total, params, network_id",
        )
        .bind(job_id)
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("UPDATE units SET status = 'done', output = $2 WHERE id = $1")
        .bind(unit_id)
        .bind(Json(seal::json(network_id, &output)))
        .execute(&mut **tx)
        .await?;

    let mut job_created = None;
    let job_finished = if units_done == units_total {
        load_template_blob(tx, template.template, &job_params).await?;
        let outputs: Vec<Kept> =
            sqlx::query_scalar("SELECT output FROM units WHERE job_id = $1 ORDER BY seq")
                .bind(job_id)
                .fetch_all(&mut **tx)
                .await?;
        let outputs: Vec<Value> = outputs.into_iter().map(|j| j.0).collect();
        let (status, mut result, error) = match template.template.aggregate(&job_params, &outputs) {
            Ok(result) => ("done", Some(result), None),
            Err(e) => {
                tracing::error!(%job_id, error = %e, "aggregation failed");
                ("failed", None, Some(format!("aggregation failed: {e}")))
            }
        };
        if let Some(result) = &mut result {
            job_created = follow_up(tx, template, job_id, &job_params, result).await?;
        }
        let row: JobRow = sqlx::query_as(concat!(
            "UPDATE jobs SET status = $2, result = $3, error = $4, finished_at = now()
             WHERE id = $1 RETURNING ",
            job_columns!(),
            ""
        ))
        .bind(job_id)
        .bind(status)
        .bind(result.as_ref().map(|r| Json(seal::json(network_id, r))))
        .bind(error)
        .fetch_one(&mut **tx)
        .await?;
        Some(row.into())
    } else {
        None
    };

    Ok(Completion::Decided {
        job_id,
        network_id,
        unit_id,
        unit_params,
        output,
        agreed,
        units_done: units_done as u32,
        units_total: units_total as u32,
        job_finished,
        job_created,
        bans,
    })
}

/// The follow-up of a finished job, created in the same network with the quorum the job
/// was given; its id goes into the job's result as `check_job`.
async fn follow_up(
    tx: &mut Transaction<'_, Postgres>,
    template: &templates::Registered,
    job_id: Uuid,
    job_params: &Value,
    result: &mut Value,
) -> sqlx::Result<Option<Box<JobSummary>>> {
    let Some((next, params)) = template.template.follow_up(job_params, result) else {
        return Ok(None);
    };
    let Some(next) = templates::get(next) else {
        tracing::error!(%job_id, template = next, "follow-up of an unknown template");
        return Ok(None);
    };
    let units = match next.template.split(&params) {
        Ok(units) => units,
        Err(e) => {
            tracing::error!(%job_id, error = %e, "the follow-up job is invalid");
            return Ok(None);
        }
    };
    let (network_id, owner_network_id, quorum): (Uuid, Option<Uuid>, Option<i32>) = sqlx::query_as(
        "SELECT network_id, owner_network_id, follow_up_quorum FROM jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&mut **tx)
    .await?;
    let stored = next.template.stored_params(&params);
    let job = insert_job(
        tx,
        NewJob {
            owner_network_id,
            ..NewJob::new(
                network_id,
                next,
                &stored,
                units,
                quorum.unwrap_or(1).max(1) as u32,
            )
        },
    )
    .await?;
    if let Some(r) = result.as_object_mut() {
        r.insert("check_job".into(), Value::String(job.id.to_string()));
    }
    tracing::info!(%job_id, follow_up = %job.id, template = next.template.id(), "follow-up job created");
    Ok(Some(Box::new(job.into())))
}

/// The error of a job its organiser stopped.
pub const CANCELLED: &str = "cancelled";

/// Stops a queued or running job: no more of its units are handed out, and results
/// still in flight are ignored. Returns the job as it now is, or `None` if there is no
/// such job; a finished job stays as it was.
pub async fn cancel_job(db: &PgPool, job_id: Uuid) -> sqlx::Result<Option<JobSummary>> {
    let cancelled = retrying(|| async {
        let mut tx = db.begin().await?;
        let cancelled = fail_job(&mut tx, job_id, CANCELLED).await?;
        tx.commit().await?;
        Ok(cancelled)
    })
    .await?;
    match cancelled {
        Some(job) => Ok(Some(job)),
        None => get_job(db, job_id).await,
    }
}

/// Fails a running job and stops handing out its units. The units come first, as when a
/// result is recorded: taking the job first would deadlock with a result on its way in.
pub(super) async fn fail_job(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
    error: &str,
) -> sqlx::Result<Option<JobSummary>> {
    // Results still in flight become stale.
    sqlx::query(
        "UPDATE units SET status = 'failed'
         WHERE job_id = $1 AND status IN ('pending', 'leased')
           AND EXISTS (SELECT 1 FROM jobs WHERE id = $1 AND status IN ('queued', 'running'))",
    )
    .bind(job_id)
    .execute(&mut **tx)
    .await?;
    let job: Option<JobRow> = sqlx::query_as(concat!(
        "UPDATE jobs SET status = 'failed', error = $2, finished_at = now()
         WHERE id = $1 AND status IN ('queued', 'running')
         RETURNING ",
        job_columns!(),
        ""
    ))
    .bind(job_id)
    .bind(error)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(job.map(Into::into))
}

/// Stores verdicts on leases and updates their clients' reputation. Returns the bans
/// this caused.
async fn record_verdicts(
    tx: &mut Transaction<'_, Postgres>,
    verdicts: &[(Uuid, &str)],
    cfg: &Config,
) -> sqlx::Result<Bans> {
    let ids: Vec<Uuid> = verdicts.iter().map(|(id, _)| *id).collect();
    let values: Vec<String> = verdicts.iter().map(|(_, v)| (*v).to_owned()).collect();
    let per_client: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "WITH v AS (
             UPDATE leases l SET verdict = x.verdict
             FROM unnest($1::uuid[], $2::text[]) AS x(id, verdict)
             WHERE l.id = x.id
             RETURNING l.worker_id, x.verdict
         )
         SELECT w.client_id,
                count(*) FILTER (WHERE v.verdict IN ('agreed', 'honeypot_ok')),
                count(*) FILTER (WHERE v.verdict IN ('disagreed', 'honeypot_bad')),
                count(*) FILTER (WHERE v.verdict = 'honeypot_bad')
         FROM v JOIN workers w ON w.id = v.worker_id
         WHERE w.client_id IS NOT NULL
         GROUP BY w.client_id",
    )
    .bind(&ids)
    .bind(&values)
    .fetch_all(&mut **tx)
    .await?;
    let mut bans = Bans::default();
    for (client_id, correct, incorrect, honeypot_failures) in per_client {
        if correct > 0 || incorrect > 0 {
            let change = Standing {
                correct: correct as i32,
                incorrect: incorrect as i32,
                honeypot_failures: honeypot_failures as i32,
            };
            bans.extend(adjust_client(tx, client_id, change, cfg).await?);
        }
    }
    Ok(bans)
}

/// Changes to a client's record.
#[derive(Default)]
struct Standing {
    correct: i32,
    incorrect: i32,
    honeypot_failures: i32,
}

/// Adds to a client's counts of correct and incorrect results and bans it if it falls
/// below the bar. Returns the ban, if any, and what it reopened (see
/// [`reopen_after_ban`]).
async fn adjust_client(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    change: Standing,
    cfg: &Config,
) -> sqlx::Result<Bans> {
    let row: Option<(i32, i32, i32, bool)> = sqlx::query_as(
        "UPDATE clients SET correct = correct + $2, incorrect = incorrect + $3,
                            honeypot_failures = honeypot_failures + $4
         WHERE id = $1 RETURNING correct, incorrect, honeypot_failures, banned_at IS NOT NULL",
    )
    .bind(client_id)
    .bind(change.correct)
    .bind(change.incorrect)
    .bind(change.honeypot_failures)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((correct, incorrect, honeypot_failures, banned)) = row else {
        return Ok(Bans::default());
    };
    if banned || !cfg.should_ban(correct, incorrect, honeypot_failures) {
        return Ok(Bans::default());
    }
    sqlx::query("UPDATE clients SET banned_at = now() WHERE id = $1")
        .bind(client_id)
        .execute(&mut **tx)
        .await?;
    tracing::warn!(%client_id, correct, incorrect, honeypot_failures, "client banned");

    let (reopened_jobs, units_redone) = reopen_after_ban(tx, client_id, cfg).await?;
    Ok(Bans {
        clients: vec![Ban {
            client_id,
            wrong_results: incorrect as u32,
            units_redone,
        }],
        reopened_jobs,
    })
}

/// Undoes what a banned client's results decided in jobs running or done: every unit it
/// helped decide (alone, or by agreeing) that no longer has its job's quorum of agreeing
/// results from clients in good standing goes back to the queue, and a done job runs
/// again until they are decided anew. The other clients' verdicts on those units are
/// reversed, since they were measured against a result that may be wrong: their
/// results count again in the new decision, and answers to the unit as a known-answer
/// unit (which compared them with that result) no longer count for or against them.
/// This is what limits colluding cheaters: what they got accepted before being caught
/// is redone, also when the job had already finished.
///
/// Reverses the verdicts of others than `client_id` on these units; their results count
/// again, and their answers to them as known-answer units count neither way. A ban that
/// no longer holds without those verdicts is lifted.
async fn take_back_verdicts(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    units: &[Uuid],
    cfg: &Config,
) -> sqlx::Result<()> {
    // RETURNING shows rows after the update, so the old verdicts are read first.
    let reversed: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "WITH old AS (
             SELECT l.id, w.client_id, l.verdict
             FROM leases l
             JOIN workers w ON w.id = l.worker_id
             JOIN clients c ON c.id = w.client_id
             WHERE l.unit_id = ANY($1) AND c.id <> $2
               AND l.verdict IN ('agreed', 'disagreed', 'honeypot_ok', 'honeypot_bad')
             FOR UPDATE OF l
         ), r AS (
             UPDATE leases SET verdict = NULL FROM old WHERE leases.id = old.id
             RETURNING old.client_id, old.verdict
         )
         SELECT client_id,
                count(*) FILTER (WHERE verdict IN ('agreed', 'honeypot_ok')),
                count(*) FILTER (WHERE verdict IN ('disagreed', 'honeypot_bad')),
                count(*) FILTER (WHERE verdict = 'honeypot_bad')
         FROM r GROUP BY client_id",
    )
    .bind(units)
    .bind(client_id)
    .fetch_all(&mut **tx)
    .await?;
    for (client, correct, incorrect, honeypot_failures) in reversed {
        let (correct, incorrect, honeypot_failures, banned): (i32, i32, i32, bool) =
            sqlx::query_as(
                "UPDATE clients SET correct = correct - $2, incorrect = incorrect - $3,
                     honeypot_failures = honeypot_failures - $4
                 WHERE id = $1
                 RETURNING correct, incorrect, honeypot_failures, banned_at IS NOT NULL",
            )
            .bind(client)
            .bind(correct as i32)
            .bind(incorrect as i32)
            .bind(honeypot_failures as i32)
            .fetch_one(&mut **tx)
            .await?;
        if banned && !cfg.should_ban(correct, incorrect, honeypot_failures) {
            sqlx::query("UPDATE clients SET banned_at = NULL WHERE id = $1")
                .bind(client)
                .execute(&mut **tx)
                .await?;
            tracing::warn!(client_id = %client, because_of = %client_id, "ban lifted");
        }
    }
    Ok(())
}

/// The same goes for clients banned earlier: one that stays under the limits once those
/// verdicts are taken back was banned for contradicting a cheater, and may work again
/// (spec 0052).
async fn reopen_after_ban(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<(Vec<Uuid>, u32)> {
    let units: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT DISTINCT u.id, u.job_id, j.thinned_at IS NOT NULL FROM leases l
         JOIN workers w ON w.id = l.worker_id
         JOIN units u ON u.id = l.unit_id
         JOIN jobs j ON j.id = u.job_id
         WHERE w.client_id = $1 AND l.verdict IN ('agreed', 'trusted') AND NOT l.honeypot
           AND u.status = 'done' AND j.status IN ('running', 'done')
           AND (SELECT count(*) FROM leases l2
                JOIN workers w2 ON w2.id = l2.worker_id
                JOIN clients c2 ON c2.id = w2.client_id
                WHERE l2.unit_id = u.id AND l2.verdict IN ('agreed', 'trusted')
                  AND c2.banned_at IS NULL) < j.quorum",
    )
    .bind(client_id)
    .fetch_all(&mut **tx)
    .await?;
    if units.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let unit_ids: Vec<Uuid> = units.iter().map(|(u, ..)| *u).collect();

    take_back_verdicts(tx, client_id, &unit_ids, cfg).await?;

    // A job whose other parts are deleted (spec 0039) cannot be put together again: its
    // result stays, and the parts kept as known answers go, since they may be wrong.
    let (gone, units): (Vec<_>, Vec<_>) = units.into_iter().partition(|(.., thinned)| *thinned);
    if !gone.is_empty() {
        sqlx::query("DELETE FROM units WHERE id = ANY($1)")
            .bind(gone.iter().map(|(u, ..)| *u).collect::<Vec<_>>())
            .execute(&mut **tx)
            .await?;
    }
    let unit_ids: Vec<Uuid> = units.iter().map(|(u, ..)| *u).collect();

    // Back to the queue. The results that count again plus one more are needed, so the
    // next result triggers a fresh decision over all of them.
    sqlx::query(
        "UPDATE units u SET status = 'pending', output = NULL,
             target = GREATEST((SELECT quorum FROM jobs WHERE id = u.job_id), 1 + (
                 SELECT count(*) FROM leases l
                 JOIN workers w ON w.id = l.worker_id
                 JOIN clients c ON c.id = w.client_id
                 WHERE l.unit_id = u.id AND l.completed_at IS NOT NULL AND l.verdict IS NULL
                   AND NOT l.honeypot AND c.banned_at IS NULL))
         WHERE u.id = ANY($1)",
    )
    .bind(&unit_ids)
    .execute(&mut **tx)
    .await?;

    let mut per_job: std::collections::BTreeMap<Uuid, i32> = Default::default();
    for (_, job_id, _) in &units {
        *per_job.entry(*job_id).or_default() += 1;
    }
    // A done job runs again; its result is aggregated anew once the units are decided.
    for (job_id, n) in &per_job {
        sqlx::query(
            "UPDATE jobs SET units_done = units_done - $2,
                 status = CASE WHEN status = 'done' THEN 'running' ELSE status END,
                 result = CASE WHEN status = 'done' THEN NULL ELSE result END,
                 finished_at = CASE WHEN status = 'done' THEN NULL ELSE finished_at END
             WHERE id = $1",
        )
        .bind(job_id)
        .bind(n)
        .execute(&mut **tx)
        .await?;
    }
    Ok((per_job.into_keys().collect(), units.len() as u32))
}

#[cfg(test)]
mod tests {
    use super::largest_agreement;

    #[test]
    fn the_largest_group_wins_and_the_earliest_among_equals() {
        let of =
            |answers: &[u32]| largest_agreement(answers.len(), |i, j| answers[i] == answers[j]);
        assert_eq!(of(&[7]), (0, vec![0]));
        assert_eq!(of(&[1, 2, 2]), (1, vec![1, 2]));
        assert_eq!(of(&[1, 2, 2, 1]), (0, vec![0, 3]));
        assert_eq!(of(&[1, 2, 3]), (0, vec![0]));
    }
}
