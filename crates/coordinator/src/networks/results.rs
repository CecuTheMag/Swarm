use super::*;

/// Holds one of the two places for work the server computes itself when somebody asks (a
/// model trained again, an alignment), so that asking often cannot take all its
/// processors. Kept until the work ends, also when the caller has left.
async fn own_work() -> tokio::sync::SemaphorePermit<'static> {
    static PLACES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    PLACES.acquire().await.expect("never closed")
}

/// The network sweep job `job_id` of network `id` (spec 0011), and its parameters.
async fn sweep_in(
    state: &AppState,
    id: Uuid,
    job_id: Uuid,
) -> Result<protocol::templates::nn::JobParams, AppError> {
    let job = job_in(state, id, job_id).await?;
    if job.template != protocol::templates::nn::ID {
        return Err(AppError::NotFound);
    }
    serde_json::from_value(job.params).map_err(|e| AppError::BadRequest(e.to_string()))
}

/// `GET …/jobs/{job}/leaderboard`: the configurations ranked by the units decided so
/// far, so the console can show the sweep while it runs.
#[utoipa::path(
    operation_id = "networks_leaderboard",
    get,
    path = "/api/networks/{id}/jobs/{job}/leaderboard",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "A neural network sweep's results", body = Object), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn leaderboard(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<protocol::templates::nn::JobResult>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let params = sweep_in(&state, id, job_id).await?;
    // A finished sweep's result is its leaderboard; most of its units may be gone (spec
    // 0039).
    let job = job_in(&state, id, job_id).await?;
    if job.status == protocol::JobStatus::Done
        && let Some(board) = job.result.and_then(|r| serde_json::from_value(r).ok())
    {
        return Ok(Json(board));
    }
    let rows: Vec<(Kept, Kept)> = sqlx::query_as(
        "SELECT params, output FROM units WHERE job_id = $1 AND status = 'done' AND output IS NOT NULL",
    )
    .bind(job_id)
    .fetch_all(&state.db)
    .await?;
    let decided = rows
        .into_iter()
        .filter_map(|(p, o)| {
            Some((
                serde_json::from_value(p.0).ok()?,
                serde_json::from_value(o.0).ok()?,
            ))
        })
        .collect::<Vec<_>>();
    let board =
        crate::templates::nn::leaderboard(&params, &decided).map_err(AppError::BadRequest)?;
    Ok(Json(board))
}

/// One layer of a downloaded model: `weights[i * outputs + o]` connects input `i` to
/// output `o`; values are the trained master weights as real numbers.
#[derive(Serialize)]
pub struct ModelLayer {
    pub inputs: usize,
    pub outputs: usize,
    pub activation: &'static str,
    pub weights: Vec<f64>,
    pub biases: Vec<f64>,
}

