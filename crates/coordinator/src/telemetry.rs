//! Idle telemetry of native agents (spec 0022): hourly counts stored per device, and a
//! report for the network's owner over days and opening hours, with the idle share
//! defined in the spec ("idle minutes over minutes on, during opening hours").

use crate::{
    api::AppError,
    auth::{self, PUBLIC_NETWORK},
    networks,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
};
use jiff::{ToSpan, civil::Date, tz::TimeZone};
use protocol::{
    HourTelemetry, MAX_TELEMETRY_HOURS,
    api::{DeviceTelemetry, Role, TelemetryReport, TelemetryTotals},
};
use serde::Deserialize;
use sqlx::{FromRow, PgPool};
use std::collections::BTreeMap;
use time::OffsetDateTime;
use uuid::Uuid;

/// How far back an hour may be when it arrives (an agent offline for a while).
const OLDEST_DAYS: i64 = 30;
/// The time zone of a network without working hours.
const DEFAULT_TIMEZONE: &str = "Europe/Sofia";

/// Keeps the consistent hours of `hours` for `device_id` (the latest value wins for an
/// hour sent again) and returns the latest hour received, which the agent may forget
/// up to. Hours of the public network, inconsistent ones, future ones and very old ones
/// are dropped.
pub async fn store(
    db: &PgPool,
    network_id: Uuid,
    device_id: Uuid,
    hours: &[HourTelemetry],
) -> sqlx::Result<i64> {
    let through = hours.iter().map(|h| h.hour).max().unwrap_or(0);
    if network_id == PUBLIC_NETWORK {
        return Ok(through);
    }
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let oldest = now - OLDEST_DAYS * 86_400;
    // By hour: one statement cannot write the same row twice.
    let keep: BTreeMap<i64, &HourTelemetry> = hours
        .iter()
        .take(MAX_TELEMETRY_HOURS)
        .filter(|h| h.is_consistent() && h.hour <= now && h.hour >= oldest)
        .map(|h| (h.hour, h))
        .collect();
    if keep.len() < hours.len() {
        tracing::warn!(%device_id, dropped = hours.len() - keep.len(), "telemetry hours dropped");
    }
    if keep.is_empty() {
        return Ok(through);
    }
    let col = |f: fn(&HourTelemetry) -> u16| keep.values().map(|h| f(h) as i16).collect::<Vec<_>>();
    let hour_times: Vec<OffsetDateTime> = keep
        .values()
        .map(|h| OffsetDateTime::from_unix_timestamp(h.hour).expect("checked range"))
        .collect();
    sqlx::query(
        "INSERT INTO device_hours (device_id, hour, minutes_on, minutes_idle, minutes_in_use,
                                   minutes_computing, minutes_on_battery, idle_after_minutes)
         SELECT $1, * FROM UNNEST($2::timestamptz[], $3::smallint[], $4::smallint[],
                                  $5::smallint[], $6::smallint[], $7::smallint[], $8::smallint[])
         ON CONFLICT (device_id, hour) DO UPDATE SET
             minutes_on = EXCLUDED.minutes_on, minutes_idle = EXCLUDED.minutes_idle,
             minutes_in_use = EXCLUDED.minutes_in_use,
             minutes_computing = EXCLUDED.minutes_computing,
             minutes_on_battery = EXCLUDED.minutes_on_battery,
             idle_after_minutes = EXCLUDED.idle_after_minutes, received_at = now()",
    )
    .bind(device_id)
    .bind(&hour_times)
    .bind(col(|h| h.on))
    .bind(col(|h| h.idle))
    .bind(col(|h| h.in_use))
    .bind(col(|h| h.computing))
    .bind(col(|h| h.on_battery))
    .bind(col(|h| h.idle_after_minutes))
    .execute(db)
    .await?;
    Ok(through)
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReportQuery {
    /// First day, YYYY-MM-DD in the network's time zone; 13 days before `to` by default.
    pub from: Option<String>,
    /// Last day, inclusive; today by default.
    pub to: Option<String>,
    /// Opening hours start at this hour (0–23), 8 by default.
    pub open_from: Option<u8>,
    /// … and end before this one (1–24), 15 by default.
    pub open_to: Option<u8>,
    /// Monday to Friday only; true by default.
    pub weekdays: Option<bool>,
}

#[derive(FromRow)]
struct Row {
    device_id: Uuid,
    name: Option<String>,
    number: Option<i32>,
    on: i64,
    idle: i64,
    in_use: i64,
    computing: i64,
    on_battery: i64,
}

