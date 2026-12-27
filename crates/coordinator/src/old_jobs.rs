//! Old jobs (spec 0038): a network puts finished jobs away, or deletes them for good.

use crate::{api::AppError, auth, journal, networks::job_in, state::AppState, templates};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
};
use protocol::api::JournalAction;
use protocol::{
    DashboardEvent, JobStatus, JobSummary,
    api::{Role, UpdateJob},
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// A finished job that `network` sent. A job another network runs on the public one is
/// that network's to put away or delete.
async fn finished_job_of(
    state: &AppState,
    network: Uuid,
    job_id: Uuid,
) -> Result<JobSummary, AppError> {
    let job = job_in(state, network, job_id).await?;
    if job.owner_network_id.unwrap_or(job.network_id) != network {
        return Err(AppError::Conflict(
            "the job belongs to the network that sent it".into(),
        ));
    }
    if !finished(&job) {
        return Err(AppError::Conflict(UNFINISHED.into()));
    }
    Ok(job)
}

const UNFINISHED: &str = "the job has not finished; stop it first";

fn finished(job: &JobSummary) -> bool {
    matches!(job.status, JobStatus::Done | JobStatus::Failed)
}

/// Takes a job off the open dashboards, those of the network that sent it included.
fn announce_removed(state: &AppState, job: &JobSummary) {
    let gone = DashboardEvent::JobRemoved { job_id: job.id };
    if let Some(owner) = job.owner_network_id.filter(|o| *o != job.network_id) {
        state.publish(owner, gone.clone());
    }
    state.publish(job.network_id, gone);
}

/// `PATCH /api/networks/{id}/jobs/{job}` (admins): puts a finished job away, or takes it
/// back out.
#[utoipa::path(
    operation_id = "networks_update_job",
    patch,
    path = "/api/networks/{id}/jobs/{job}",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    request_body = protocol::api::UpdateJob,
    responses((status = 200, description = "The job as it now is", body = protocol::JobSummary), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "The job has not finished, or another network sent it", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn update(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateJob>,
) -> Result<Json<JobSummary>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    finished_job_of(&state, id, job_id).await?;
    let changed = sqlx::query(
        "UPDATE jobs SET hidden_at = CASE WHEN $2 THEN coalesce(hidden_at, now()) END
         WHERE id = $1 AND status IN ('done', 'failed')",
    )
    .bind(job_id)
    .bind(body.hidden)
    .execute(&state.db)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(AppError::Conflict(UNFINISHED.into()));
    }
    let job = job_in(&state, id, job_id).await?;
    if job.hidden {
        announce_removed(&state, &job);
    } else {
        state.publish(
            job.network_id,
            DashboardEvent::JobUpdated { job: job.clone() },
        );
    }
    Ok(Json(job))
}

/// `DELETE /api/networks/{id}/jobs/{job}` (owners): the job, its results and what only it
/// used, for good.
#[utoipa::path(
    operation_id = "networks_delete_job",
    delete,
    path = "/api/networks/{id}/jobs/{job}",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 204, description = "Deleted, with its results"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "The job has not finished, is part of something still running, or another network sent it", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn delete(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Owner).await?;
    let job = finished_job_of(&state, id, job_id).await?;
    let mut gone = vec![job];
    // Code written by a model has a second job that ran its tests (spec 0025); nobody
    // would look for it alone.
    let check = gone[0]
        .result
        .as_ref()
        .and_then(|r| r["check_job"].as_str()?.parse().ok());
    if let Some(check) = check {
        match finished_job_of(&state, id, check).await {
            Ok(job) => gone.push(job),
            Err(AppError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let template = gone[0].template.clone();
    let ids: Vec<Uuid> = gone.iter().map(|j| j.id).collect();
    delete_jobs(&state.db, &ids).await?;
    for job in &gone {
        tracing::info!(job_id = %job.id, network_id = %id, template = %job.template, "job deleted");
        state.renders.forget(job.id).await;
        announce_removed(&state, job);
    }
    journal::by(&access, JournalAction::JobDeleted)
        .detail(template)
        .write(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes finished jobs with their units, leases and edits, and the stored inputs (a
/// school, a sequence database) that no other job uses.
async fn delete_jobs(db: &PgPool, ids: &[Uuid]) -> Result<(), AppError> {
    // A device may be answering one of their units as a known answer at this moment.
    crate::db::retrying(|| delete_once(db, ids)).await?
}

/// The inner result says why the jobs may not be deleted.
async fn delete_once(db: &PgPool, ids: &[Uuid]) -> sqlx::Result<Result<(), AppError>> {
    let mut tx = db.begin().await?;
    let locked: Vec<(String, String)> = sqlx::query_as(
        "SELECT template, status FROM jobs WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(&mut *tx)
    .await?;
    if locked.iter().any(|(_, s)| s != "done" && s != "failed") {
        return Ok(Err(AppError::Conflict(UNFINISHED.into())));
    }
    let in_team_run: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM team_runs r, jsonb_array_elements(r.steps) s
             WHERE r.status NOT IN ('done', 'failed') AND s->>'job_id' = ANY($1))",
    )
    .bind(ids.iter().map(Uuid::to_string).collect::<Vec<_>>())
    .fetch_one(&mut *tx)
    .await?;
    if in_team_run {
        return Ok(Err(AppError::Conflict(
            "the job is part of a team's work that has not finished".into(),
        )));
    }
    let mut blobs = Vec::new();
    for field in locked
        .iter()
        .filter_map(|(t, _)| templates::get(t)?.template.blob_field())
    {
        blobs.extend(blobs_of(&mut tx, ids, field).await?);
    }
    sqlx::query("DELETE FROM jobs WHERE id = ANY($1)")
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    for (field, sha256) in blobs {
        // A job's units all name the same blob: looking at the first one is enough.
        sqlx::query(
            "DELETE FROM blobs b WHERE b.sha256 = $1
               AND NOT EXISTS (SELECT 1 FROM recordings r WHERE r.sha256 = $1)
               AND NOT EXISTS (SELECT 1 FROM units u WHERE u.seq = 0 AND u.params->>$2 = $1)",
        )
        .bind(sha256)
        .bind(field)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Ok(()))
}

async fn blobs_of(
    tx: &mut Transaction<'_, Postgres>,
    jobs: &[Uuid],
    field: &'static str,
) -> sqlx::Result<Vec<(&'static str, String)>> {
    let hashes: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT DISTINCT params->>$2 FROM units WHERE job_id = ANY($1) AND seq = 0",
    )
    .bind(jobs)
    .bind(field)
    .fetch_all(&mut **tx)
    .await?;
    Ok(hashes.into_iter().flatten().map(|h| (field, h)).collect())
}
