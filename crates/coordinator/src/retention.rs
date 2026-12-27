//! How long a network keeps every part of its finished jobs (spec 0039).
//!
//! A job's result stays for good. The units it was put together from are most of the
//! database (a render's tiles above all), and once a job is finished they serve only as
//! known answers and as samples for the verify page, for which a few are enough. A network
//! whose owner chose a number of days has the others deleted that long after a job ended.

use crate::{api::AppError, auth, render, state::AppState};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use protocol::{
    api::{Role, StorageView},
    templates::pt,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Units of a finished job that stay.
pub const KEPT: i32 = 16;
/// Fewest days a network may choose: long enough for a cheater to be caught and what it
/// decided to be computed again (spec 0004), which needs the units.
pub const MIN_DAYS: u32 = 7;
pub const MAX_DAYS: u32 = 3650;

/// Finished jobs `j` whose units may go. The result of these templates (and a render's
/// image, stored first) holds all that is shown of them; every other template's units are
/// themselves what people came for (answers, pictures, a program's outputs). Of the failed
/// jobs only a render has something to keep, the image as far as it got.
macro_rules! may_thin {
    () => {
        "(j.status = 'done' AND j.template IN ('pt', 'pi', 'nn', 'tt', 'sw')
              OR j.status = 'failed' AND j.template = 'pt')
         AND j.thinned_at IS NULL"
    };
}

/// Every how many units of `j` one stays; `$1` is [`KEPT`].
macro_rules! kept_every {
    () => {
        "greatest(1, (j.units_total + $1 - 1) / $1)"
    };
}

/// Whether unit `u` of `j` stays; a failed job is no source of known answers.
macro_rules! stays {
    () => {
        concat!(
            "(j.status = 'done' AND u.status = 'done' AND u.seq % ",
            kept_every!(),
            " = 0)"
        )
    };
}

/// What thinning removed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Thinned {
    pub jobs: u64,
    pub units: u64,
}

/// Thins the finished jobs of the networks that chose to, one transaction per job. A job
/// that cannot be thinned safely is left whole and logged.
pub async fn thin_finished(db: &PgPool) -> sqlx::Result<(Thinned, Vec<Uuid>)> {
    let due: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT j.id FROM jobs j JOIN networks n ON n.id = j.network_id
         WHERE n.keep_units_days IS NOT NULL
           AND j.finished_at < now() - make_interval(days => n.keep_units_days)
           AND ",
        may_thin!(),
        " ORDER BY j.finished_at"
    ))
    .fetch_all(db)
    .await?;
    let mut total = Thinned::default();
    let mut jobs = Vec::new();
    for id in due {
        if let Some(units) = crate::db::retrying(|| thin(db, id)).await? {
            total.jobs += 1;
            total.units += units;
            jobs.push(id);
        }
    }
    Ok((total, jobs))
}

/// Deletes a finished job's units but for the few that stay, after storing a render's
/// image. `None`: left as it was.
async fn thin(db: &PgPool, job_id: Uuid) -> sqlx::Result<Option<u64>> {
    let mut tx = db.begin().await?;
    // Checked again under the lock: a ban may have reopened the job, or its network's
    // owner changed their mind.
    let job: Option<(String, i32)> = sqlx::query_as(concat!(
        "SELECT j.template, j.units_done FROM jobs j JOIN networks n ON n.id = j.network_id
         WHERE j.id = $1 AND n.keep_units_days IS NOT NULL
           AND j.finished_at < now() - make_interval(days => n.keep_units_days)
           AND ",
        may_thin!(),
        // A device may be answering one of its units as a known one.
        " AND NOT EXISTS (SELECT 1 FROM leases l JOIN units u ON u.id = l.unit_id
               WHERE u.job_id = j.id AND l.released_at IS NULL AND l.completed_at IS NULL)
         FOR UPDATE OF j SKIP LOCKED"
    ))
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((template, units_done)) = job else {
        return Ok(None);
    };
    if template == pt::ID && !store_image(&mut tx, job_id, units_done).await? {
        return Ok(None);
    }
    let deleted = sqlx::query(concat!(
        "DELETE FROM units u USING jobs j WHERE j.id = $2 AND u.job_id = j.id AND NOT ",
        stays!()
    ))
    .bind(KEPT)
    .bind(job_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    sqlx::query(concat!(
        "UPDATE jobs j SET thinned_at = now(), kept_every = ",
        kept_every!(),
        " WHERE j.id = $2"
    ))
    .bind(KEPT)
    .bind(job_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(deleted))
}

