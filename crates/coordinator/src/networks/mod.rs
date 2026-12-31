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

mod devices;
mod jobs;
mod keys;
mod members;
mod results;
pub use devices::*;
pub use jobs::*;
pub use keys::*;
pub use members::*;
pub use results::*;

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