#[derive(Serialize)]
pub struct Model {
    pub dataset: String,
    pub input: &'static str,
    pub hidden: u32,
    pub layers: u32,
    pub learning_rate: f64,
    pub batch: u32,
    pub steps: u32,
    pub seed: u32,
    /// Validation accuracy of exactly these weights (0..1).
    pub accuracy: f64,
    /// SHA-256 of the integer weights, as the devices reported it.
    pub digest: String,
    pub network: Vec<ModelLayer>,
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AlignmentQuery {
    /// The query's index in the job.
    pub query: usize,
    /// The hit's rank in the query's result, from 0.
    pub hit: usize,
}

/// `GET …/jobs/{job}/alignment?query=&hit=`: one hit of a finished sequence-alignment job,
/// aligned (spec 0024). Computed on request, off the async runtime: one pair, at most
/// 5·10⁷ cells of traceback.
#[utoipa::path(
    operation_id = "networks_alignment",
    get,
    path = "/api/networks/{id}/jobs/{job}/alignment",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job"), AlignmentQuery),
    responses((status = 200, description = "The hit's alignment", body = Object), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn alignment(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
    axum::extract::Query(at): axum::extract::Query<AlignmentQuery>,
) -> Result<Json<protocol::templates::sw::Alignment>, AppError> {
    use protocol::templates::sw::{ID, JobResult, StoredParams};
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let job = job_in(&state, id, job_id).await?;
    if job.template != ID {
        return Err(AppError::NotFound);
    }
    let result: JobResult = job
        .result
        .and_then(|r| serde_json::from_value(r).ok())
        .ok_or_else(|| AppError::Conflict("the search has not finished".into()))?;
    let target = result
        .queries
        .get(at.query)
        .and_then(|q| q.hits.get(at.hit))
        .ok_or(AppError::NotFound)?
        .target as usize;
    let params: StoredParams = serde_json::from_value(job.params)
        .map_err(|e| AppError::BadRequest(format!("job params: {e}")))?;
    let bytes = db::blob(&state.db, &params.database)
        .await?
        .ok_or(AppError::NotFound)?;
    let permit = own_work().await;
    let view = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let db = crate::templates::sw::database(&params.database, &bytes)?;
        crate::templates::sw::alignment(&params, &db, at.query, target)
    })
    .await
    .map_err(|e| AppError::BadRequest(e.to_string()))?
    .map_err(AppError::BadRequest)?;
    Ok(Json(view))
}

/// `GET …/jobs/{job}/model.json`: the best configuration's network. Devices never
/// upload weights; training is deterministic, so the coordinator retrains the first
/// run of the best configuration and gets the very weights the devices agreed on.
#[utoipa::path(
    operation_id = "networks_model",
    get,
    path = "/api/networks/{id}/jobs/{job}/model.json",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "The best network of a finished sweep, as a download", body = Object), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn model(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    use protocol::templates::nn::UnitParams;

    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let job = job_in(&state, id, job_id).await?;
    let params = sweep_in(&state, id, job_id).await?;
    let result: protocol::templates::nn::JobResult = job
        .result
        .and_then(|r| serde_json::from_value(r).ok())
        .ok_or_else(|| AppError::Conflict("the sweep has not finished".into()))?;
    let best = result.rows.first().ok_or(AppError::NotFound)?;
    let units = crate::templates::get(protocol::templates::nn::ID)
        .expect("registered")
        .template
        .split(&job.params)
        .map_err(AppError::BadRequest)?;
    let unit: UnitParams = units
        .into_iter()
        .filter_map(|u| serde_json::from_value::<UnitParams>(u).ok())
        .find(|u| u.config == best.config)
        .ok_or(AppError::NotFound)?;
    let learning_rate = best.learning_rate;
    // Seconds of CPU: off the async runtime.
    let permit = own_work().await;
    let (output, trained) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crate::templates::nn::train_unit(&unit)
    })
    .await
    .map_err(|e| AppError::BadRequest(e.to_string()))?
    .map_err(AppError::BadRequest)?;
    let n = trained.layers.len();
    let real = |v: &i32| f64::from(*v) / f64::from(1 << 24);
    let model = Model {
        dataset: params.dataset.clone(),
        input: "14 × 14 grey pixels, row by row, each 0..1 (byte / 256)",
        hidden: best.hidden,
        layers: best.layers,
        learning_rate,
        batch: best.batch,
        steps: params.steps,
        seed: params.seed,
        accuracy: f64::from(output.correct) / f64::from(result.validation),
        digest: output.digest,
        network: trained
            .layers
            .iter()
            .enumerate()
            .map(|(l, layer)| ModelLayer {
                inputs: layer.fan_in,
                outputs: layer.fan_out,
                activation: if l + 1 < n { "relu" } else { "softmax" },
                weights: layer.w.iter().map(real).collect(),
                biases: layer.b.iter().map(real).collect(),
            })
            .collect(),
    };
    let name = format!("attachment; filename=\"royak-model-{job_id}.json\"");
    Ok((
        [(axum::http::header::CONTENT_DISPOSITION, name)],
        Json(model),
    )
        .into_response())
}
