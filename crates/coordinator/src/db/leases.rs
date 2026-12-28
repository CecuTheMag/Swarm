//! Leases that end without a result: given back, expired, or no longer needed.

use super::*;

/// Why a lease ended without a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseReason {
    /// The worker's connection ended.
    Disconnected,
    /// The worker reported that it could not compute the unit.
    Failed,
    /// The worker's output did not pass the template's validation.
    Invalid,
    /// No heartbeat in time, or the lease reached its maximum lifetime.
    Expired,
    /// The worker cannot compute the unit's job correctly (spec 0017).
    Unfit,
    /// Nobody needs the copy any more: its unit was decided or its job ended (spec 0029).
    Cancelled,
}

impl ReleaseReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Failed => "failed",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
            Self::Unfit => "unfit",
            Self::Cancelled => "cancelled",
        }
    }
}

/// The effect of releasing leases.
#[derive(Debug, Default)]
pub struct Released {
    /// Leases released.
    pub leases: u64,
    /// Jobs that failed because one of the released units ran out of releases.
    pub failed_jobs: Vec<JobSummary>,
}

/// Releases one lease held by `worker_id` (the worker reported failure).
pub async fn release_lease(
    db: &PgPool,
    worker_id: Uuid,
    lease_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let owned: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases WHERE id = $1 AND worker_id = $2
           AND completed_at IS NULL AND released_at IS NULL FOR UPDATE",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &owned, ReleaseReason::Failed, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Releases a lease whose worker cannot compute the unit's job correctly: its answer to
/// the model's known question was wrong (spec 0017). The unit goes back to the queue
/// without being charged a try, since the device, not the unit, is at fault, and the
/// worker is given none of the job's units again.
pub async fn release_unfit(db: &PgPool, worker_id: Uuid, lease_id: Uuid) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let lease: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE leases l SET released_at = now(), release_reason = 'unfit'
         FROM units u
         WHERE l.id = $1 AND l.worker_id = $2 AND u.id = l.unit_id
           AND l.completed_at IS NULL AND l.released_at IS NULL
         RETURNING l.unit_id, u.job_id, l.honeypot",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((unit_id, job_id, honeypot)) = lease else {
        return Ok(Released::default());
    };
    if !honeypot {
        sqlx::query("UPDATE units SET status = 'pending' WHERE id = $1 AND status = 'leased'")
            .bind(unit_id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE workers SET unfit_jobs = array_append(unfit_jobs, $2)
         WHERE id = $1 AND NOT $2 = ANY(unfit_jobs)",
    )
    .bind(worker_id)
    .bind(job_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Released {
        leases: 1,
        failed_jobs: Vec::new(),
    })
}

/// Open copies (lease, worker) of `unit_id` other than known-answer copies: once the
/// unit is decided, nobody needs them (spec 0029).
pub async fn open_copies_of_unit(db: &PgPool, unit_id: Uuid) -> sqlx::Result<Vec<(Uuid, Uuid)>> {
    sqlx::query_as(
        "SELECT id, worker_id FROM leases
         WHERE unit_id = $1 AND NOT honeypot AND completed_at IS NULL AND released_at IS NULL",
    )
    .bind(unit_id)
    .fetch_all(db)
    .await
}

/// Open copies (lease, worker) of the units of `job_id`, other than known-answer copies:
/// once the job has ended, nobody needs them (spec 0029).
pub async fn open_copies_of_job(db: &PgPool, job_id: Uuid) -> sqlx::Result<Vec<(Uuid, Uuid)>> {
    sqlx::query_as(
        "SELECT l.id, l.worker_id FROM leases l JOIN units u ON u.id = l.unit_id
         WHERE u.job_id = $1 AND NOT l.honeypot
           AND l.completed_at IS NULL AND l.released_at IS NULL",
    )
    .bind(job_id)
    .fetch_all(db)
    .await
}

