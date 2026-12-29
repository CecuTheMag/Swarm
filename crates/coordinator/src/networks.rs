//! Networks of devices that clients own and operate (spec 0010): their rules, devices,
//! members, API keys and jobs, as the console manages them.

use crate::seal::Kept;
use crate::{
    api::AppError,
    auth::{self, Access, PUBLIC_NETWORK},
    catalog,
    db::{self, DeviceRecord},
    hours, journal,
    own_account::one_leaves_at_a_time,
    state::AppState,
    templates,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode},
};
use jiff::Timestamp;
use protocol::api::JournalAction as Did;
use protocol::{
    CreateJob, DashboardEvent, DeviceControl, JobSummary,
    api::{
        ApiKeyView, CreateApiKey, CreateInvite, CreateNetwork, CreatedApiKey, CreatedInvite,
        DeviceStatus, DeviceView, Hours, JoinMode, MemberView, NetworkView, Role, UpdateDevice,
        UpdateMember, UpdateNetwork,
    },
};
use serde::Serialize;
use sqlx::{FromRow, PgPool, types::Json as SqlJson};
use time::OffsetDateTime;
use uuid::Uuid;

/// How long an invitation link stays valid.
pub const INVITE_DAYS: i32 = 14;
const MAX_NAME: usize = 80;

/// A network's settings, as sessions and the console need them.
#[derive(Debug, Clone)]
pub struct NetworkRules {
    pub id: Uuid,
    pub name: String,
    pub join_code: String,
    pub join_mode: JoinMode,
    pub max_power: u32,
    pub hours: Option<Hours>,
    pub paused: bool,
    pub lend_idle: bool,
    pub keep_units_days: Option<u32>,
    pub created_at: OffsetDateTime,
}

#[derive(FromRow)]
struct NetworkRow {
    id: Uuid,
    name: String,
    join_code: String,
    join_mode: String,
    max_power: i32,
    hours: Option<SqlJson<Hours>>,
    paused: bool,
    lend_idle: bool,
    keep_units_days: Option<i32>,
    created_at: OffsetDateTime,
}

impl From<NetworkRow> for NetworkRules {
    fn from(r: NetworkRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            join_code: r.join_code,
            join_mode: if r.join_mode == "approval" {
                JoinMode::Approval
            } else {
                JoinMode::Open
            },
            max_power: r.max_power as u32,
            hours: r.hours.map(|h| h.0),
            paused: r.paused,
            lend_idle: r.lend_idle,
            keep_units_days: r.keep_units_days.map(|d| d as u32),
            created_at: r.created_at,
        }
    }
}

/// Columns of `NetworkRow`; a macro so queries stay `&'static str`.
macro_rules! network_columns {
    () => {
        "id, name, join_code, join_mode, max_power, hours, paused, lend_idle, keep_units_days,
         created_at"
    };
}

pub async fn by_id(db: &PgPool, id: Uuid) -> sqlx::Result<Option<NetworkRules>> {
    let row: Option<NetworkRow> = sqlx::query_as(concat!(
        "SELECT ",
        network_columns!(),
        " FROM networks WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(Into::into))
}

pub async fn by_join_code(db: &PgPool, code: &str) -> sqlx::Result<Option<NetworkRules>> {
    let row: Option<NetworkRow> = sqlx::query_as(concat!(
        "SELECT ",
        network_columns!(),
        " FROM networks WHERE join_code = $1"
    ))
    .bind(code)
    .fetch_optional(db)
    .await?;
    Ok(row.map(Into::into))
}

/// What a device may do now, from its network's rules and its own state.
pub fn control(rules: &NetworkRules, device: &DeviceRecord, now: Timestamp) -> DeviceControl {
    match device.status.as_str() {
        "removed" => return DeviceControl::Removed,
        "pending" => return DeviceControl::PendingApproval,
        _ => {}
    }
    if rules.paused {
        DeviceControl::NetworkPaused
    } else if device.paused {
        DeviceControl::PausedByOwner
    } else if !hours::open_at(rules.hours.as_ref(), now) {
        DeviceControl::OutsideHours {
            resumes_at: rules
                .hours
                .as_ref()
                .and_then(|h| hours::next_open(h, now))
                .map(|t| t.as_millisecond()),
        }
    } else {
        DeviceControl::Running
    }
}

/// A join code: short enough to type, from letters and digits that cannot be confused.
pub fn new_join_code() -> String {
    const ALPHABET: &[u8] = protocol::JOIN_CODE_ALPHABET;
    let mut bytes = [0u8; protocol::JOIN_CODE_LENGTH];
    getrandom::fill(&mut bytes).expect("the OS has a random source");
    bytes
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect()
}

pub(crate) fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!(
            "a name of 1 to {MAX_NAME} characters"
        )));
    }
    Ok(name.to_owned())
}

