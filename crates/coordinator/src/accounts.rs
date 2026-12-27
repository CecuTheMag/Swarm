//! Accounts (spec 0010): signing in and out, invitations (the only way to get an
//! account), and the platform admin's view of accounts.

use crate::{
    api::AppError,
    auth::{self, MIN_PASSWORD_LEN, PUBLIC_NETWORK},
    db, journal, networks, second_step,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use protocol::api::{
    AcceptInvite, AccountView, CreateInvite, CreatedInvite, InviteInfo, JournalAction, Login, Me,
    Role,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) fn me(state: &AppState, account: &auth::Account) -> Me {
    Me {
        id: account.id,
        email: account.email.clone(),
        name: account.name.clone(),
        is_admin: account.is_admin,
        second_step: account.second_step,
        second_step_first: second_step_first(state, account),
    }
}

/// Whether an administrator has to switch the second step on before administering.
fn second_step_first(state: &AppState, account: &auth::Account) -> bool {
    account.is_admin && !account.second_step && state.config.admins_need_second_step
}

pub(crate) fn normalize_email(email: &str) -> Result<String, AppError> {
    let email = email.trim().to_lowercase();
    let valid = email.len() <= 254
        && email
            .split_once('@')
            .is_some_and(|(user, domain)| !user.is_empty() && domain.contains('.'));
    if valid {
        Ok(email)
    } else {
        Err(AppError::BadRequest("a valid email address".into()))
    }
}

pub(crate) fn check_password(password: &str) -> Result<(), AppError> {
    if password.chars().count() < MIN_PASSWORD_LEN || password.len() > 1024 {
        return Err(AppError::BadRequest(format!(
            "a password of at least {MIN_PASSWORD_LEN} characters"
        )));
    }
    Ok(())
}

/// As [`check_password`], for a new one: also refuses what is guessed first, such as common
/// passwords, runs of keys, and the person's own name or address (spec 0059).
pub(crate) fn check_new_password(password: &str, own: &[&str]) -> Result<(), AppError> {
    check_password(password)?;
    let mut known: Vec<&str> = own
        .iter()
        .flat_map(|w| w.split(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.chars().count() > 2)
        .collect();
    known.extend(own);
    known.extend([
        "royak",
        "рояк",
        "swarm",
        "parola",
        "парола",
        "uchitel",
        "учител",
        "uchilishte",
        "училище",
        "gimnaziya",
        "гимназия",
        "bulgaria",
        "българия",
        "йцукенг",
        "явертъу",
        "qwertyui",
    ]);
    // Reading only the start keeps a long one from taking the server's time.
    let start: String = password.chars().take(72).collect();
    if zxcvbn::zxcvbn(&start, &known).guesses() < EASY_GUESSES {
        return Err(AppError::BadRequest(
            "a password that is harder to guess".into(),
        ));
    }
    Ok(())
}

/// Fewer than these many guesses in the order of likelihood find an easy password.
const EASY_GUESSES: u64 = 1_000_000;

/// The count wrong passwords for `email` go to: a browser its account signed in from has its
/// own, so nobody can keep a person out by guessing from elsewhere.
async fn counted_as(
    state: &AppState,
    email: &str,
    headers: &HeaderMap,
) -> Result<String, AppError> {
    let Some(token) = auth::cookie(headers, auth::KNOWN_COOKIE) else {
        return Ok(email.to_owned());
    };
    let token = auth::token_hash(&token);
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM known_browsers k JOIN accounts a ON a.id = k.account_id
         WHERE k.token_hash = $1 AND k.expires_at > now() AND lower(a.email) = $2)",
    )
    .bind(&token)
    .bind(email)
    .fetch_one(&state.db)
    .await?;
    Ok(if known {
        format!("browser {}", hex::encode(token))
    } else {
        email.to_owned()
    })
}

