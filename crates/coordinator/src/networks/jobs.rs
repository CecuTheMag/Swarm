use super::*;

// ---------- Jobs ----------

#[utoipa::path(
    operation_id = "networks_jobs",
    get,
    path = "/api/networks/{id}/jobs",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), JobsQuery),
    responses((status = 200, description = "Fifty of the network's jobs, newest first", body = Vec<protocol::JobSummary>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn jobs(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<JobsQuery>,
) -> Result<Json<Vec<JobSummary>>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    Ok(Json(
        db::older_jobs(&state.db, id, q.hidden, q.until, 50).await?,
    ))
}

/// Which of a network's jobs to list (spec 0038).
#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct JobsQuery {
    /// The jobs that were put away instead of the others.
    #[serde(default)]
    hidden: bool,
    /// Only jobs created up to this moment (Unix milliseconds): the last job's
    /// `created_at` gives the next page, which begins with that job again.
    until: Option<i64>,
}

/// Creates a job in a network (the console, an API key, or for the public network the
/// submit token).
pub async fn start_job(
    state: &AppState,
    access: &Access,
    body: &CreateJob,
) -> Result<JobSummary, AppError> {
    // Features that are switched off are refused before anything else (spec 0020).
    if body.template == protocol::templates::ai::ID
        || body.template == protocol::templates::code::ID
        || body.template == protocol::templates::img::ID
        || body.template == protocol::templates::asr::ID
        || body.template == protocol::templates::chat::ID
    {
        crate::flags::require(&state.db, crate::flags::AI_JOBS, "language-model jobs").await?;
    }
    if body.template == protocol::templates::img::ID {
        crate::flags::require(&state.db, crate::flags::AI_IMAGES, "pictures by a model").await?;
    }
    if body.public == Some(true) && access.network_id != PUBLIC_NETWORK {
        crate::flags::require(
            &state.db,
            crate::flags::PUBLIC_PROGRAMS,
            "programs on the public network",
        )
        .await?;
    }
    if body.template == protocol::templates::chat::ID {
        // One request waits for its answer there; many texts are a job (spec 0067).
        if !templates::chat::is_texts(&body.params) {
            return Err(AppError::BadRequest(
                "one chat request goes through /v1/chat/completions with a private network's key; a job has \"prompts\"".into(),
            ));
        }
        if access.network_id == PUBLIC_NETWORK || body.public == Some(true) {
            return Err(AppError::BadRequest(
                "texts for the larger model stay in a private network".into(),
            ));
        }
    }
    let template = templates::get(&body.template)
        .ok_or_else(|| AppError::BadRequest(format!("unknown template {:?}", body.template)))?;
    if template.template.test_only(&body.params) && !state.config.test_models {
        return Err(AppError::BadRequest(
            "test models run only where SWARM_TEST_MODELS=1".into(),
        ));
    }
    let units = template
        .template
        .split(&body.params)
        .map_err(AppError::BadRequest)?;
    let placement = catalog::place(state, access, body, units.len() as u32).await?;
    if body.template == protocol::templates::asr::ID {
        crate::speech::check_job(&state.db, placement.network_id, &body.params).await?;
    }
    // Inputs the units refer to by hash are stored before any device can ask for them.
    if let Some(bytes) = template.template.blob(&body.params) {
        db::put_blob(&state.db, &bytes).await?;
    }
    let stored = template.template.stored_params(&body.params);
    let (program, params) = match &placement.program {
        Some((program, shown)) => (Some(program), shown),
        None => (None, &stored),
    };
    let job = db::create_job(
        &state.db,
        db::NewJob {
            kernel_sha256: program
                .map(|p| p.sha256.clone())
                .or_else(|| template.sha256.clone()),
            program_id: program.map(|p| p.id),
            owner_network_id: placement.owner_network_id,
            ..db::NewJob::new(
                placement.network_id,
                template,
                params,
                units,
                placement.quorum,
            )
        },
    )
    .await?;
    // Again, now that the job is there: deleting the last other job with the same inputs
    // (spec 0038) may have taken them away in between.
    if let Some(bytes) = template.template.blob(&body.params) {
        db::put_blob(&state.db, &bytes).await?;
    }
    tracing::info!(job_id = %job.id, network_id = %job.network_id, template = %job.template, units = job.units_total, "job created");
    state.publish(
        job.network_id,
        DashboardEvent::JobUpdated { job: job.clone() },
    );
    Ok(job)
}

#[utoipa::path(
    operation_id = "networks_create_job",
    post,
    path = "/api/networks/{id}/jobs",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body = protocol::CreateJob,
    responses((status = 201, description = "Queued", body = protocol::JobSummary), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn create_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateJob>,
) -> Result<(StatusCode, Json<JobSummary>), AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    let job = start_job(&state, &access, &body).await?;
    Ok((StatusCode::CREATED, Json(job)))
}