async fn view(state: &AppState, rules: NetworkRules, role: Role) -> Result<NetworkView, AppError> {
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM devices WHERE network_id = $1 AND status <> 'removed'",
    )
    .bind(rules.id)
    .fetch_one(&state.db)
    .await?;
    Ok(NetworkView {
        id: rules.id,
        name: rules.name,
        join_code: rules.join_code,
        role,
        join_mode: rules.join_mode,
        max_power: rules.max_power,
        hours: rules.hours,
        paused: rules.paused,
        lend_idle: rules.lend_idle,
        keep_units_days: rules.keep_units_days,
        public: rules.id == PUBLIC_NETWORK,
        devices_online: state.online_devices(rules.id).len() as u32,
        devices_total: total as u32,
        created_at: db::unix_ms(rules.created_at),
    })
}

async fn rules_of(state: &AppState, id: Uuid) -> Result<NetworkRules, AppError> {
    by_id(&state.db, id).await?.ok_or(AppError::NotFound)
}

// ---------- Networks ----------

/// `GET /api/networks`: the signed-in account's networks.
#[utoipa::path(
    operation_id = "networks_list",
    get,
    path = "/api/networks",
    tag = "networks",
    responses((status = 200, description = "The caller's networks", body = Vec<protocol::api::NetworkView>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn list(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<Vec<NetworkView>>, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT m.network_id, m.role FROM memberships m JOIN networks n ON n.id = m.network_id
         WHERE m.account_id = $1 ORDER BY n.created_at",
    )
    .bind(account.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, role) in rows {
        if let (Some(rules), Some(role)) = (by_id(&state.db, id).await?, Role::parse(&role)) {
            out.push(view(&state, rules, role).await?);
        }
    }
    Ok(Json(out))
}

/// `POST /api/networks`: a new network owned by the signed-in account.
#[utoipa::path(
    operation_id = "networks_create",
    post,
    path = "/api/networks",
    tag = "networks",
    request_body = protocol::api::CreateNetwork,
    responses((status = 201, description = "Created; the caller owns it", body = protocol::api::NetworkView), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn create(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<CreateNetwork>,
) -> Result<(StatusCode, Json<NetworkView>), AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    let name = clean_name(&body.name)?;
    let id = Uuid::now_v7();
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO networks (id, name, join_code) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(&name)
        .bind(new_join_code())
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO memberships (network_id, account_id, role) VALUES ($1, $2, 'owner')")
        .bind(id)
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(network_id = %id, account_id = %account.id, "network created");
    journal::by_account(account.id, Some(id), Did::NetworkMade)
        .write(&state.db)
        .await?;
    let rules = rules_of(&state, id).await?;
    Ok((
        StatusCode::CREATED,
        Json(view(&state, rules, Role::Owner).await?),
    ))
}

#[utoipa::path(
    operation_id = "networks_get",
    get,
    path = "/api/networks/{id}",
    tag = "networks",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 200, description = "The network", body = protocol::api::NetworkView), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn get(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<NetworkView>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let rules = rules_of(&state, id).await?;
    Ok(Json(view(&state, rules, access.role).await?))
}

