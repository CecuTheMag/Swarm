//! A second step at sign-in (spec 0052): codes from an authenticator app (TOTP, RFC 6238,
//! with the parameters every such app has: SHA-1, six digits, 30 seconds) and one-time
//! recovery codes.

use crate::seal::{self, KeptBytes};
use crate::{
    accounts::require_admin, api::AppError, auth, journal, own_account::confirmed, state::AppState,
};
use aws_lc_rs::hmac;
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
};
use protocol::api::{
    Code, JournalAction, Password, PasswordAndCode, RecoveryCodes, SecondStep, SecondStepKey,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub const PERIOD_S: i64 = 30;
/// Periods before and after the current one whose codes are taken, for clocks a bit off.
const DRIFT: i64 = 1;
const RECOVERY_CODES: usize = 10;
const RECOVERY_LEN: usize = 10;

/// The code of the period `step`.
pub fn totp(secret: &[u8], step: i64) -> u32 {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let tag = tag.as_ref();
    let at = usize::from(tag[19] & 15);
    let word = u32::from_be_bytes(tag[at..at + 4].try_into().expect("four bytes"));
    (word & 0x7fff_ffff) % 1_000_000
}

/// The period whose code `code` is, if it may still be used at `now`: a code used before,
/// or one older than it, no longer may.
fn matching_step(secret: &[u8], code: &str, now: i64, last: Option<i64>) -> Option<i64> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code: u32 = code.parse().ok()?;
    let current = now / PERIOD_S;
    (current - DRIFT..=current + DRIFT)
        .filter(|step| last.is_none_or(|l| *step > l))
        .find(|step| totp(secret, *step) == code)
}

/// RFC 4648 base32 without padding, as authenticator apps take the key.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    bytes
        .chunks(5)
        .flat_map(|chunk| {
            let mut block = [0u8; 8];
            block[3..3 + chunk.len()].copy_from_slice(chunk);
            let bits = u64::from_be_bytes(block);
            (0..(chunk.len() * 8).div_ceil(5))
                .map(move |i| ALPHABET[(bits >> (35 - 5 * i)) as usize & 31] as char)
        })
        .collect()
}

/// As typed: spaces and dashes between groups do not matter, nor does the case.
fn normal(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .take(64)
        .collect::<String>()
        .to_lowercase()
}

fn new_recovery_code() -> String {
    let alphabet = protocol::JOIN_CODE_ALPHABET;
    let mut code = String::new();
    while code.len() < RECOVERY_LEN {
        let mut byte = [0u8; 1];
        getrandom::fill(&mut byte).expect("the OS has a random source");
        // Bytes past the last whole alphabet are drawn again, so no letter is likelier.
        let n = alphabet.len();
        if usize::from(byte[0]) < 256 / n * n {
            code.push(alphabet[usize::from(byte[0]) % n] as char);
        }
    }
    code
}

/// Uses up `code`, from the app or a recovery one, and says whether it was right. Each
/// works once, also when two sign-ins bring it at the same moment.
pub(crate) async fn use_code(db: &PgPool, account: Uuid, code: &str) -> Result<bool, AppError> {
    let code = normal(code);
    let row: Option<(KeptBytes, Option<i64>)> = sqlx::query_as(
        "SELECT totp_secret, totp_last_step FROM accounts
         WHERE id = $1 AND totp_secret IS NOT NULL",
    )
    .bind(account)
    .fetch_optional(db)
    .await?;
    let Some((KeptBytes(secret), last)) = row else {
        return Ok(false);
    };
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let used = if let Some(step) = matching_step(&secret, &code, now, last) {
        sqlx::query(
            "UPDATE accounts SET totp_last_step = $2
             WHERE id = $1 AND (totp_last_step IS NULL OR totp_last_step < $2)",
        )
        .bind(account)
        .bind(step)
        .execute(db)
        .await?
    } else {
        sqlx::query("DELETE FROM recovery_codes WHERE account_id = $1 AND code_hash = $2")
            .bind(account)
            .bind(auth::token_hash(&code))
            .execute(db)
            .await?
    };
    Ok(used.rows_affected() == 1)
}

/// Checks the code of someone whose password was right. Wrong ones are limited like wrong
/// passwords, but counted apart: a right password clears its own count, and must not
/// clear the way to more guesses here.
pub(crate) async fn require_code(
    state: &AppState,
    account: &auth::Account,
    code: &str,
) -> Result<(), AppError> {
    let whose = format!("code of {}", account.id);
    let attempt = state.logins.attempt(&whose)?;
    if !use_code(&state.db, account.id, code).await? {
        attempt.wrong();
        return Err(AppError::BadRequest("wrong code".into()));
    }
    attempt.right();
    Ok(())
}

