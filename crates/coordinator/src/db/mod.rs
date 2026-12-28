//! PostgreSQL persistence. Every state transition that must be atomic is a
//! single transaction here, so correctness does not depend on how many
//! coordinator instances run.

use crate::seal::{self, Kept, KeptBytes};
use crate::{auth::PUBLIC_NETWORK, state::Config, templates};
use protocol::{DeviceInfo, JobStatus, JobSummary, TemplateRef};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json};
use time::OffsetDateTime;
use uuid::Uuid;

// Shared pieces of SQL; macros so queries stay `&'static str` (checked by sqlx). They stand
// before the modules that use them.

/// Columns of `JobRow`; a macro so queries stay `&'static str` (checked by sqlx).
macro_rules! job_columns {
    () => {
        "id, network_id, template, status, params, units_total, units_done, result, error, quorum,
         owner_network_id, created_at, finished_at, hidden_at IS NOT NULL AS hidden,
         (needs IS NOT NULL AND status IN ('queued', 'running') AND NOT EXISTS (
             SELECT 1 FROM workers w WHERE w.network_id = jobs.network_id
                AND w.disconnected_at IS NULL AND w.capabilities @> ARRAY[jobs.needs]
         )) AS no_device"
    };
}

/// The network of row `u` is the public one, where anyone may bring a device.
macro_rules! open_to_all {
    () => {
        "u.network_id = '00000000-0000-0000-0000-000000000001'"
    };
}

/// Client `c` has given as many right results as trust takes by default (spec 0004). In
/// the public network only such devices can show quickly that a unit cannot be computed:
/// anyone may connect a few and give everything back (spec 0002).
macro_rules! proven {
    () => {
        "(c.correct >= 20 AND c.banned_at IS NULL)"
    };
}

/// Whether a device of unit `u`'s network is connected that could compute it (job `j`) and
/// never had it. Only read for units given back at least once (spec 0002).
macro_rules! untried_device {
    () => {
        "EXISTS (
               SELECT 1 FROM workers ow
               JOIN devices od ON od.id = ow.device_id AND od.status = 'active' AND NOT od.paused
               LEFT JOIN clients oc ON oc.id = ow.client_id
               WHERE ow.network_id = u.network_id AND ow.disconnected_at IS NULL
                 AND oc.banned_at IS NULL
                 AND (j.min_gpu_buffer IS NULL OR j.min_gpu_buffer <= ow.max_buffer_size)
                 AND (j.needs IS NULL OR ow.capabilities @> ARRAY[j.needs])
                 AND NOT j.id = ANY(ow.unfit_jobs)
                 AND NOT EXISTS (
                     SELECT 1 FROM leases tl JOIN workers tw ON tw.id = tl.worker_id
                     WHERE tl.unit_id = u.id AND NOT tl.honeypot
                       AND (tl.worker_id = ow.id OR tw.client_id = ow.client_id)))"
    };
}

mod claims;
mod devices;
mod jobs;
mod leases;
mod results;

pub use claims::*;
pub use devices::*;
pub use jobs::*;
pub use leases::*;
pub use results::*;

/// Runs a transaction again when PostgreSQL aborted it to resolve a deadlock or a
/// serialization conflict. Such a transaction was rolled back completely, so running
/// it again is safe. Concurrent completions, releases and bans touch overlapping rows
/// (a ban reverses verdicts on other clients' leases), so deadlocks can happen.
pub async fn retrying<T, F, Fut>(mut tx: F) -> sqlx::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = sqlx::Result<T>>,
{
    const ATTEMPTS: u32 = 5;
    let mut attempt = 1;
    loop {
        match tx().await {
            Err(sqlx::Error::Database(e))
                if attempt < ATTEMPTS && matches!(e.code().as_deref(), Some("40P01" | "40001")) =>
            {
                tracing::debug!(attempt, code = ?e.code(), "retrying transaction");
                // Random back-off so the two sides do not collide again.
                let ms = fastrand::u64(1..=(5 << attempt));
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                attempt += 1;
            }
            result => return result,
        }
    }
}

pub fn unix_ms(t: OffsetDateTime) -> i64 {
    (t.unix_timestamp_nanos() / 1_000_000) as i64
}

#[derive(FromRow)]
struct JobRow {
    id: Uuid,
    network_id: Uuid,
    template: String,
    status: String,
    params: Kept,
    units_total: i32,
    units_done: i32,
    result: Option<Kept>,
    error: Option<String>,
    quorum: i32,
    owner_network_id: Option<Uuid>,
    created_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    hidden: bool,
    no_device: bool,
}

impl From<JobRow> for JobSummary {
    fn from(r: JobRow) -> Self {
        JobSummary {
            id: r.id,
            network_id: r.network_id,
            template: r.template,
            // The CHECK constraint guarantees one of the known values.
            status: JobStatus::parse(&r.status).unwrap_or(JobStatus::Failed),
            params: r.params.0,
            units_total: r.units_total as u32,
            units_done: r.units_done as u32,
            result: r.result.map(|j| j.0),
            error: r.error,
            quorum: r.quorum as u32,
            owner_network_id: r.owner_network_id,
            created_at: unix_ms(r.created_at),
            finished_at: r.finished_at.map(unix_ms),
            hidden: r.hidden,
            no_device: r.no_device,
        }
    }
}
