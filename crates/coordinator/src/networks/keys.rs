use super::*;

// ---------- API keys ----------

#[utoipa::path(
    operation_id = "networks_api_keys",
    get,
    path = "/api/networks/{id}/keys",
    tag = "api keys",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 200, description = "The network's API keys, without the keys", body = Vec<protocol::api::ApiKeyView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn api_keys(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<ApiKeyView>>, AppError> {
    auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let rows: Vec<(Uuid, String, OffsetDateTime, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT id, label, created_at, last_used_at FROM api_keys
         WHERE network_id = $1 AND revoked_at IS NULL ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, label, created_at, last_used_at)| ApiKeyView {
                id,
                label,
                created_at: db::unix_ms(created_at),
                last_used_at: last_used_at.map(db::unix_ms),
            })
            .collect(),
    ))
}

#[utoipa::path(
    operation_id = "networks_create_api_key",
    post,
    path = "/api/networks/{id}/keys",
    tag = "api keys",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body = protocol::api::CreateApiKey,
    responses((status = 201, description = "The key, shown once", body = protocol::api::CreatedApiKey), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn create_api_key(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateApiKey>,
) -> Result<(StatusCode, Json<CreatedApiKey>), AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let label = clean_name(&body.label)?;
    let key = format!("{}{}", auth::API_KEY_PREFIX, auth::random_token());
    let key_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO api_keys (id, network_id, token_hash, label, created_by) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(key_id)
    .bind(id)
    .bind(auth::token_hash(&key))
    .bind(&label)
    .bind(access.account.as_ref().map(|a| a.id))
    .execute(&state.db)
    .await?;
    journal::by(&access, Did::KeyMade)
        .thing(label)
        .write(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(CreatedApiKey { id: key_id, key })))
}

#[utoipa::path(
    operation_id = "networks_revoke_api_key",
    delete,
    path = "/api/networks/{id}/keys/{key}",
    tag = "api keys",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("key" = uuid::Uuid, Path, description = "API key")),
    responses((status = 204, description = "Revoked"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn revoke_api_key(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, key_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let label: Option<String> = sqlx::query_scalar(
        "UPDATE api_keys SET revoked_at = now()
         WHERE id = $2 AND network_id = $1 AND revoked_at IS NULL RETURNING label",
    )
    .bind(id)
    .bind(key_id)
    .fetch_optional(&state.db)
    .await?;
    journal::by(&access, Did::KeyRevoked)
        .thing(label.ok_or(AppError::NotFound)?)
        .write(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