/// Starts a session for `account_id`; returns the cookies that carry it and mark the browser
/// as known. A session the browser had before ends.
pub(crate) async fn start_session(
    state: &AppState,
    account_id: Uuid,
    headers: &HeaderMap,
) -> Result<HeaderMap, AppError> {
    let token = auth::random_token();
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(auth::this_session(headers))
        .execute(&state.db)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, account_id, expires_at, device)
         VALUES ($1, $2, now() + make_interval(days => $3), $4)",
    )
    .bind(auth::token_hash(&token))
    .bind(account_id)
    .bind(auth::SESSION_DAYS as i32)
    .bind(auth::device_words(headers))
    .execute(&state.db)
    .await?;
    sqlx::query("UPDATE accounts SET last_login_at = now() WHERE id = $1")
        .bind(account_id)
        .execute(&state.db)
        .await?;
    // Expired sessions are cleared now and then, here rather than by a timer.
    if fastrand::u8(..) == 0 {
        sqlx::query("DELETE FROM sessions WHERE expires_at < now()")
            .execute(&state.db)
            .await?;
    }
    // The same mark is kept when the browser has one of this account.
    let known = auth::cookie(headers, auth::KNOWN_COOKIE).unwrap_or_default();
    let renewed = sqlx::query(
        "UPDATE known_browsers SET expires_at = now() + make_interval(days => $3)
         WHERE token_hash = $1 AND account_id = $2",
    )
    .bind(auth::token_hash(&known))
    .bind(account_id)
    .bind(auth::KNOWN_DAYS as i32)
    .execute(&state.db)
    .await?;
    let known = if renewed.rows_affected() == 1 {
        known
    } else {
        let known = auth::random_token();
        sqlx::query(
            "INSERT INTO known_browsers (token_hash, account_id, expires_at)
             VALUES ($1, $2, now() + make_interval(days => $3))",
        )
        .bind(auth::token_hash(&known))
        .bind(account_id)
        .bind(auth::KNOWN_DAYS as i32)
        .execute(&state.db)
        .await?;
        known
    };
    let secure = state.config.secure_cookies;
    let mut cookies = HeaderMap::new();
    for cookie in [
        auth::session_cookie(&token, headers, secure),
        auth::kept_cookie(
            auth::KNOWN_COOKIE,
            &known,
            auth::KNOWN_DAYS,
            headers,
            secure,
        ),
    ] {
        cookies.append(header::SET_COOKIE, cookie.parse().expect("ASCII cookie"));
    }
    Ok(cookies)
}