fn totals(on: i64, idle: i64, in_use: i64, computing: i64, on_battery: i64) -> TelemetryTotals {
    TelemetryTotals {
        on: on as u32,
        idle: idle as u32,
        in_use: in_use as u32,
        computing: computing as u32,
        on_battery: on_battery as u32,
        idle_share: (on > 0).then(|| idle as f64 / on as f64),
    }
}

fn day(text: &str) -> Result<Date, AppError> {
    text.parse()
        .map_err(|_| AppError::BadRequest(format!("{text:?} is not a day (YYYY-MM-DD)")))
}

/// `GET /api/networks/{id}/telemetry`.
#[utoipa::path(
    operation_id = "networks_telemetry",
    get,
    path = "/api/networks/{id}/telemetry",
    tag = "devices",
    params(("id" = uuid::Uuid, Path, description = "Network"), ReportQuery),
    responses((status = 200, description = "Idle telemetry of the network's devices during opening hours", body = protocol::api::TelemetryReport), (status = 400, description = "Bad days or hours", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn report(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ReportQuery>,
) -> Result<Json<TelemetryReport>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    let rules = networks::by_id(&state.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let timezone = rules
        .hours
        .as_ref()
        .map_or(DEFAULT_TIMEZONE.to_owned(), |h| h.timezone.clone());
    let tz = TimeZone::get(&timezone)
        .map_err(|_| AppError::BadRequest(format!("unknown time zone {timezone:?}")))?;
    let today = jiff::Timestamp::now().to_zoned(tz.clone()).date();
    let to = q.to.as_deref().map(day).transpose()?.unwrap_or(today);
    let from = match q.from.as_deref() {
        Some(text) => day(text)?,
        None => to
            .checked_sub(13.days())
            .map_err(|e| AppError::BadRequest(e.to_string()))?,
    };
    let (open_from, open_to) = (q.open_from.unwrap_or(8), q.open_to.unwrap_or(15));
    let weekdays = q.weekdays.unwrap_or(true);
    if from > to || to.since(from).map_or(true, |s| s.get_days() > 366) {
        return Err(AppError::BadRequest(
            "from must be at most 366 days before to".into(),
        ));
    }
    if open_from >= open_to || open_to > 24 {
        return Err(AppError::BadRequest(
            "opening hours must satisfy 0 ≤ from < to ≤ 24".into(),
        ));
    }
    let start = |d: Date| -> Result<OffsetDateTime, AppError> {
        let ts = d
            .to_zoned(tz.clone())
            .map_err(|e| AppError::BadRequest(e.to_string()))?
            .timestamp();
        OffsetDateTime::from_unix_timestamp(ts.as_second())
            .map_err(|e| AppError::BadRequest(e.to_string()))
    };
    let end_day = to
        .checked_add(1.day())
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT d.id AS device_id, d.name, d.number,
                sum(h.minutes_on)::bigint AS on, sum(h.minutes_idle)::bigint AS idle,
                sum(h.minutes_in_use)::bigint AS in_use,
                sum(h.minutes_computing)::bigint AS computing,
                sum(h.minutes_on_battery)::bigint AS on_battery
         FROM devices d JOIN device_hours h ON h.device_id = d.id
         WHERE d.network_id = $1 AND d.status <> 'removed'
           AND h.hour >= $2 AND h.hour < $3
           AND extract(hour FROM h.hour AT TIME ZONE $4) >= $5
           AND extract(hour FROM h.hour AT TIME ZONE $4) < $6
           AND (NOT $7 OR extract(isodow FROM h.hour AT TIME ZONE $4) <= 5)
         GROUP BY d.id, d.name, d.number
         ORDER BY d.name NULLS LAST, d.number NULLS LAST, d.id",
    )
    .bind(id)
    .bind(start(from)?)
    .bind(start(end_day)?)
    .bind(&timezone)
    .bind(i32::from(open_from))
    .bind(i32::from(open_to))
    .bind(weekdays)
    .fetch_all(&state.db)
    .await?;
    let sum = |f: fn(&Row) -> i64| rows.iter().map(f).sum::<i64>();
    let total = totals(
        sum(|r| r.on),
        sum(|r| r.idle),
        sum(|r| r.in_use),
        sum(|r| r.computing),
        sum(|r| r.on_battery),
    );
    Ok(Json(TelemetryReport {
        from: from.to_string(),
        to: to.to_string(),
        open_from,
        open_to,
        weekdays,
        timezone,
        devices: rows
            .into_iter()
            .map(|r| DeviceTelemetry {
                device_id: r.device_id,
                name: r.name,
                number: r.number.and_then(|n| u32::try_from(n).ok()),
                totals: totals(r.on, r.idle, r.in_use, r.computing, r.on_battery),
            })
            .collect(),
        total,
    }))
}