/// A job of `network_id`, or one it runs on the public network; "not found" otherwise
/// (also for another network's job).
pub async fn job_in(
    state: &AppState,
    network_id: Uuid,
    job_id: Uuid,
) -> Result<JobSummary, AppError> {
    db::get_job(&state.db, job_id)
        .await?
        .filter(|j| j.network_id == network_id || j.owner_network_id == Some(network_id))
        .ok_or(AppError::NotFound)
}

#[utoipa::path(
    operation_id = "networks_get_job",
    get,
    path = "/api/networks/{id}/jobs/{job}",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "The job", body = protocol::JobSummary), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn get_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<JobSummary>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    Ok(Json(job_in(&state, id, job_id).await?))
}

#[utoipa::path(
    operation_id = "networks_cancel_job",
    post,
    path = "/api/networks/{id}/jobs/{job}/cancel",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "Cancelled (or already finished)", body = protocol::JobSummary), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn cancel_job(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<JobSummary>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    job_in(&state, id, job_id).await?;
    let job = crate::api::cancel(&state, job_id).await?;
    journal::by(&access, Did::JobStopped)
        .detail(&job.template)
        .write(&state.db)
        .await?;
    Ok(Json(job))
}

/// The owner accepts the results that wait for a second device (spec 0018): for a job
/// that stalled because only one device is online.
#[utoipa::path(
    operation_id = "networks_accept_unchecked",
    post,
    path = "/api/networks/{id}/jobs/{job}/accept-unchecked",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "Units waiting for a second device are accepted as they are", body = protocol::JobSummary), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn accept_unchecked(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<JobSummary>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    // On the public network the answers are strangers', and the owner of a job there has
    // no say in how they are checked.
    if job_in(&state, id, job_id).await?.network_id != id {
        return Err(AppError::Conflict(
            "results on the public network are always checked".into(),
        ));
    }
    let decided = db::accept_unchecked(&state.db, job_id, &state.config).await?;
    tracing::info!(%job_id, units = decided.len(), "owner accepted results without a second check");
    for (worker_id, completion) in decided {
        crate::ws::announce_decided(&state, worker_id, completion).await;
    }
    let job = job_in(&state, id, job_id).await?;
    journal::by(&access, Did::JobAccepted)
        .detail(&job.template)
        .write(&state.db)
        .await?;
    Ok(Json(job))
}

#[utoipa::path(
    operation_id = "networks_job_image",
    get,
    path = "/api/networks/{id}/jobs/{job}/image.png",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "The image so far", body = Vec<u8>, content_type = "image/png"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn job_image(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<axum::response::Response, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    job_in(&state, id, job_id).await?;
    crate::api::image(&state, job_id).await
}

/// Which prompts of an image job have their picture decided (spec 0028).
#[derive(Serialize, utoipa::ToSchema)]
pub struct Pictures {
    /// Indexes of the prompts whose picture is decided, ascending.
    pub ready: Vec<u32>,
}

#[utoipa::path(
    operation_id = "networks_job_pictures",
    get,
    path = "/api/networks/{id}/jobs/{job}/pictures",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "The prompts whose picture is decided", body = Pictures), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, not an image job, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn job_pictures(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Pictures>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let job = job_in(&state, id, job_id).await?;
    if job.template != protocol::templates::img::ID {
        return Err(AppError::NotFound);
    }
    let ready: Vec<i32> = sqlx::query_scalar(
        "SELECT seq FROM units WHERE job_id = $1 AND status = 'done' ORDER BY seq",
    )
    .bind(job_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Pictures {
        ready: ready.into_iter().map(|s| s as u32).collect(),
    }))
}

#[utoipa::path(
    operation_id = "networks_job_picture",
    get,
    path = "/api/networks/{id}/jobs/{job}/pictures/{index}",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job"), ("index" = u32, Path, description = "The prompt's index, from 0")),
    responses((status = 200, description = "The accepted picture of an image job's prompt (spec 0028)", body = Vec<u8>, content_type = "image/png"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, not decided yet, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn job_picture(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id, index)): Path<(Uuid, Uuid, u32)>,
) -> Result<axum::response::Response, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let job = job_in(&state, id, job_id).await?;
    if job.template != protocol::templates::img::ID {
        return Err(AppError::NotFound);
    }
    let output: Option<Kept> = sqlx::query_scalar(
        "SELECT output FROM units WHERE job_id = $1 AND seq = $2 AND status = 'done'",
    )
    .bind(job_id)
    .bind(index as i32)
    .fetch_optional(&state.db)
    .await?
    .flatten();
    let png = output
        .and_then(|o| crate::templates::img::png_of(&o.0).ok())
        .ok_or(AppError::NotFound)?;
    use axum::response::IntoResponse;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "image/png"),
            // A decided picture never changes.
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        png,
    )
        .into_response())
}
