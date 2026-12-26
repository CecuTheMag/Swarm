//! Whether a kind of job can run in a network now, and how long its parts take (spec
//! 0043): what the console says before a job is started and while one waits.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use jiff::Timestamp;
use protocol::api::{Obstacle, Ready, Role};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{AppState, api::AppError, auth, hours, networks, templates};

/// What the job would be, or the job that is there.
#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReadyQuery {
    /// A kind of job, e.g. `asr`.
    template: Option<String>,
    /// The model it would use.
    model: Option<String>,
    /// For a timetable: the iterations of one search.
    iterations: Option<u32>,
    /// A job of this network instead of a kind.
    job: Option<Uuid>,
}

/// What a job asks of the devices.
struct Wanted {
    template: String,
    model: Option<String>,
    iterations: Option<u32>,
    min_gpu_buffer: Option<i64>,
    needs: Option<String>,
    needed: u32,
    job: Option<Uuid>,
}

#[utoipa::path(
    operation_id = "networks_ready",
    get,
    path = "/api/networks/{id}/ready",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ReadyQuery),
    responses((status = 200, description = "Whether such a job can run now", body = protocol::api::Ready), (status = 400, description = "Neither a known kind of job nor a job", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn ready(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ReadyQuery>,
) -> Result<Json<Ready>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let wanted = match q.job {
        Some(job) => of_job(&state, id, job).await?,
        None => of_kind(&state, q)?,
    };
    let (paused, open_hours): (bool, Option<sqlx::types::Json<protocol::api::Hours>>) =
        sqlx::query_as("SELECT paused, hours FROM networks WHERE id = $1")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
    let (connected, able) = devices(&state.db, id, &wanted).await?;
    let part_ms = part_ms(&state.db, id, &wanted).await?;

    let now = Timestamp::now();
    let open_hours = open_hours.map(|h| h.0);
    let open = hours::open_at(open_hours.as_ref(), now);
    let obstacle = if paused {
        Some(Obstacle::Paused)
    } else if !open {
        Some(Obstacle::Closed)
    } else if connected == 0 {
        Some(Obstacle::NoneConnected)
    } else if able == 0 {
        Some(Obstacle::NoneAble)
    } else if able < wanted.needed {
        Some(Obstacle::TooFew)
    } else {
        None
    };
    Ok(Json(Ready {
        connected,
        able,
        needed: wanted.needed,
        part_ms,
        obstacle,
        opens_at: open_hours
            .filter(|_| !open)
            .and_then(|h| hours::next_open(&h, now))
            .map(|t| t.as_millisecond()),
    }))
}

fn of_kind(state: &AppState, q: ReadyQuery) -> Result<Wanted, AppError> {
    let id = q
        .template
        .ok_or_else(|| AppError::BadRequest("template or job is required".into()))?;
    let template = templates::get(&id)
        .ok_or_else(|| AppError::BadRequest(format!("unknown template {id:?}")))?
        .template;
    let params = json!({ "model": q.model });
    Ok(Wanted {
        min_gpu_buffer: template.min_gpu_buffer(&params).map(|b| b as i64),
        needs: template.needs(&params),
        needed: template
            .fixed_quorum()
            .unwrap_or(state.config.redundancy)
            .max(1),
        template: id,
        model: q.model,
        iterations: q.iterations,
        job: None,
    })
}

async fn of_job(state: &AppState, network_id: Uuid, job: Uuid) -> Result<Wanted, AppError> {
    let summary = networks::job_in(state, network_id, job).await?;
    let (min_gpu_buffer, needs): (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT min_gpu_buffer, needs FROM jobs WHERE id = $1")
            .bind(job)
            .fetch_one(&state.db)
            .await?;
    let text = |k: &str| summary.params.get(k)?.as_str().map(str::to_owned);
    Ok(Wanted {
        model: text("model"),
        iterations: summary
            .params
            .get("iterations")
            .and_then(|v| v.as_u64())
            .and_then(|v| u32::try_from(v).ok()),
        template: summary.template,
        min_gpu_buffer,
        needs,
        needed: summary.quorum.max(1),
        job: Some(job),
    })
}

/// Connected computers, and those of them that could take the job's parts: the same
/// conditions as when a part is given out (`db::device_fits`). A device open in two tabs
/// is one client and counts once, as its results do.
async fn devices(db: &PgPool, network_id: Uuid, wanted: &Wanted) -> sqlx::Result<(u32, u32)> {
    let (connected, able): (i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT w.client_id),
                count(DISTINCT w.client_id) FILTER (WHERE
                    ($2::bigint IS NULL OR $2 <= w.max_buffer_size)
                    AND ($3::text IS NULL OR w.capabilities @> ARRAY[$3])
                    AND ($4::uuid IS NULL OR NOT $4 = ANY(w.unfit_jobs)))
         FROM workers w
         JOIN devices d ON d.id = w.device_id AND d.status = 'active' AND NOT d.paused
         LEFT JOIN clients c ON c.id = w.client_id
         WHERE w.network_id = $1 AND w.disconnected_at IS NULL AND c.banned_at IS NULL",
    )
    .bind(network_id)
    .bind(wanted.min_gpu_buffer)
    .bind(&wanted.needs)
    .bind(wanted.job)
    .fetch_one(db)
    .await?;
    Ok((connected as u32, able as u32))
}

/// The median time of one part in the network's last jobs of this kind and model; a
/// timetable's is per iteration, so another effort's searches count too.
async fn part_ms(db: &PgPool, network_id: Uuid, wanted: &Wanted) -> sqlx::Result<Option<u32>> {
    let ms: Option<f64> = sqlx::query_scalar(
        "SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY t.ms) FROM (
             SELECT l.elapsed_ms * coalesce($4::float8 / nullif(j.iterations, 0), 1) AS ms
             FROM (SELECT id, (params->>'iterations')::float8 AS iterations FROM jobs
                   WHERE coalesce(owner_network_id, network_id) = $1 AND template = $2
                     AND params->>'model' IS NOT DISTINCT FROM $3
                   ORDER BY created_at DESC LIMIT 5) j
             JOIN units u ON u.job_id = j.id
             JOIN leases l ON l.unit_id = u.id
             WHERE l.elapsed_ms IS NOT NULL AND NOT l.honeypot
             ORDER BY l.completed_at DESC LIMIT 200) t",
    )
    .bind(network_id)
    .bind(&wanted.template)
    .bind(&wanted.model)
    .bind(wanted.iterations.map(f64::from))
    .fetch_one(db)
    .await?;
    Ok(ms.map(|ms| ms.ceil().max(1.0) as u32))
}