/// Stores a render's image as it is now. False, and nothing may be deleted, when not every
/// unit the job counts is in it.
async fn store_image(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
    units_done: i32,
) -> sqlx::Result<bool> {
    let Some((png, units)) = render::whole_image(tx, job_id).await? else {
        tracing::error!(%job_id, "a render's image could not be drawn; its parts stay");
        return Ok(false);
    };
    if units != units_done as usize {
        tracing::error!(%job_id, units, units_done, "a render's image lacks parts; they all stay");
        return Ok(false);
    }
    sqlx::query("INSERT INTO job_images (job_id, png) VALUES ($1, $2)")
        .bind(job_id)
        .bind(crate::seal::bytes(&png))
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

/// Which setting to try.
#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct StorageQuery {
    /// What would go if every part were kept this many days (7 to 3650).
    days: Option<u32>,
}

/// `GET /api/networks/{id}/storage` (admins): the room a network's jobs take, and what a
/// setting would free. Changes nothing.
#[utoipa::path(
    operation_id = "networks_storage",
    get,
    path = "/api/networks/{id}/storage",
    tag = "networks",
    params(("id" = uuid::Uuid, Path, description = "Network"), StorageQuery),
    responses((status = 200, description = "What the network's jobs take on the server", body = protocol::api::StorageView), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn storage(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<StorageQuery>,
) -> Result<Json<StorageView>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    if let Some(days) = q.days {
        check_days(days)?;
    }
    Ok(Json(usage(&state.db, id, q.days).await?))
}

pub fn check_days(days: u32) -> Result<(), AppError> {
    if (MIN_DAYS..=MAX_DAYS).contains(&days) {
        return Ok(());
    }
    Err(AppError::BadRequest(format!(
        "parts are kept for {MIN_DAYS} to {MAX_DAYS} days, or for good"
    )))
}

/// Sizes as stored (compressed), without the rows' own overhead.
pub async fn usage(db: &PgPool, network: Uuid, days: Option<u32>) -> sqlx::Result<StorageView> {
    let (jobs, units, bytes, free_jobs, free_units, free_bytes): (i64, i64, i64, i64, i64, i64) =
        sqlx::query_as(concat!(
            "SELECT count(DISTINCT job), count(unit), coalesce(sum(size), 0)::bigint,
                    count(DISTINCT job) FILTER (WHERE goes),
                    count(*) FILTER (WHERE goes),
                    (coalesce(sum(size) FILTER (WHERE goes), 0))::bigint
             FROM (
                 SELECT j.id AS job, u.id AS unit,
                        coalesce(pg_column_size(u.output), 0) + coalesce(pg_column_size(u.params), 0) AS size,
                        coalesce(u.id IS NOT NULL AND j.finished_at < now() - make_interval(days => $3)
                            AND ",
            may_thin!(),
            " AND NOT ",
            stays!(),
            ", false) AS goes
                 FROM jobs j LEFT JOIN units u ON u.job_id = j.id
                 WHERE j.network_id = $2) parts"
        ))
        .bind(KEPT)
        .bind(network)
        .bind(days.map(|d| d as i32))
        .fetch_one(db)
        .await?;
    Ok(StorageView {
        jobs: jobs as u32,
        units: units as u32,
        bytes,
        free_jobs: free_jobs as u32,
        free_units: free_units as u32,
        free_bytes,
    })
}