/// Releases a copy held by `worker_id` that nobody needs any more (spec 0029): only while
/// its unit is still decided or failed, never one that a ban has reopened since. The unit
/// is charged no try and the worker no standing. Returns whether it was released.
pub async fn cancel_lease(db: &PgPool, worker_id: Uuid, lease_id: Uuid) -> sqlx::Result<bool> {
    let done = sqlx::query(
        "UPDATE leases l SET released_at = now(), release_reason = 'cancelled'
         FROM units u
         WHERE l.id = $1 AND l.worker_id = $2 AND u.id = l.unit_id AND NOT l.honeypot
           AND l.completed_at IS NULL AND l.released_at IS NULL
           AND u.status IN ('done', 'failed')",
    )
    .bind(lease_id)
    .bind(worker_id)
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Releases every active lease of a worker (it disconnected).
pub async fn release_worker_leases(
    db: &PgPool,
    worker_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases WHERE worker_id = $1
           AND completed_at IS NULL AND released_at IS NULL FOR UPDATE",
    )
    .bind(worker_id)
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &ids, ReleaseReason::Disconnected, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Returns every expired lease's unit to the queue: the worker stopped sending
/// heartbeats, the lease outlived `max_lease_duration`, or its coordinator went away.
/// `SKIP LOCKED` lets several coordinators reap concurrently without blocking.
pub async fn reap_expired(db: &PgPool, cfg: &Config) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases
         WHERE completed_at IS NULL AND released_at IS NULL AND expires_at < now()
         FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &ids, ReleaseReason::Expired, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Marks leases released and returns their units to the queue, unless another lease
/// already completed them. A unit released `max_releases` times fails instead, and so
/// does its job: one missing unit makes an exact result impossible. It is not given up
/// while a connected device that could compute it has not tried, for up to
/// `give_up_after` since it was first given back. In the public network the devices that
/// gave it back must be proven ones, or a day must have passed.
pub(super) async fn release_leases(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
    reason: ReleaseReason,
    cfg: &Config,
) -> sqlx::Result<Released> {
    if ids.is_empty() {
        return Ok(Released::default());
    }
    let released: Vec<(Uuid, bool)> = sqlx::query_as(
        "UPDATE leases SET released_at = now(), release_reason = $2
         WHERE id = ANY($1) RETURNING unit_id, honeypot",
    )
    .bind(ids)
    .bind(reason.as_str())
    .fetch_all(&mut **tx)
    .await?;
    // A honeypot's unit was decided long ago; losing the copy costs it nothing.
    let units: Vec<Uuid> = released
        .iter()
        .filter(|(_, honeypot)| !honeypot)
        .map(|(unit, _)| *unit)
        .collect();
    let returned: Vec<(Uuid, i32, i32, bool)> = sqlx::query_as(concat!(
        "UPDATE units u
         SET releases = u.releases + 1,
             status = CASE WHEN u.releases + 1 >= $2 AND (
                     (SELECT min(fl.released_at) FROM leases fl WHERE fl.unit_id = u.id)
                         < now() - make_interval(secs => $3)
                     OR NOT ",
        untried_device!(),
        ") AND (NOT ",
        open_to_all!(),
        " OR (SELECT min(fl.released_at) FROM leases fl WHERE fl.unit_id = u.id)
                         < now() - make_interval(hours => $4)
                     OR $2 <= (SELECT count(*) FROM leases pl
                               JOIN workers pw ON pw.id = pl.worker_id
                               JOIN clients c ON c.id = pw.client_id
                               WHERE pl.unit_id = u.id AND pl.released_at IS NOT NULL
                                 AND pl.release_reason <> 'cancelled' AND ",
        proven!(),
        ")) THEN 'failed' ELSE 'pending' END
         FROM jobs j
         WHERE u.id = ANY($1) AND u.status IN ('pending', 'leased') AND j.id = u.job_id
         RETURNING u.job_id, u.seq, u.releases, u.status = 'failed'"
    ))
    .bind(&units)
    .bind(cfg.max_releases as i32)
    .bind(cfg.give_up_after.as_secs_f64())
    .bind(STRANGERS_GIVE_UP_HOURS)
    .fetch_all(&mut **tx)
    .await?;
    let exhausted = returned
        .into_iter()
        .filter(|(_, _, _, failed)| *failed)
        .map(|(job_id, seq, releases, _)| (job_id, seq, releases));

    let mut failed_jobs = Vec::new();
    for (job_id, seq, releases) in exhausted {
        let error = format!(
            "unit {seq} was given out {releases} times without a result (last: {})",
            reason.as_str()
        );
        // Nothing else of the job is handed out; results still in flight are stale.
        failed_jobs.extend(fail_job(tx, job_id, &error).await?);
    }
    Ok(Released {
        leases: released.len() as u64,
        failed_jobs,
    })
}

/// Extends the given leases if they are still active and owned by the worker, but
/// never beyond `max_lease_duration` after they were issued.
pub async fn heartbeat(
    db: &PgPool,
    worker_id: Uuid,
    lease_ids: &[Uuid],
    cfg: &Config,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE workers SET last_seen_at = now() WHERE id = $1")
        .bind(worker_id)
        .execute(db)
        .await?;
    if !lease_ids.is_empty() {
        sqlx::query(
            "UPDATE leases SET expires_at = LEAST(now() + $3, issued_at + $4)
             WHERE id = ANY($1) AND worker_id = $2
               AND completed_at IS NULL AND released_at IS NULL",
        )
        .bind(lease_ids)
        .bind(worker_id)
        .bind(cfg.lease_ttl)
        .bind(cfg.max_lease_duration)
        .execute(db)
        .await?;
    }
    Ok(())
}

/// Each device's copy of a unit's result is needed only while the unit is decided; once
/// its job has finished, only the accepted result in `units` is read (renders, the verify
/// page). Clears the copies of jobs finished more than `older_than` ago, a few thousand
/// leases at a time so no transaction grows large. Returns how many were cleared.
pub async fn compact_finished(db: &PgPool, older_than: std::time::Duration) -> sqlx::Result<u64> {
    let mut cleared = 0;
    loop {
        let n = sqlx::query(
            "UPDATE leases SET output = NULL WHERE id IN (
                 SELECT l.id FROM leases l
                 JOIN units u ON u.id = l.unit_id
                 JOIN jobs j ON j.id = u.job_id
                 WHERE l.output IS NOT NULL AND j.status IN ('done', 'failed')
                   AND j.finished_at < now() - make_interval(secs => $1)
                 LIMIT 5000)",
        )
        .bind(older_than.as_secs_f64())
        .execute(db)
        .await?
        .rows_affected();
        cleared += n;
        if n < 5000 {
            return Ok(cleared);
        }
    }
}
