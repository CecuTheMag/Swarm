use super::*;

// ---------- Members ----------

#[utoipa::path(
    operation_id = "networks_members",
    get,
    path = "/api/networks/{id}/members",
    tag = "members",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 200, description = "The network's members", body = Vec<protocol::api::MemberView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn members(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<MemberView>>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    // A key does work and needs nobody's address.
    let sees_all = access.key.is_none() && access.role >= Role::Admin;
    let me = access.account.map(|a| a.id);
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT a.id, a.name, a.email, m.role FROM memberships m
         JOIN accounts a ON a.id = m.account_id WHERE m.network_id = $1 ORDER BY m.created_at",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|(account_id, name, email, role)| {
                Some(MemberView {
                    account_id,
                    name,
                    email: (sees_all || me == Some(account_id)).then_some(email),
                    role: Role::parse(&role)?,
                })
            })
            .collect(),
    ))
}

async fn owners(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, id: Uuid) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM memberships WHERE network_id = $1 AND role = 'owner'",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Takes back the links a member made that they could no longer make with `role` (None:
/// they are out). A link is as good as its maker's right to give it, or a removed admin
/// could keep one and come back.
async fn end_invites(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    network: Uuid,
    maker: Uuid,
    role: Option<Role>,
) -> sqlx::Result<()> {
    let still: Vec<&str> = [Role::Viewer, Role::Admin, Role::Owner]
        .into_iter()
        .filter(|r| role.is_some_and(|own| own >= Role::Admin && *r <= own))
        .map(Role::as_str)
        .collect();
    sqlx::query(
        "DELETE FROM invites
         WHERE network_id = $1 AND created_by = $2 AND used_at IS NULL AND NOT role = ANY($3)",
    )
    .bind(network)
    .bind(maker)
    .bind(still)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// `PATCH /api/networks/{id}/members/{account}` (owner). A network keeps an owner.
#[utoipa::path(
    operation_id = "networks_update_member",
    patch,
    path = "/api/networks/{id}/members/{account}",
    tag = "members",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("account" = uuid::Uuid, Path, description = "Account")),
    request_body = protocol::api::UpdateMember,
    responses((status = 204, description = "Role changed"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn update_member(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, account_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateMember>,
) -> Result<StatusCode, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Owner).await?;
    let mut tx = state.db.begin().await?;
    one_leaves_at_a_time(&mut tx).await?;
    let current: Option<String> = sqlx::query_scalar(
        "SELECT role FROM memberships WHERE network_id = $1 AND account_id = $2",
    )
    .bind(id)
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await?;
    let current = current.ok_or(AppError::NotFound)?;
    if current == "owner" && body.role != Role::Owner && owners(&mut tx, id).await? <= 1 {
        return Err(AppError::BadRequest("a network needs an owner".into()));
    }
    sqlx::query("UPDATE memberships SET role = $3 WHERE network_id = $1 AND account_id = $2")
        .bind(id)
        .bind(account_id)
        .bind(body.role.as_str())
        .execute(&mut *tx)
        .await?;
    end_invites(&mut tx, id, account_id, Some(body.role)).await?;
    tx.commit().await?;
    if current != body.role.as_str() {
        journal::by(&access, Did::RoleChanged)
            .person(account_id)
            .detail(body.role.as_str())
            .write(&state.db)
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/networks/{id}/members/{account}`: an owner removes anyone, anyone leaves.
#[utoipa::path(
    operation_id = "networks_remove_member",
    delete,
    path = "/api/networks/{id}/members/{account}",
    tag = "members",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("account" = uuid::Uuid, Path, description = "Account")),
    responses((status = 204, description = "Removed"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn remove_member(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, account_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Viewer).await?;
    let me = access.account.as_ref().map(|a| a.id);
    if me != Some(account_id) && access.role < Role::Owner {
        return Err(AppError::Forbidden);
    }
    let mut tx = state.db.begin().await?;
    one_leaves_at_a_time(&mut tx).await?;
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM memberships WHERE network_id = $1 AND account_id = $2",
    )
    .bind(id)
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await?;
    let role = role.ok_or(AppError::NotFound)?;
    if role == "owner" && owners(&mut tx, id).await? <= 1 {
        return Err(AppError::BadRequest("a network needs an owner".into()));
    }
    sqlx::query("DELETE FROM memberships WHERE network_id = $1 AND account_id = $2")
        .bind(id)
        .bind(account_id)
        .execute(&mut *tx)
        .await?;
    end_invites(&mut tx, id, account_id, None).await?;
    tx.commit().await?;
    let line = if me == Some(account_id) {
        journal::by(&access, Did::MemberLeft)
    } else {
        journal::by(&access, Did::MemberRemoved).person(account_id)
    };
    line.write(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/networks/{id}/invites` (admin): a link that adds a member with a role no
/// higher than the inviter's, and creates their account if they have none.
#[utoipa::path(
    operation_id = "networks_invite",
    post,
    path = "/api/networks/{id}/invites",
    tag = "members",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body = protocol::api::CreateInvite,
    responses((status = 201, description = "The link, shown once", body = protocol::api::CreatedInvite), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn invite(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let role = body.role.unwrap_or(Role::Viewer);
    if role > access.role {
        return Err(AppError::Forbidden);
    }
    let created_by = access.account.as_ref().map(|a| a.id);
    let created =
        create_invite(&state, body.email.as_deref(), Some((id, role)), created_by).await?;
    journal::by(&access, Did::Invited)
        .detail(role.as_str())
        .write(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// Stores an invitation and returns its one-time link token.
pub async fn create_invite(
    state: &AppState,
    email: Option<&str>,
    network: Option<(Uuid, Role)>,
    created_by: Option<Uuid>,
) -> Result<CreatedInvite, AppError> {
    let token = auth::random_token();
    let email = email.map(str::trim).filter(|e| !e.is_empty());
    let expires_at: OffsetDateTime = sqlx::query_scalar(
        "INSERT INTO invites (token_hash, email, network_id, role, created_by, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6)) RETURNING expires_at",
    )
    .bind(auth::token_hash(&token))
    .bind(email)
    .bind(network.map(|(id, _)| id))
    .bind(network.map(|(_, role)| role.as_str()))
    .bind(created_by)
    .bind(INVITE_DAYS)
    .fetch_one(&state.db)
    .await?;
    Ok(CreatedInvite {
        token,
        expires_at: db::unix_ms(expires_at),
    })
}
