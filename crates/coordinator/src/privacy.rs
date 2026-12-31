//! What is kept about a person (spec 0055): all of it in one file for them, and nothing for
//! longer than the site's privacy page says.

use crate::{
    api::AppError,
    auth, db, journal,
    own_account::{self, REQUEST_DAYS},
    state::AppState,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, Method, header},
    response::{IntoResponse, Response},
};
use protocol::api::{
    JournalAction, MyData, MyInvitation, MyJournalLine, MyNetwork, MyRequest, Role,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Line {
    at: OffsetDateTime,
    network: Option<String>,
    action: String,
    by_me: bool,
    to_me: bool,
    thing: Option<String>,
    detail: Option<String>,
}

async fn networks_of(db: &PgPool, account: Uuid) -> sqlx::Result<Vec<MyNetwork>> {
    let networks: Vec<(String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT n.name, m.role, m.created_at FROM memberships m
         JOIN networks n ON n.id = m.network_id WHERE m.account_id = $1 ORDER BY m.created_at",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    Ok(networks
        .into_iter()
        .filter_map(|(network, role, since)| {
            Some(MyNetwork {
                network,
                role: Role::parse(&role)?,
                since: db::unix_ms(since),
            })
        })
        .collect())
}

async fn invitations_of(
    db: &PgPool,
    account: Uuid,
    email: &str,
) -> sqlx::Result<Vec<MyInvitation>> {
    let invitations: Vec<(Option<String>, OffsetDateTime, Option<OffsetDateTime>)> =
        sqlx::query_as(
            "SELECT n.name, i.created_at, i.used_at FROM invites i
             LEFT JOIN networks n ON n.id = i.network_id
             WHERE lower(i.email) = lower($2) OR i.used_by = $1 ORDER BY i.created_at",
        )
        .bind(account)
        .bind(email)
        .fetch_all(db)
        .await?;
    Ok(invitations
        .into_iter()
        .map(|(network, sent, used)| MyInvitation {
            network,
            sent_at: db::unix_ms(sent),
            used_at: used.map(db::unix_ms),
        })
        .collect())
}

async fn requests_of(db: &PgPool, email: &str) -> sqlx::Result<Vec<MyRequest>> {
    let requests: Vec<(String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT name, note, created_at FROM access_requests WHERE lower(email) = lower($1)",
    )
    .bind(email)
    .fetch_all(db)
    .await?;
    Ok(requests
        .into_iter()
        .map(|(name, note, sent)| MyRequest {
            name,
            note,
            sent_at: db::unix_ms(sent),
        })
        .collect())
}

async fn journal_of(db: &PgPool, account: Uuid) -> sqlx::Result<Vec<MyJournalLine>> {
    // The names of others in the same lines are theirs, not this person's.
    let journal: Vec<Line> = sqlx::query_as(
        "SELECT j.at, n.name AS network, j.action, j.actor_id IS NOT DISTINCT FROM $1 AS by_me,
                    j.person_id IS NOT DISTINCT FROM $1 AS to_me, j.thing, j.detail
             FROM journal j LEFT JOIN networks n ON n.id = j.network_id
             WHERE (j.actor_id = $1 OR j.person_id = $1)
               AND j.at > now() - make_interval(days => $2)
             ORDER BY j.id",
    )
    .bind(account)
    .bind(journal::KEEP_DAYS)
    .fetch_all(db)
    .await?;

    Ok(journal
        .into_iter()
        .filter_map(|l| {
            Some(MyJournalLine {
                at: db::unix_ms(l.at),
                network: l.network,
                action: JournalAction::parse(&l.action)?,
                by_me: l.by_me,
                to_me: l.to_me,
                thing: l.thing,
                detail: l.detail,
            })
        })
        .collect())
}

/// `GET /api/me/export`: everything kept about the account, as a file.
#[utoipa::path(
    operation_id = "privacy_export",
    get,
    path = "/api/me/export",
    tag = "accounts",
    responses((status = 200, description = "Everything kept about the account", body = protocol::api::MyData), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn export(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    let db = &state.db;
    let (created, last_login, second_step_since): (
        OffsetDateTime,
        Option<OffsetDateTime>,
        Option<OffsetDateTime>,
    ) = sqlx::query_as("SELECT created_at, last_login_at, totp_on_at FROM accounts WHERE id = $1")
        .bind(account.id)
        .fetch_one(db)
        .await?;
    let data = MyData {
        written_at: db::unix_ms(OffsetDateTime::now_utc()),
        email: account.email.clone(),
        name: account.name.clone(),
        platform_admin: account.is_admin,
        created_at: db::unix_ms(created),
        last_login_at: last_login.map(db::unix_ms),
        second_step_since: second_step_since.map(db::unix_ms),
        networks: networks_of(db, account.id).await?,
        sessions: own_account::open_sessions(db, account.id, &headers).await?,
        invitations: invitations_of(db, account.id, &account.email).await?,
        requests: requests_of(db, &account.email).await?,
        journal: journal_of(db, account.id).await?,
    };
    Ok((
        [
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"royak-my-data.json\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Json(data),
    )
        .into_response())
}

/// How long an invitation nobody used stays after it ran out, so that whoever sent it can
/// see that it was not taken.
pub const LAPSED_INVITE_DAYS: i32 = 30;

/// Deletes what is past the period the privacy page gives; returns how many rows went. The
/// same rules as where each is written or read, but without waiting for someone to do so.
pub async fn forget_expired(db: &PgPool) -> sqlx::Result<u64> {
    let mut gone = 0;
    for (sql, days) in [
        (
            "DELETE FROM access_requests WHERE created_at < now() - make_interval(days => $1)",
            REQUEST_DAYS,
        ),
        (
            "DELETE FROM journal WHERE at < now() - make_interval(days => $1)",
            journal::KEEP_DAYS,
        ),
        // These carry their own end.
        (
            "DELETE FROM sessions WHERE expires_at < now() - make_interval(days => $1)",
            0,
        ),
        (
            "DELETE FROM sessions WHERE last_used_at < now() - make_interval(days => $1)",
            auth::IDLE_DAYS,
        ),
        (
            "DELETE FROM known_browsers WHERE expires_at < now() - make_interval(days => $1)",
            0,
        ),
        (
            "DELETE FROM password_links WHERE expires_at < now() - make_interval(days => $1)",
            0,
        ),
        // A used one says how an account came to be, and goes with it.
        (
            "DELETE FROM invites
             WHERE used_at IS NULL AND expires_at < now() - make_interval(days => $1)",
            LAPSED_INVITE_DAYS,
        ),
    ] {
        gone += sqlx::query(sql)
            .bind(days)
            .execute(db)
            .await?
            .rows_affected();
    }
    Ok(gone)
}
