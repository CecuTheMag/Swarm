//! Who changed what (spec 0053): a line for everything administrators do, in a network or
//! on the platform. Nothing changes or deletes one but time.

use crate::{
    accounts::require_admin,
    api::AppError,
    auth::{self, Access},
    db,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use protocol::api::{JournalAction, JournalEntry, Role};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub const KEEP_DAYS: i32 = 365;
const PAGE: i64 = 50;

/// One line, to be [`Line::write`]-ten once the thing is done.
#[derive(Debug, Clone)]
#[must_use = "a line counts only once written"]
pub struct Line {
    network: Option<Uuid>,
    actor: Option<Uuid>,
    key: Option<String>,
    action: JournalAction,
    person: Option<Uuid>,
    thing: Option<String>,
    detail: Option<String>,
}

/// What whoever has `access` did in its network.
pub fn by(access: &Access, action: JournalAction) -> Line {
    Line {
        network: Some(access.network_id),
        actor: access.account.as_ref().map(|a| a.id),
        key: access.key.clone(),
        action,
        person: None,
        thing: None,
        detail: None,
    }
}

/// What `account` did in `network`, or on the platform.
pub fn by_account(account: Uuid, network: Option<Uuid>, action: JournalAction) -> Line {
    Line {
        network,
        actor: Some(account),
        key: None,
        action,
        person: None,
        thing: None,
        detail: None,
    }
}

impl Line {
    pub fn person(mut self, account: Uuid) -> Self {
        self.person = Some(account);
        self
    }

    pub fn thing(mut self, name: impl Into<String>) -> Self {
        self.thing = Some(name.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Writes it. The same again within ten minutes moves the last line instead.
    pub async fn write(self, db: &PgPool) -> sqlx::Result<()> {
        let action = self.action.as_str();
        let same = sqlx::query(
            "UPDATE journal SET at = now() WHERE id = (
                 SELECT max(id) FROM journal WHERE network_id IS NOT DISTINCT FROM $1)
               AND at > now() - interval '10 minutes'
               AND actor_id IS NOT DISTINCT FROM $2 AND actor_key IS NOT DISTINCT FROM $3
               AND action = $4 AND person_id IS NOT DISTINCT FROM $5
               AND thing IS NOT DISTINCT FROM $6 AND detail IS NOT DISTINCT FROM $7
               AND $8",
        )
        .bind(self.network)
        .bind(self.actor)
        .bind(&self.key)
        .bind(action)
        .bind(self.person)
        .bind(&self.thing)
        .bind(&self.detail)
        .bind(self.action.repeats())
        .execute(db)
        .await?;
        if same.rows_affected() > 0 {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO journal (network_id, actor_id, actor_key, action, person_id, thing, detail)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(self.network)
        .bind(self.actor)
        .bind(&self.key)
        .bind(action)
        .bind(self.person)
        .bind(&self.thing)
        .bind(&self.detail)
        .execute(db)
        .await?;
        // Old lines go as new ones come.
        sqlx::query("DELETE FROM journal WHERE at < now() - make_interval(days => $1)")
            .bind(KEEP_DAYS)
            .execute(db)
            .await?;
        Ok(())
    }
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Before {
    /// Only entries older than this one: the last one's `id` gives the next page.
    before: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    at: OffsetDateTime,
    actor: Option<String>,
    actor_key: Option<String>,
    action: String,
    person: Option<String>,
    thing: Option<String>,
    detail: Option<String>,
}

async fn page(
    db: &PgPool,
    network: Option<Uuid>,
    before: Option<i64>,
) -> Result<Json<Vec<JournalEntry>>, AppError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT j.id, j.at, a.name AS actor, j.actor_key, j.action, p.name AS person,
                j.thing, j.detail
         FROM journal j
         LEFT JOIN accounts a ON a.id = j.actor_id
         LEFT JOIN accounts p ON p.id = j.person_id
         WHERE j.network_id IS NOT DISTINCT FROM $1 AND ($2::bigint IS NULL OR j.id < $2)
           AND j.at > now() - make_interval(days => $4)
         ORDER BY j.id DESC LIMIT $3",
    )
    .bind(network)
    .bind(before)
    .bind(PAGE)
    .bind(KEEP_DAYS)
    .fetch_all(db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|r| {
                Some(JournalEntry {
                    id: r.id,
                    at: db::unix_ms(r.at),
                    who: r.actor,
                    key: r.actor_key,
                    action: JournalAction::parse(&r.action)?,
                    person: r.person,
                    thing: r.thing,
                    detail: r.detail,
                })
            })
            .collect(),
    ))
}

/// `GET /api/networks/{id}/journal` (admin): newest first, 50 at a time.
#[utoipa::path(
    operation_id = "journal_network",
    get,
    path = "/api/networks/{id}/journal",
    tag = "networks",
    params(("id" = uuid::Uuid, Path, description = "Network"), Before),
    responses((status = 200, description = "Who changed what in the network", body = Vec<protocol::api::JournalEntry>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn network(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<Before>,
) -> Result<Json<Vec<JournalEntry>>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    page(&state.db, Some(id), q.before).await
}

/// `GET /api/admin/journal` (platform admin): newest first, 50 at a time.
#[utoipa::path(
    operation_id = "journal_platform",
    get,
    path = "/api/admin/journal",
    tag = "platform admin",
    params(Before),
    responses((status = 200, description = "Who changed what on the platform", body = Vec<protocol::api::JournalEntry>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn platform(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Query(q): Query<Before>,
) -> Result<Json<Vec<JournalEntry>>, AppError> {
    require_admin(&state, &method, &headers).await?;
    page(&state.db, None, q.before).await
}