/// New recovery codes in place of the old ones.
async fn renew_recovery_codes(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    account: Uuid,
) -> sqlx::Result<RecoveryCodes> {
    let codes: Vec<String> = (0..RECOVERY_CODES).map(|_| new_recovery_code()).collect();
    sqlx::query("DELETE FROM recovery_codes WHERE account_id = $1")
        .bind(account)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO recovery_codes (account_id, code_hash) SELECT $1, unnest($2::bytea[])",
    )
    .bind(account)
    .bind(
        codes
            .iter()
            .map(|c| auth::token_hash(c))
            .collect::<Vec<_>>(),
    )
    .execute(&mut **tx)
    .await?;
    Ok(RecoveryCodes {
        // In two halves, easier to copy by hand.
        codes: codes
            .iter()
            .map(|c| format!("{}-{}", &c[..RECOVERY_LEN / 2], &c[RECOVERY_LEN / 2..]))
            .collect(),
    })
}

/// Takes the second step away from `account`, and its sessions with `end_sessions`.
/// False when there is no such account.
async fn clear(db: &PgPool, account: Uuid, end_sessions: bool) -> sqlx::Result<bool> {
    let mut tx = db.begin().await?;
    let found = sqlx::query(
        "UPDATE accounts SET totp_secret = NULL, totp_on_at = NULL, totp_last_step = NULL
         WHERE id = $1",
    )
    .bind(account)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM recovery_codes WHERE account_id = $1")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    if end_sessions {
        sqlx::query("DELETE FROM sessions WHERE account_id = $1")
            .bind(account)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(found.rows_affected() == 1)
}

/// `coordinator second-step-off EMAIL` on the server, for an administrator who lost the
/// phone and the recovery codes. False when there is no such account.
pub async fn switch_off_for(db: &PgPool, email: &str) -> anyhow::Result<bool> {
    let account: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE lower(email) = lower($1)")
            .bind(email.trim())
            .fetch_optional(db)
            .await?;
    Ok(match account {
        Some(id) => clear(db, id, true).await?,
        None => false,
    })
}

/// `GET /api/me/second-step`.
#[utoipa::path(
    operation_id = "second_step_state",
    get,
    path = "/api/me/second-step",
    tag = "accounts",
    responses((status = 200, description = "Whether it is on, and the recovery codes left", body = protocol::api::SecondStep), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn get(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Result<Json<SecondStep>, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM recovery_codes WHERE account_id = $1")
        .bind(account.id)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(SecondStep {
        on: account.second_step,
        recovery_left: left as u32,
    }))
}

