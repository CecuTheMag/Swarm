//! A person's own account (spec 0044): asking for one or for a new password, the one-time
//! links that answer, and changing or deleting the account. Nothing here sends mail: the
//! platform admin sends the links.

use crate::{
    accounts::{
        check_new_password, check_password, me, normalize_email, require_admin, start_session,
    },
    api::AppError,
    auth, db, flags, journal, networks,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
use protocol::api::{
    AccessKind, AccessRequestView, AskAccess, ChangePassword, DeleteMe, JournalAction, Me,
    OneTimeLink, PasswordLinkInfo, SessionView, SetPassword, UpdateMe,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// Requests kept at once: anyone may ask, so the table must not grow without end.
pub const MAX_REQUESTS: i64 = 200;
pub const REQUEST_DAYS: i32 = 30;
const PASSWORD_LINK_HOURS: i32 = 48;

fn short(text: &str, max: usize, what: &str) -> Result<String, AppError> {
    let text = text.trim();
    if text.chars().count() > max {
        return Err(AppError::BadRequest(format!(
            "{what} of at most {max} characters"
        )));
    }
    Ok(text.to_owned())
}

fn check_name(name: &str) -> Result<String, AppError> {
    let name = short(name, 80, "a name")?;
    if name.is_empty() {
        return Err(AppError::BadRequest("a name of 1 to 80 characters".into()));
    }
    Ok(name)
}

async fn hashed(password: String) -> Result<String, AppError> {
    tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(|_| AppError::BadRequest("could not set the password".into()))
}

/// `POST /api/access-requests`: asks the platform admin for an account or a new password.
/// Answers alike whether or not there is an account with this email.
#[utoipa::path(
    operation_id = "own_account_ask",
    post,
    path = "/api/access-requests",
    tag = "accounts",
    request_body = protocol::api::AskAccess,
    responses((status = 202, description = "Asked; says nothing about whether the account exists"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(())
)]
pub async fn ask(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<AskAccess>,
) -> Result<StatusCode, AppError> {
    if !auth::same_origin(&state.config.public_hosts, &method, &headers) {
        return Err(AppError::Forbidden);
    }
    flags::require(&state.db, flags::ACCESS_REQUESTS, "requests for access").await?;
    let email = normalize_email(&body.email)?;
    let name = match body.kind {
        AccessKind::Access => check_name(&body.name)?,
        AccessKind::Password => short(&body.name, 80, "a name")?,
    };
    let note = short(&body.note, 500, "a note")?;
    sqlx::query("DELETE FROM access_requests WHERE created_at < now() - make_interval(days => $1)")
        .bind(REQUEST_DAYS)
        .execute(&state.db)
        .await?;
    // One per email: asking again replaces it, and is news to the admin again.
    let asked = sqlx::query(
        "INSERT INTO access_requests (id, email, name, note, kind)
         SELECT $1, $2, $3, $4, $5
         WHERE (SELECT count(*) FROM access_requests WHERE lower(email) <> $2) < $6
         ON CONFLICT (lower(email)) DO UPDATE SET name = EXCLUDED.name, note = EXCLUDED.note,
             kind = EXCLUDED.kind, created_at = now(), answered_at = NULL",
    )
    .bind(Uuid::now_v7())
    .bind(&email)
    .bind(name)
    .bind(note)
    .bind(kind_str(body.kind))
    .bind(MAX_REQUESTS)
    .execute(&state.db)
    .await?;
    if asked.rows_affected() == 0 {
        tracing::warn!("too many open requests for access");
        return Err(AppError::TooManyRequests);
    }
    Ok(StatusCode::ACCEPTED)
}

fn kind_str(kind: AccessKind) -> &'static str {
    match kind {
        AccessKind::Access => "access",
        AccessKind::Password => "password",
    }
}

type RequestRow = (
    Uuid,
    String,
    String,
    String,
    String,
    bool,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

/// `GET /api/admin/access-requests` (platform admin): the unanswered ones first.
#[utoipa::path(
    operation_id = "own_account_requests",
    get,
    path = "/api/admin/access-requests",
    tag = "platform admin",
    responses((status = 200, description = "Requests for access or a new password", body = Vec<protocol::api::AccessRequestView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn requests(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<Vec<AccessRequestView>>, AppError> {
    require_admin(&state, &method, &headers).await?;
    let rows: Vec<RequestRow> = sqlx::query_as(
        "SELECT r.id, r.kind, r.email, r.name, r.note,
                EXISTS (SELECT 1 FROM accounts a WHERE lower(a.email) = lower(r.email)),
                r.created_at, r.answered_at
         FROM access_requests r
         WHERE r.created_at >= now() - make_interval(days => $1)
         ORDER BY r.answered_at IS NOT NULL, r.created_at",
    )
    .bind(REQUEST_DAYS)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, kind, email, name, note, has_account, created_at, answered_at)| {
                    AccessRequestView {
                        id,
                        kind: if kind == "password" {
                            AccessKind::Password
                        } else {
                            AccessKind::Access
                        },
                        email,
                        name,
                        note,
                        has_account,
                        created_at: db::unix_ms(created_at),
                        answered_at: answered_at.map(db::unix_ms),
                    }
                },
            )
            .collect(),
    ))
}

/// A link that sets a new password for the account; it replaces an older one.
async fn password_link(state: &AppState, account: Uuid) -> Result<OneTimeLink, AppError> {
    let token = auth::random_token();
    let (email, expires_at): (String, OffsetDateTime) = sqlx::query_as(
        "WITH link AS (
             INSERT INTO password_links (token_hash, account_id, expires_at)
             SELECT $1, id, now() + make_interval(hours => $3) FROM accounts WHERE id = $2
             ON CONFLICT (account_id) DO UPDATE SET token_hash = EXCLUDED.token_hash,
                 created_at = now(), expires_at = EXCLUDED.expires_at
             RETURNING account_id, expires_at)
         SELECT a.email, link.expires_at FROM link JOIN accounts a ON a.id = link.account_id",
    )
    .bind(auth::token_hash(&token))
    .bind(account)
    .bind(PASSWORD_LINK_HOURS)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(OneTimeLink {
        kind: AccessKind::Password,
        token,
        email,
        expires_at: db::unix_ms(expires_at),
    })
}