/// `GET /api/key`: the network of the API key that asks, so that a program needs only the
/// address and the key (spec 0065).
#[utoipa::path(
    operation_id = "networks_of_key",
    get,
    path = "/api/key",
    tag = "networks",
    responses((status = 200, description = "The key's network", body = protocol::api::NetworkView), (status = 401, description = "No key, or an unknown one", body = protocol::ApiError)),
    security(("api_key" = []))
)]
pub async fn of_key(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<NetworkView>, AppError> {
    let id = auth::network_of_bearer(&state, &headers).await?;
    get(State(state), method, headers, Path(id)).await
}

/// `PATCH /api/networks/{id}`: rules (admin); devices hear about it at once.
#[utoipa::path(
    operation_id = "networks_update",
    patch,
    path = "/api/networks/{id}",
    tag = "networks",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body = protocol::api::UpdateNetwork,
    responses((status = 200, description = "The updated network", body = protocol::api::NetworkView), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn update(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateNetwork>,
) -> Result<Json<NetworkView>, AppError> {
    let access = auth::manager(&state, &method, &headers, id, Role::Admin).await?;
    let mut rules = rules_of(&state, id).await?;
    let before = rules.clone();
    if let Some(name) = &body.name {
        rules.name = clean_name(name)?;
    }
    if let Some(mode) = body.join_mode {
        rules.join_mode = mode;
    }
    if let Some(power) = body.max_power {
        if ![25, 50, 75, 100].contains(&power) {
            return Err(AppError::BadRequest(
                "max_power is 25, 50, 75 or 100".into(),
            ));
        }
        rules.max_power = power;
    }
    if let Some(hours) = body.hours {
        if let Some(h) = &hours {
            hours::validate(h).map_err(AppError::BadRequest)?;
        }
        rules.hours = hours;
    }
    if let Some(paused) = body.paused {
        rules.paused = paused;
    }
    if let Some(lend) = body.lend_idle {
        rules.lend_idle = lend && id != PUBLIC_NETWORK;
    }
    if let Some(days) = body.keep_units_days {
        if access.role < Role::Owner {
            return Err(AppError::Forbidden);
        }
        if let Some(days) = days {
            crate::retention::check_days(days)?;
        }
        rules.keep_units_days = days;
    }
    if body.new_join_code == Some(true) {
        if id == PUBLIC_NETWORK {
            return Err(AppError::BadRequest(
                "the public network keeps its code".into(),
            ));
        }
        rules.join_code = new_join_code();
    }
    sqlx::query(
        "UPDATE networks SET name = $2, join_mode = $3, max_power = $4, hours = $5, paused = $6,
             lend_idle = $7, join_code = $8, keep_units_days = $9
         WHERE id = $1",
    )
    .bind(id)
    .bind(&rules.name)
    .bind(match rules.join_mode {
        JoinMode::Open => "open",
        JoinMode::Approval => "approval",
    })
    .bind(rules.max_power as i32)
    .bind(rules.hours.as_ref().map(SqlJson))
    .bind(rules.paused)
    .bind(rules.lend_idle)
    .bind(&rules.join_code)
    .bind(rules.keep_units_days.map(|d| d as i32))
    .execute(&state.db)
    .await?;
    let changed: Vec<&str> = [
        ("name", rules.name != before.name),
        ("join_mode", rules.join_mode != before.join_mode),
        ("max_power", rules.max_power != before.max_power),
        ("hours", rules.hours != before.hours),
        ("paused", rules.paused != before.paused),
        ("lend_idle", rules.lend_idle != before.lend_idle),
        (
            "keep_units_days",
            rules.keep_units_days != before.keep_units_days,
        ),
        ("join_code", rules.join_code != before.join_code),
    ]
    .into_iter()
    .filter_map(|(rule, changed)| changed.then_some(rule))
    .collect();
    if !changed.is_empty() {
        journal::by(&access, Did::RulesChanged)
            .detail(changed.join(","))
            .write(&state.db)
            .await?;
    }
    state.refresh_network(id);
    Ok(Json(view(&state, rules, access.role).await?))
}

/// `DELETE /api/networks/{id}` (owner): the network, its devices and jobs.
#[utoipa::path(
    operation_id = "networks_delete",
    delete,
    path = "/api/networks/{id}",
    tag = "networks",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 204, description = "Deleted"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn delete(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Owner).await?;
    if id == PUBLIC_NETWORK {
        return Err(AppError::BadRequest(
            "the public network cannot be deleted".into(),
        ));
    }
    // Its jobs on the public network (spec 0012) would otherwise run on for nobody.
    let public_jobs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM jobs WHERE owner_network_id = $1 AND status IN ('queued', 'running')",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    for job in public_jobs {
        crate::api::cancel(&state, job).await?;
    }
    let name: Option<String> =
        sqlx::query_scalar("DELETE FROM networks WHERE id = $1 RETURNING name")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    // Its own journal went with it; this line is the platform's.
    if let (Some(name), Some(account)) = (name, &access.account) {
        journal::by_account(account.id, None, Did::NetworkDeleted)
            .thing(name)
            .write(&state.db)
            .await?;
    }
    // Connected devices find their device gone and leave.
    state.refresh_network(id);
    Ok(StatusCode::NO_CONTENT)
}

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
    job_in(&state, id, job_id).await?;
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