/// `POST /api/auth/login`.
#[utoipa::path(
    operation_id = "accounts_login",
    post,
    path = "/api/auth/login",
    tag = "accounts",
    request_body = protocol::api::Login,
    responses((status = 200, description = "Signed in; sets the session cookie", body = protocol::api::Me), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 428, description = "The password is right; a code from the account's authenticator app is needed", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(())
)]
pub async fn login(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<Login>,
) -> Result<Response, AppError> {
    if !auth::same_origin(&state.config.public_hosts, &method, &headers) {
        return Err(AppError::Forbidden);
    }
    // Nothing longer was ever stored, and it must not fill the count of wrong passwords.
    if body.email.len() > 1024 || body.password.len() > 1024 {
        return Err(AppError::BadRequest("wrong email or password".into()));
    }
    let email = body.email.trim().to_lowercase();
    let whose = counted_as(&state, &email, &headers).await?;
    let attempt = state.logins.attempt(&whose).inspect_err(|_| {
        tracing::warn!("sign-in refused: too many wrong passwords");
    })?;
    let row: Option<(Uuid, String, String, String, bool, bool)> = sqlx::query_as(
        "SELECT id, email, name, password_hash, is_admin, totp_on_at IS NOT NULL
         FROM accounts WHERE lower(email) = $1",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?;
    let hash = row.as_ref().map(|r| r.3.clone());
    let valid = auth::check_sign_in(&state, body.password.clone(), hash).await?;
    if !valid {
        // Not the address: people type their passwords there too.
        let account = row.as_ref().map(|r| r.0);
        tracing::warn!(account_id = ?account, "sign-in with a wrong password");
    }
    let Some((id, email_db, name, _, is_admin, second_step)) = row.filter(|_| valid) else {
        attempt.wrong();
        return Err(AppError::BadRequest("wrong email or password".into()));
    };
    attempt.right();
    let account = auth::Account {
        id,
        email: email_db,
        name,
        is_admin,
        second_step,
    };
    if second_step {
        let code = body
            .code
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .ok_or(AppError::SecondStep(
                "a code from the authenticator app is needed",
            ))?;
        second_step::require_code(&state, &account, code).await?;
    }
    let cookies = start_session(&state, id, &headers).await?;
    tracing::info!(account_id = %id, "signed in");
    Ok((cookies, Json(me(&state, &account))).into_response())
}

/// `POST /api/auth/logout`: ends this session.
#[utoipa::path(
    operation_id = "accounts_logout",
    post,
    path = "/api/auth/logout",
    tag = "accounts",
    responses((status = 204, description = "Signed out; clears the cookie"), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn logout(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if !auth::same_origin(&state.config.public_hosts, &method, &headers) {
        return Err(AppError::Forbidden);
    }
    if let Some(token) = auth::session_token(&headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(auth::token_hash(&token))
            .execute(&state.db)
            .await?;
    }
    let clear = auth::clear_session_cookies();
    Ok((clear, StatusCode::NO_CONTENT).into_response())
}

/// `GET /api/me`: the signed-in account, or 401.
#[utoipa::path(
    operation_id = "accounts_current",
    get,
    path = "/api/me",
    tag = "accounts",
    responses((status = 200, description = "The signed-in account", body = protocol::api::Me), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn current(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<Me>, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    Ok(Json(me(&state, &account)))
}

struct InviteRow {
    email: Option<String>,
    network_id: Option<Uuid>,
    role: Option<String>,
    network_name: Option<String>,
    invited_by: Option<String>,
}

/// Email, network, role, network name and inviter's name.
type InviteTuple = (
    Option<String>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Option<String>,
);

async fn open_invite(db: &PgPool, token: &str) -> Result<InviteRow, AppError> {
    let row: Option<InviteTuple> = sqlx::query_as(
        "SELECT i.email, i.network_id, i.role, n.name, a.name FROM invites i
         LEFT JOIN networks n ON n.id = i.network_id
         LEFT JOIN accounts a ON a.id = i.created_by
         WHERE i.token_hash = $1 AND i.used_at IS NULL AND i.expires_at > now()",
    )
    .bind(auth::token_hash(token))
    .fetch_optional(db)
    .await?;
    let (email, network_id, role, network_name, invited_by) = row.ok_or(AppError::NotFound)?;
    Ok(InviteRow {
        email,
        network_id,
        role,
        network_name,
        invited_by,
    })
}

/// `GET /api/invites/{token}`: what the invitation offers.
#[utoipa::path(
    operation_id = "accounts_invite_info",
    get,
    path = "/api/invites/{token}",
    tag = "accounts",
    params(("token" = String, Path, description = "Invitation token")),
    responses((status = 200, description = "What the invitation offers", body = protocol::api::InviteInfo), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(())
)]
pub async fn invite_info(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<InviteInfo>, AppError> {
    let invite = open_invite(&state.db, &token).await?;
    Ok(Json(InviteInfo {
        email: invite.email,
        network_name: invite.network_name,
        role: invite.role.as_deref().and_then(Role::parse),
        invited_by: invite.invited_by,
    }))
}

/// `POST /api/invites/{token}`: a signed-in account joins the invitation's network;
/// anyone else creates an account (and is signed in).
#[utoipa::path(
    operation_id = "accounts_accept_invite",
    post,
    path = "/api/invites/{token}",
    tag = "accounts",
    params(("token" = String, Path, description = "Invitation token")),
    request_body = protocol::api::AcceptInvite,
    responses((status = 200, description = "Accepted; a new account is signed in", body = Object), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(())
)]
pub async fn accept_invite(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(token): Path<String>,
    Json(body): Json<AcceptInvite>,
) -> Result<Response, AppError> {
    if !auth::same_origin(&state.config.public_hosts, &method, &headers) {
        return Err(AppError::Forbidden);
    }
    let invite = open_invite(&state.db, &token).await?;
    let signed_in = auth::session_account(&state, &headers).await?;
    let mut tx = state.db.begin().await?;
    // Marking it used first makes a second, concurrent use find nothing to update.
    let claimed = sqlx::query(
        "UPDATE invites SET used_at = now() WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(auth::token_hash(&token))
    .execute(&mut *tx)
    .await?;
    if claimed.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    let (account_id, new_account) = match &signed_in {
        Some(account) => (account.id, false),
        None => {
            let email = normalize_email(if body.email.trim().is_empty() {
                invite.email.as_deref().unwrap_or_default()
            } else {
                &body.email
            })?;
            let name = body.name.trim();
            if name.is_empty() || name.chars().count() > 80 {
                return Err(AppError::BadRequest("a name of 1 to 80 characters".into()));
            }
            check_new_password(&body.password, &[&email, name])?;
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM accounts WHERE lower(email) = $1)",
            )
            .bind(&email)
            .fetch_one(&mut *tx)
            .await?;
            if taken {
                return Err(AppError::Conflict(
                    "an account with this email exists; sign in and open the link again".into(),
                ));
            }
            let password = body.password.clone();
            let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
                .await
                .map_err(|_| AppError::BadRequest("could not set the password".into()))?;
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO accounts (id, email, name, password_hash) VALUES ($1, $2, $3, $4)",
            )
            .bind(id)
            .bind(&email)
            .bind(name)
            .bind(hash)
            .execute(&mut *tx)
            .await?;
            // What was asked for is there: the request leaves the admin's list.
            sqlx::query("DELETE FROM access_requests WHERE lower(email) = $1")
                .bind(&email)
                .execute(&mut *tx)
                .await?;
            (id, true)
        }
    };
    sqlx::query("UPDATE invites SET used_by = $2 WHERE token_hash = $1")
        .bind(auth::token_hash(&token))
        .bind(account_id)
        .execute(&mut *tx)
        .await?;
    if let (Some(network_id), Some(role)) = (invite.network_id, invite.role.as_deref()) {
        // Joining keeps a higher role the account may already have.
        sqlx::query(
            "INSERT INTO memberships (network_id, account_id, role) VALUES ($1, $2, $3)
             ON CONFLICT (network_id, account_id) DO UPDATE SET role = CASE
                 WHEN memberships.role = 'owner' OR EXCLUDED.role = 'viewer' AND memberships.role = 'admin'
                 THEN memberships.role ELSE EXCLUDED.role END",
        )
        .bind(network_id)
        .bind(account_id)
        .bind(role)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    if let (Some(network), Some(role)) = (invite.network_id, invite.role) {
        journal::by_account(account_id, Some(network), JournalAction::MemberJoined)
            .detail(role)
            .write(&state.db)
            .await?;
    }
    tracing::info!(%account_id, new_account, "invitation accepted");
    let mut response = Json(serde_json::json!({ "network_id": invite.network_id })).into_response();
    if new_account {
        let cookies = start_session(&state, account_id, &headers).await?;
        response.headers_mut().extend(cookies);
    }
    Ok(response)
}

pub(crate) async fn require_admin(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
) -> Result<auth::Account, AppError> {
    let account = auth::require_account(state, method, headers).await?;
    if !account.is_admin {
        return Err(AppError::Forbidden);
    }
    if second_step_first(state, &account) {
        return Err(AppError::SecondStep(
            "administrators switch on the second step first",
        ));
    }
    Ok(account)
}

/// `POST /api/admin/invites` (platform admin): an invitation to create an account.
#[utoipa::path(
    operation_id = "accounts_admin_invite",
    post,
    path = "/api/admin/invites",
    tag = "platform admin",
    request_body = protocol::api::CreateInvite,
    responses((status = 201, description = "The link, shown once", body = protocol::api::CreatedInvite), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn admin_invite(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<CreateInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    let admin = require_admin(&state, &method, &headers).await?;
    let created =
        networks::create_invite(&state, body.email.as_deref(), None, Some(admin.id)).await?;
    journal::by_account(admin.id, None, JournalAction::Invited)
        .write(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `GET /api/admin/accounts` (platform admin).
#[utoipa::path(
    operation_id = "accounts_admin_accounts",
    get,
    path = "/api/admin/accounts",
    tag = "platform admin",
    responses((status = 200, description = "All accounts", body = Vec<protocol::api::AccountView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn admin_accounts(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<Vec<AccountView>>, AppError> {
    require_admin(&state, &method, &headers).await?;
    type Row = (
        Uuid,
        String,
        String,
        bool,
        bool,
        OffsetDateTime,
        Option<OffsetDateTime>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, email, name, is_admin, totp_on_at IS NOT NULL, created_at, last_login_at
         FROM accounts
             ORDER BY created_at",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, email, name, is_admin, second_step, created_at, last_login_at)| AccountView {
                    id,
                    email,
                    name,
                    is_admin,
                    second_step,
                    created_at: db::unix_ms(created_at),
                    last_login_at: last_login_at.map(db::unix_ms),
                },
            )
            .collect(),
    ))
}

/// Creates or updates a platform admin with `password`, owner of the public network.
/// For `coordinator admin-create` and `SWARM_BOOTSTRAP_ADMIN` (development and tests).
pub async fn ensure_admin(db: &PgPool, email: &str, password: &str) -> anyhow::Result<Uuid> {
    let email = normalize_email(email).map_err(|e| anyhow::anyhow!("{e}"))?;
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password)).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO accounts (id, email, name, password_hash, is_admin)
         VALUES ($1, $2, $3, $4, true)
         ON CONFLICT ((lower(email))) DO UPDATE SET password_hash = EXCLUDED.password_hash, is_admin = true
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(&email)
    .bind(email.split('@').next().unwrap_or("admin"))
    .bind(hash)
    .fetch_one(db)
    .await?;
    sqlx::query(
        "INSERT INTO memberships (network_id, account_id, role) VALUES ($1, $2, 'owner')
         ON CONFLICT (network_id, account_id) DO UPDATE SET role = 'owner'",
    )
    .bind(PUBLIC_NETWORK)
    .bind(id)
    .execute(db)
    .await?;
    Ok(id)
}

/// Gives an existing account a new password and ends all its sessions; returns false when
/// there is no such account. `coordinator password-reset EMAIL` on the server, for a
/// forgotten password or a password that leaked.
pub async fn reset_password(db: &PgPool, email: &str, password: &str) -> anyhow::Result<bool> {
    let email = normalize_email(email).map_err(|e| anyhow::anyhow!("{e}"))?;
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password)).await?;
    let mut tx = db.begin().await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE accounts SET password_hash = $2 WHERE lower(email) = $1 RETURNING id",
    )
    .bind(&email)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(false);
    };
    sqlx::query("DELETE FROM sessions WHERE account_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_and_passwords_are_checked() {
        assert_eq!(normalize_email(" Ana@School.BG ").unwrap(), "ana@school.bg");
        assert!(normalize_email("ana").is_err());
        assert!(normalize_email("@school.bg").is_err());
        assert!(normalize_email("ana@school").is_err());
        assert!(check_password("short").is_err());
        assert!(check_password("long enough pass").is_ok());
        let own = ["ana@school.bg", "Ана Иванова"];
        let ok = |password| check_new_password(password, &own).is_ok();
        for easy in [
            "anaivanova",
            "Ана Иванова",
            "ana@school.bg",
            "йцукенгшщз",
            "qwerty12345",
        ] {
            assert!(!ok(easy), "{easy}");
        }
        for good in [
            "първа парола",
            "парола на Ана",
            "a teacher password",
            "зелен трамвай 5",
        ] {
            assert!(ok(good), "{good}");
        }
    }
}