/// `POST /api/admin/access-requests/{id}/link` (platform admin): answers a request with an
/// invitation, or a link for a new password if there is an account.
#[utoipa::path(
    operation_id = "own_account_answer",
    post,
    path = "/api/admin/access-requests/{id}/link",
    tag = "platform admin",
    params(("id" = uuid::Uuid, Path, description = "Request")),
    responses((status = 201, description = "The link, shown once", body = protocol::api::OneTimeLink), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn answer(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<OneTimeLink>), AppError> {
    let admin = require_admin(&state, &method, &headers).await?;
    let (email, account): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT r.email, a.id FROM access_requests r
         LEFT JOIN accounts a ON lower(a.email) = lower(r.email) WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let link = match account {
        Some(account) => password_link(&state, account).await?,
        None => {
            let invite =
                networks::create_invite(&state, Some(&email), None, Some(admin.id)).await?;
            OneTimeLink {
                kind: AccessKind::Access,
                token: invite.token,
                email,
                expires_at: invite.expires_at,
            }
        }
    };
    sqlx::query("UPDATE access_requests SET answered_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    let line = match account {
        Some(account) => {
            journal::by_account(admin.id, None, JournalAction::PasswordLinkMade).person(account)
        }
        None => journal::by_account(admin.id, None, JournalAction::Invited),
    };
    line.write(&state.db).await?;
    tracing::info!(admin = %admin.id, kind = ?link.kind, "request for access answered");
    Ok((StatusCode::CREATED, Json(link)))
}

/// `DELETE /api/admin/access-requests/{id}` (platform admin).
#[utoipa::path(
    operation_id = "own_account_dismiss",
    delete,
    path = "/api/admin/access-requests/{id}",
    tag = "platform admin",
    params(("id" = uuid::Uuid, Path, description = "Request")),
    responses((status = 204, description = "Removed"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn dismiss(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let admin = require_admin(&state, &method, &headers).await?;
    let gone = sqlx::query("DELETE FROM access_requests WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    if gone.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    journal::by_account(admin.id, None, JournalAction::RequestDismissed)
        .write(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/accounts/{id}/password-link` (platform admin).
#[utoipa::path(
    operation_id = "own_account_admin_password_link",
    post,
    path = "/api/admin/accounts/{id}/password-link",
    tag = "platform admin",
    params(("id" = uuid::Uuid, Path, description = "Account")),
    responses((status = 201, description = "The link, shown once", body = protocol::api::OneTimeLink), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn admin_password_link(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<OneTimeLink>), AppError> {
    let admin = require_admin(&state, &method, &headers).await?;
    let link = password_link(&state, id).await?;
    tracing::info!(admin = %admin.id, account_id = %id, "password link made");
    journal::by_account(admin.id, None, JournalAction::PasswordLinkMade)
        .person(id)
        .write(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(link)))
}

/// `GET /api/password-links/{token}`: whose password the link sets.
#[utoipa::path(
    operation_id = "own_account_password_link_info",
    get,
    path = "/api/password-links/{token}",
    tag = "accounts",
    params(("token" = String, Path, description = "Token of the link")),
    responses((status = 200, description = "Whose password the link sets", body = protocol::api::PasswordLinkInfo), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(())
)]
pub async fn password_link_info(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<PasswordLinkInfo>, AppError> {
    let (email, name): (String, String) = sqlx::query_as(
        "SELECT a.email, a.name FROM password_links l JOIN accounts a ON a.id = l.account_id
         WHERE l.token_hash = $1 AND l.expires_at > now()",
    )
    .bind(auth::token_hash(&token))
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(PasswordLinkInfo { email, name }))
}

/// `POST /api/password-links/{token}`: sets the password, ends every session of the
/// account and signs in.
#[utoipa::path(
    operation_id = "own_account_use_password_link",
    post,
    path = "/api/password-links/{token}",
    tag = "accounts",
    params(("token" = String, Path, description = "Token of the link")),
    request_body = protocol::api::SetPassword,
    responses((status = 200, description = "Password set; signed in", body = protocol::api::Me), (status = 204, description = "Password set; the account signs in with a code too, so sign in with both"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(())
)]
pub async fn use_password_link(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(token): Path<String>,
    Json(body): Json<SetPassword>,
) -> Result<Response, AppError> {
    if !auth::same_origin(&state.config.public_hosts, &method, &headers) {
        return Err(AppError::Forbidden);
    }
    check_password(&body.password)?;
    let mut tx = state.db.begin().await?;
    // Deleting it first makes a second, concurrent use find nothing.
    let account: Uuid = sqlx::query_scalar(
        "DELETE FROM password_links WHERE token_hash = $1 AND expires_at > now()
         RETURNING account_id",
    )
    .bind(auth::token_hash(&token))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let (email, name, is_admin, second_step): (String, String, bool, bool) = sqlx::query_as(
        "UPDATE accounts SET password_hash = $2 WHERE id = $1
         RETURNING email, name, is_admin, totp_on_at IS NOT NULL",
    )
    .bind(account)
    .bind(hashed(body.password.clone()).await?)
    .fetch_one(&mut *tx)
    .await?;
    // Refused only now that the link says whose it is; nothing is committed yet.
    check_new_password(&body.password, &[&email, &name])?;
    for sql in [
        "DELETE FROM sessions WHERE account_id = $1",
        "DELETE FROM known_browsers WHERE account_id = $1",
    ] {
        sqlx::query(sql).bind(account).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM access_requests WHERE lower(email) = lower($1)")
        .bind(&email)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.logins.succeeded(&email.to_lowercase());
    tracing::info!(account_id = %account, "password set with a link");
    // The link stands in for the password, not for the code.
    if second_step {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let cookies = start_session(&state, account, &headers).await?;
    let account = auth::Account {
        id: account,
        email,
        name,
        is_admin,
        second_step,
    };
    Ok((cookies, Json(me(&state, &account))).into_response())
}

/// `PATCH /api/me`: the account's name.
#[utoipa::path(
    operation_id = "own_account_update",
    patch,
    path = "/api/me",
    tag = "accounts",
    request_body = protocol::api::UpdateMe,
    responses((status = 200, description = "The signed-in account", body = protocol::api::Me), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn update(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<UpdateMe>,
) -> Result<Json<Me>, AppError> {
    let mut account = auth::require_account(&state, &method, &headers).await?;
    account.name = check_name(&body.name)?;
    sqlx::query("UPDATE accounts SET name = $2 WHERE id = $1")
        .bind(account.id)
        .bind(&account.name)
        .execute(&state.db)
        .await?;
    Ok(Json(me(&state, &account)))
}

/// The signed-in account, once `password` is confirmed to be its own. Wrong ones are limited
/// as at sign-in, so an unlocked computer is no way to guess it.
pub(crate) async fn confirmed(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    password: String,
) -> Result<auth::Account, AppError> {
    let account = auth::require_account(state, method, headers).await?;
    // Its own count: whoever guesses at the sign-in page must not stop someone signed in.
    let whose = format!("password of {}", account.id);
    let attempt = state.logins.attempt(&whose)?;
    let hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM accounts WHERE id = $1")
            .bind(account.id)
            .fetch_optional(&state.db)
            .await?;
    if !auth::check_sign_in(state, password, hash).await? {
        attempt.wrong();
        return Err(AppError::BadRequest("wrong password".into()));
    }
    attempt.right();
    Ok(account)
}

/// `POST /api/me/password`: a new password; ends the account's other sessions.
#[utoipa::path(
    operation_id = "own_account_change_password",
    post,
    path = "/api/me/password",
    tag = "accounts",
    request_body = protocol::api::ChangePassword,
    responses((status = 204, description = "Changed; the other sessions ended"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn change_password(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<ChangePassword>,
) -> Result<StatusCode, AppError> {
    check_password(&body.password)?;
    let account = confirmed(&state, &method, &headers, body.current).await?;
    check_new_password(&body.password, &[&account.email, &account.name])?;
    let hash = hashed(body.password).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE accounts SET password_hash = $2 WHERE id = $1")
        .bind(account.id)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND token_hash <> $2")
        .bind(account.id)
        .bind(auth::this_session(&headers))
        .execute(&mut *tx)
        .await?;
    // Whoever knew the old password may have made a browser of theirs known.
    sqlx::query("DELETE FROM known_browsers WHERE account_id = $1")
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
    // A link made for the forgotten password is of no use any more.
    sqlx::query("DELETE FROM password_links WHERE account_id = $1")
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(account_id = %account.id, "password changed");
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/me/sign-out-others`: ends every session but this one.
#[utoipa::path(
    operation_id = "own_account_sign_out_others",
    post,
    path = "/api/me/sign-out-others",
    tag = "accounts",
    responses((status = 204, description = "The other sessions ended"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn sign_out_others(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND token_hash <> $2")
        .bind(account.id)
        .bind(auth::this_session(&headers))
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/me/sessions`: where the account is open.
#[utoipa::path(
    operation_id = "own_account_sessions",
    get,
    path = "/api/me/sessions",
    tag = "accounts",
    responses((status = 200, description = "The account's sessions, last used first", body = Vec<protocol::api::SessionView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn sessions(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<Vec<SessionView>>, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    Ok(Json(open_sessions(&state.db, account.id, &headers).await?))
}

/// The sessions of `account`, the one that asks first, then the last used.
pub(crate) async fn open_sessions(
    db: &PgPool,
    account: Uuid,
    headers: &HeaderMap,
) -> sqlx::Result<Vec<SessionView>> {
    let rows: Vec<(Uuid, String, OffsetDateTime, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT id, device, created_at, last_used_at, token_hash = $2 FROM sessions
         WHERE account_id = $1 AND expires_at > now()
           AND last_used_at > now() - make_interval(days => $3)
         ORDER BY token_hash = $2 DESC, last_used_at DESC",
    )
    .bind(account)
    .bind(auth::this_session(headers))
    .bind(auth::IDLE_DAYS)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, device, since, last_used, this)| SessionView {
            id,
            device,
            since: db::unix_ms(since),
            last_used: db::unix_ms(last_used),
            this,
        })
        .collect())
}

/// `DELETE /api/me/sessions/{id}`: signs one of them out.
#[utoipa::path(
    operation_id = "own_account_end_session",
    delete,
    path = "/api/me/sessions/{id}",
    tag = "accounts",
    params(("id" = uuid::Uuid, Path, description = "Session id")),
    responses((status = 204, description = "Ended"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn end_session(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    let ended = sqlx::query("DELETE FROM sessions WHERE id = $1 AND account_id = $2")
        .bind(id)
        .bind(account.id)
        .execute(&state.db)
        .await?;
    if ended.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Until the transaction ends nobody else leaves, is removed or loses a role: two last
/// owners or admins leaving together would each see the other still there.
pub(crate) async fn one_leaves_at_a_time(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('delete account'))")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// `POST /api/me/delete`: deletes the signed-in account. Refused while a network would be
/// left without an owner, or the platform without an admin.
#[utoipa::path(
    operation_id = "own_account_delete",
    post,
    path = "/api/me/delete",
    tag = "accounts",
    request_body = protocol::api::DeleteMe,
    responses((status = 204, description = "Deleted; clears the cookie"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn delete(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<DeleteMe>,
) -> Result<Response, AppError> {
    let account = confirmed(&state, &method, &headers, body.password).await?;
    let mut tx = state.db.begin().await?;
    one_leaves_at_a_time(&mut tx).await?;
    let last_admin: bool = sqlx::query_scalar(
        "SELECT is_admin AND NOT EXISTS (SELECT 1 FROM accounts WHERE is_admin AND id <> $1)
         FROM accounts WHERE id = $1",
    )
    .bind(account.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::Unauthorized)?;
    if last_admin {
        return Err(AppError::Conflict("the only platform admin".into()));
    }
    let left_alone: Vec<String> = sqlx::query_scalar(
        "SELECT n.name FROM memberships m JOIN networks n ON n.id = m.network_id
         WHERE m.account_id = $1 AND m.role = 'owner' AND NOT EXISTS (
             SELECT 1 FROM memberships o
             WHERE o.network_id = m.network_id AND o.role = 'owner' AND o.account_id <> $1)
         ORDER BY n.name",
    )
    .bind(account.id)
    .fetch_all(&mut *tx)
    .await?;
    if !left_alone.is_empty() {
        return Err(AppError::Conflict(format!(
            "the only owner of: {}",
            left_alone.join(", ")
        )));
    }
    for sql in [
        "DELETE FROM access_requests WHERE lower(email) = lower($1)",
        "DELETE FROM invites WHERE lower(email) = lower($1)",
    ] {
        sqlx::query(sql)
            .bind(&account.email)
            .execute(&mut *tx)
            .await?;
    }
    // Invitations it gave and nobody used end with it: nobody is left to answer for them.
    sqlx::query("DELETE FROM invites WHERE created_by = $1 AND used_at IS NULL")
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
    // Memberships, sessions and links go with it; what it made stays, without its name.
    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(account_id = %account.id, "account deleted by its owner");
    Ok((auth::clear_session_cookies(), StatusCode::NO_CONTENT).into_response())
}