/// `GET /api/join/{code}`: what a device sees before it joins.
#[derive(Serialize, utoipa::ToSchema)]
pub struct JoinInfo {
    pub name: String,
    pub approval: bool,
}

#[utoipa::path(
    operation_id = "networks_join_info",
    get,
    path = "/api/join/{code}",
    tag = "networks",
    params(("code" = String, Path, description = "Join code")),
    responses((status = 200, description = "The network behind a join link", body = JoinInfo), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(())
)]
pub async fn join_info(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<JoinInfo>, AppError> {
    let rules = by_join_code(&state.db, &code)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(Json(JoinInfo {
        name: rules.name,
        approval: rules.join_mode == JoinMode::Approval,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::api::HoursWindow;

    fn rules() -> NetworkRules {
        NetworkRules {
            id: Uuid::now_v7(),
            name: "Lab".into(),
            join_code: "abc".into(),
            join_mode: JoinMode::Open,
            max_power: 100,
            hours: None,
            paused: false,
            lend_idle: false,
            keep_units_days: None,
            created_at: OffsetDateTime::now_utc(),
        }
    }

    fn device(status: &str, paused: bool) -> DeviceRecord {
        DeviceRecord {
            id: Uuid::now_v7(),
            name: None,
            number: None,
            status: status.into(),
            paused,
        }
    }

    #[test]
    fn control_follows_the_owners_decisions_in_order() {
        let now = Timestamp::now();
        let mut r = rules();
        assert_eq!(
            control(&r, &device("active", false), now),
            DeviceControl::Running
        );
        assert_eq!(
            control(&r, &device("active", true), now),
            DeviceControl::PausedByOwner
        );
        assert_eq!(
            control(&r, &device("pending", false), now),
            DeviceControl::PendingApproval
        );
        assert_eq!(
            control(&r, &device("removed", false), now),
            DeviceControl::Removed
        );
        r.paused = true;
        assert_eq!(
            control(&r, &device("active", false), now),
            DeviceControl::NetworkPaused
        );
        r.paused = false;
        // Hours that never open: always outside, with no next window.
        r.hours = Some(Hours {
            timezone: "UTC".into(),
            windows: vec![],
        });
        assert_eq!(
            control(&r, &device("active", false), now),
            DeviceControl::OutsideHours { resumes_at: None }
        );
        r.hours = Some(Hours {
            timezone: "UTC".into(),
            windows: vec![HoursWindow {
                days: vec![1, 2, 3, 4, 5, 6, 7],
                from: "00:00".into(),
                to: "00:00".into(),
            }],
        });
        assert_eq!(
            control(&r, &device("active", false), now),
            DeviceControl::Running
        );
    }

    #[test]
    fn join_codes_avoid_confusable_characters() {
        let code = new_join_code();
        assert_eq!(code.len(), 10);
        assert!(!code.contains(['0', 'o', '1', 'l', 'i']));
        assert_ne!(code, new_join_code());
    }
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
    let view = tokio::task::spawn_blocking(move || {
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
    let (output, trained) =
        tokio::task::spawn_blocking(move || crate::templates::nn::train_unit(&unit))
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
