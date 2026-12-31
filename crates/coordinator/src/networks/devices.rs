use super::*;

// ---------- Devices ----------

#[derive(FromRow)]
struct DeviceRow {
    id: Uuid,
    name: Option<String>,
    number: Option<i32>,
    status: String,
    paused: bool,
    backend: String,
    vendor: String,
    architecture: String,
    units_done: i32,
    first_seen_at: OffsetDateTime,
    last_seen_at: OffsetDateTime,
    client_version: Option<String>,
    resting: bool,
    blocked: bool,
}

/// `GET /api/networks/{id}/devices`: waiting ones first, then by last seen.
#[utoipa::path(
    operation_id = "networks_devices",
    get,
    path = "/api/networks/{id}/devices",
    tag = "devices",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 200, description = "The network's devices", body = Vec<protocol::api::DeviceView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn devices(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<DeviceView>>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let rows: Vec<DeviceRow> = sqlx::query_as(
        "SELECT id, name, number, status, paused, backend, vendor, architecture, units_done,
                first_seen_at, last_seen_at, client_version,
                COALESCE(resting_at > now() - make_interval(secs => $2), false) AS resting,
                EXISTS (SELECT 1 FROM clients c
                        WHERE c.id = devices.client_id AND c.banned_at IS NOT NULL) AS blocked
         FROM devices WHERE network_id = $1 AND status <> 'removed'
         ORDER BY status = 'pending' DESC, last_seen_at DESC LIMIT 2000",
    )
    .bind(id)
    // One check-in may be lost.
    .bind(f64::from(protocol::CHECK_IN_EVERY_S) * 2.5)
    .fetch_all(&state.db)
    .await?;
    let online = state.online_devices(id);
    Ok(Json(
        rows.into_iter()
            .map(|r| DeviceView {
                id: r.id,
                name: r.name,
                number: r.number.and_then(|n| u32::try_from(n).ok()),
                status: if r.status == "pending" {
                    DeviceStatus::Pending
                } else {
                    DeviceStatus::Active
                },
                paused: r.paused,
                backend: serde_json::from_value(serde_json::Value::String(r.backend))
                    .unwrap_or(protocol::Backend::Native),
                vendor: r.vendor,
                architecture: r.architecture,
                units_done: r.units_done.max(0) as u32,
                online: online.contains(&r.id),
                first_seen_at: db::unix_ms(r.first_seen_at),
                last_seen_at: db::unix_ms(r.last_seen_at),
                client_version: r.client_version,
                resting: r.resting && !online.contains(&r.id),
                blocked: r.blocked,
            })
            .collect(),
    ))
}

/// `PATCH /api/networks/{id}/devices/{device}`: rename, pause, resume, approve (admin).
#[utoipa::path(
    operation_id = "networks_update_device",
    patch,
    path = "/api/networks/{id}/devices/{device}",
    tag = "devices",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("device" = uuid::Uuid, Path, description = "Device")),
    request_body = protocol::api::UpdateDevice,
    responses((status = 204, description = "Updated"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn update_device(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, device_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateDevice>,
) -> Result<StatusCode, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let name = match &body.name {
        Some(n) if n.trim().is_empty() => Some(None),
        Some(n) => Some(Some(clean_name(n)?)),
        None => None,
    };
    let updated: Option<(Option<String>, bool)> = sqlx::query_as(
        "WITH old AS (SELECT id, status FROM devices WHERE id = $2 FOR UPDATE)
         UPDATE devices d SET
             name = CASE WHEN $3 THEN $4 ELSE d.name END,
             paused = COALESCE($5, d.paused),
             status = CASE WHEN $6 AND d.status = 'pending' THEN 'active' ELSE d.status END
         FROM old
         WHERE d.id = old.id AND d.network_id = $1 AND d.status <> 'removed'
         RETURNING coalesce(d.name, 'Компютър ' || d.number), old.status = 'pending' AND d.status = 'active'",
    )
    .bind(id)
    .bind(device_id)
    .bind(name.is_some())
    .bind(name.flatten())
    .bind(body.paused)
    .bind(body.approve == Some(true))
    .fetch_optional(&state.db)
    .await?;
    let (name, approved) = updated.ok_or(AppError::NotFound)?;
    if approved {
        journal::by(&access, Did::DeviceApproved)
            .thing(name.unwrap_or_default())
            .write(&state.db)
            .await?;
    }
    state.refresh_device(device_id);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/networks/{id}/devices/{device}` (admin): the device leaves and cannot
/// join this network again with the same browser.
#[utoipa::path(
    operation_id = "networks_remove_device",
    delete,
    path = "/api/networks/{id}/devices/{device}",
    tag = "devices",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("device" = uuid::Uuid, Path, description = "Device")),
    responses((status = 204, description = "Removed"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn remove_device(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, device_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let removed: Option<Option<String>> = sqlx::query_scalar(
        "UPDATE devices SET status = 'removed'
         WHERE id = $2 AND network_id = $1 AND status <> 'removed'
         RETURNING coalesce(name, 'Компютър ' || number)",
    )
    .bind(id)
    .bind(device_id)
    .fetch_optional(&state.db)
    .await?;
    let name = removed.ok_or(AppError::NotFound)?;
    journal::by(&access, Did::DeviceRemoved)
        .thing(name.unwrap_or_default())
        .write(&state.db)
        .await?;
    state.refresh_device(device_id);
    Ok(StatusCode::NO_CONTENT)
}