/// `POST /api/me/second-step`: a new key for the authenticator app. Nothing changes at
/// sign-in until a code made with it is confirmed.
#[utoipa::path(
    operation_id = "second_step_start",
    post,
    path = "/api/me/second-step",
    tag = "accounts",
    request_body = protocol::api::Password,
    responses((status = 200, description = "The key for the app", body = protocol::api::SecondStepKey), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn start(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<Password>,
) -> Result<Json<SecondStepKey>, AppError> {
    let account = confirmed(&state, &method, &headers, body.password).await?;
    let mut secret = [0u8; 20];
    getrandom::fill(&mut secret).expect("the OS has a random source");
    let set = sqlx::query(
        "UPDATE accounts SET totp_secret = $2, totp_last_step = NULL
         WHERE id = $1 AND totp_on_at IS NULL",
    )
    .bind(account.id)
    .bind(seal::bytes(&secret))
    .execute(&state.db)
    .await?;
    if set.rows_affected() == 0 {
        return Err(AppError::Conflict("the second step is already on".into()));
    }
    Ok(Json(SecondStepKey {
        key: base32(&secret),
    }))
}

/// `POST /api/me/second-step/on`: the first code from the app switches it on and ends the
/// account's other sessions, which were opened with the password alone.
#[utoipa::path(
    operation_id = "second_step_on",
    post,
    path = "/api/me/second-step/on",
    tag = "accounts",
    request_body = protocol::api::Code,
    responses((status = 200, description = "On; the recovery codes, shown once", body = protocol::api::RecoveryCodes), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn switch_on(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<Code>,
) -> Result<Json<RecoveryCodes>, AppError> {
    let account = auth::require_account(&state, &method, &headers).await?;
    if account.second_step {
        return Err(AppError::Conflict("the second step is already on".into()));
    }
    require_code(&state, &account, &body.code).await?;
    let mut tx = state.db.begin().await?;
    let on = sqlx::query(
        "UPDATE accounts SET totp_on_at = now()
         WHERE id = $1 AND totp_on_at IS NULL AND totp_secret IS NOT NULL",
    )
    .bind(account.id)
    .execute(&mut *tx)
    .await?;
    if on.rows_affected() == 0 {
        return Err(AppError::Conflict("the second step is already on".into()));
    }
    let codes = renew_recovery_codes(&mut tx, account.id).await?;
    sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND token_hash <> $2")
        .bind(account.id)
        .bind(auth::this_session(&headers))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(account_id = %account.id, "second step on");
    Ok(Json(codes))
}

/// The signed-in account with the second step on, once both the password and a code are
/// confirmed to be its own.
async fn confirmed_twice(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    body: PasswordAndCode,
) -> Result<auth::Account, AppError> {
    let account = confirmed(state, method, headers, body.password).await?;
    if !account.second_step {
        return Err(AppError::Conflict("the second step is off".into()));
    }
    require_code(state, &account, &body.code).await?;
    Ok(account)
}

/// `POST /api/me/second-step/off`.
#[utoipa::path(
    operation_id = "second_step_off",
    post,
    path = "/api/me/second-step/off",
    tag = "accounts",
    request_body = protocol::api::PasswordAndCode,
    responses((status = 204, description = "Off"), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn switch_off(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<PasswordAndCode>,
) -> Result<StatusCode, AppError> {
    let account = confirmed_twice(&state, &method, &headers, body).await?;
    clear(&state.db, account.id, false).await?;
    tracing::info!(account_id = %account.id, "second step off");
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/me/second-step/recovery`: new recovery codes; the old ones stop working.
#[utoipa::path(
    operation_id = "second_step_recovery",
    post,
    path = "/api/me/second-step/recovery",
    tag = "accounts",
    request_body = protocol::api::PasswordAndCode,
    responses((status = 200, description = "The recovery codes, shown once", body = protocol::api::RecoveryCodes), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 409, description = "Conflict with the current state", body = protocol::ApiError), (status = 429, description = "Too many attempts", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn new_codes(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Json(body): Json<PasswordAndCode>,
) -> Result<Json<RecoveryCodes>, AppError> {
    let account = confirmed_twice(&state, &method, &headers, body).await?;
    let mut tx = state.db.begin().await?;
    let codes = renew_recovery_codes(&mut tx, account.id).await?;
    tx.commit().await?;
    Ok(Json(codes))
}

/// `DELETE /api/admin/accounts/{id}/second-step` (platform admin): for someone who lost the
/// phone and the recovery codes. Ends the account's sessions.
#[utoipa::path(
    operation_id = "second_step_admin_off",
    delete,
    path = "/api/admin/accounts/{id}/second-step",
    tag = "accounts",
    params(("id" = uuid::Uuid, Path, description = "Account id")),
    responses((status = 204, description = "Off; its sessions ended"), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 428, description = "The administrator's own second step comes first", body = protocol::ApiError)),
    security(("session" = []))
)]
pub async fn admin_off(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let admin = require_admin(&state, &method, &headers).await?;
    if !clear(&state.db, id, true).await? {
        return Err(AppError::NotFound);
    }
    tracing::info!(account_id = %id, by = %admin.id, "second step switched off by an admin");
    journal::by_account(admin.id, None, JournalAction::SecondStepRemoved)
        .person(id)
        .write(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn codes_are_those_of_rfc_6238() {
        // Appendix B, SHA-1; the last six of its eight digits.
        for (time, code) in [
            (59, 287_082),
            (1_111_111_109, 81_804),
            (1_111_111_111, 50_471),
            (1_234_567_890, 5_924),
            (2_000_000_000, 279_037),
            (20_000_000_000, 353_130),
        ] {
            assert_eq!(totp(SECRET, time / PERIOD_S), code, "at {time}");
        }
    }

    #[test]
    fn a_code_works_once_and_for_clocks_a_little_off() {
        let now = 1_111_111_111;
        let step = now / PERIOD_S;
        let code = |s| format!("{:06}", totp(SECRET, s));
        for near in [step - 1, step, step + 1] {
            assert_eq!(matching_step(SECRET, &code(near), now, None), Some(near));
        }
        for far in [step - 2, step + 2] {
            assert_eq!(matching_step(SECRET, &code(far), now, None), None);
        }
        assert_eq!(matching_step(SECRET, &code(step), now, Some(step)), None);
        assert_eq!(
            matching_step(SECRET, &code(step - 1), now, Some(step)),
            None
        );
        for junk in ["", "50471", "0050471", "05047a", "+50471", "０５０４７１"] {
            assert_eq!(matching_step(SECRET, junk, now, None), None, "{junk}");
        }
    }

    #[test]
    fn keys_are_written_as_apps_take_them() {
        // RFC 4648, section 10, without the padding.
        for (bytes, text) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn recovery_codes_differ_and_are_read_as_people_type_them() {
        let code = new_recovery_code();
        assert_eq!(code.len(), RECOVERY_LEN);
        assert_ne!(code, new_recovery_code());
        let typed = format!(" {} - {}", &code[..5].to_uppercase(), &code[5..]);
        assert_eq!(normal(&typed), code);
    }
}
