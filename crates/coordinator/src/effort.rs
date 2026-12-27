//! What a job, or a team run's jobs, took (spec 0066): measured from the answers the devices
//! sent, never estimated.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method},
};
use protocol::api::{Effort, EffortOf, Role};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    api::AppError,
    auth::{self, PUBLIC_NETWORK},
    networks, team,
};

#[utoipa::path(
    operation_id = "networks_job_effort",
    get,
    path = "/api/networks/{id}/jobs/{job}/effort",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "What the job took: time, answers, and which computers worked", body = protocol::api::Effort), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job)): Path<(Uuid, Uuid)>,
) -> Result<Json<Effort>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let summary = networks::job_in(&state, id, job).await?;
    // Volunteers of the public network, or of whoever lent their computers, stay unnamed.
    let named = summary.network_id == id && id != PUBLIC_NETWORK;
    Ok(Json(
        of(&state.db, &[job], named, summary.finished_at).await?,
    ))
}

#[utoipa::path(
    operation_id = "teams_effort",
    get,
    path = "/api/networks/{id}/teams/{run}/effort",
    tag = "teams",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("run" = uuid::Uuid, Path, description = "Team run")),
    responses((status = 200, description = "What the run's jobs took together", body = protocol::api::Effort), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn run(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, run)): Path<(Uuid, Uuid)>,
) -> Result<Json<Effort>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let run = team::run_in(&state, access.network_id, run).await?;
    let jobs: Vec<Uuid> = run.steps.iter().map(|s| s.job_id).collect();
    Ok(Json(of(&state.db, &jobs, true, run.finished_at).await?))
}

async fn of(
    db: &PgPool,
    jobs: &[Uuid],
    named: bool,
    finished_at: Option<i64>,
) -> sqlx::Result<Effort> {
    let (parts, complete): (i64, bool) = sqlx::query_as(
        "SELECT coalesce(sum(units_total), 0)::bigint,
                coalesce(bool_and(thinned_at IS NULL AND kept_every = 1), true)
         FROM jobs WHERE id = ANY($1)",
    )
    .bind(jobs)
    .fetch_one(db)
    .await?;
    type Row = (Option<String>, i64, i64, Option<i64>, Option<i64>);
    // A computer is a client: open in two tabs it is still one, as its answers count.
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT max(coalesce(nullif(d.name, ''), d.vendor || ' ' || d.architecture)),
                count(l.completed_at), coalesce(sum(l.elapsed_ms), 0)::bigint,
                (extract(epoch FROM min(l.issued_at)) * 1000)::bigint,
                (extract(epoch FROM max(l.completed_at)) * 1000)::bigint
         FROM units u JOIN leases l ON l.unit_id = u.id AND NOT l.honeypot
         JOIN workers w ON w.id = l.worker_id
         LEFT JOIN devices d ON d.id = w.device_id
         WHERE u.job_id = ANY($1)
         GROUP BY coalesce(w.client_id, w.id)
         ORDER BY 3 DESC, 1",
    )
    .bind(jobs)
    .fetch_all(db)
    .await?;
    let worked = || rows.iter().filter(|r| r.1 > 0);
    Ok(Effort {
        complete,
        parts: parts as u32,
        answers: worked().map(|r| r.1 as u32).sum(),
        work_ms: worked().map(|r| r.2).sum(),
        started_at: rows.iter().filter_map(|r| r.3).min(),
        last_at: rows.iter().filter_map(|r| r.4).max(),
        finished_at,
        computers: worked().count() as u32,
        by_computer: if named {
            worked()
                .map(|r| EffortOf {
                    name: r.0.clone().unwrap_or_default().trim().to_owned(),
                    answers: r.1 as u32,
                    work_ms: r.2,
                })
                .collect()
        } else {
            Vec::new()
        },
    })
}
