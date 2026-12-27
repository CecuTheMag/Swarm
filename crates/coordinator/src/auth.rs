//! Who is asking (spec 0010): accounts signed in with a session cookie, API keys of a
//! network, and the deployment's submit token for the public network.
//!
//! Secrets are stored only as hashes: passwords with Argon2id, session tokens, invite
//! tokens and API keys with SHA-256 (they are 256-bit random, so a fast hash is enough).

use crate::{api::AppError, state::AppState};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::http::{HeaderMap, Method, header};
use protocol::api::Role;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// The public volunteer network, created by migration 0005.
pub const PUBLIC_NETWORK: Uuid = Uuid::from_u128(1);

pub const SESSION_COOKIE: &str = "swarm_session";
/// The same for browsers on a server with TLS: under this name they take the cookie only
/// from the site itself over HTTPS, never from a neighbouring name (spec 0059).
const HOST_SESSION_COOKIE: &str = "__Host-swarm_session";
pub const SESSION_DAYS: i64 = 30;
/// A session nobody used for this long ends before that.
pub const IDLE_DAYS: i32 = 14;
/// Marks a browser its account signed in from, also after signing out.
pub const KNOWN_COOKIE: &str = "swarm_known";
pub const KNOWN_DAYS: i64 = 180;
pub const MIN_PASSWORD_LEN: usize = 10;

/// Prefix of API keys, so a leaked one is recognisable in logs and scanners.
pub const API_KEY_PREFIX: &str = "swk_";

/// 256 random bits from the operating system, as hex.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the OS has a random source");
    hex::encode(bytes)
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Argon2id with the crate's defaults (19 MiB, 2 passes): ~50 ms, so call it off the
/// async threads.
pub fn hash_password(password: &str) -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the OS has a random source");
    let salt = SaltString::encode_b64(&bytes).expect("16 bytes is a valid salt");
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("hashing with valid parameters cannot fail")
        .to_string()
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}

/// A hash to verify against when the account does not exist, so a wrong email takes
/// as long as a wrong password.
pub fn dummy_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| hash_password("not a real password"))
}

/// Sign-in password checks computed at once. Each takes 19 MiB and ~50 ms of a core,
/// and made-up emails never reach the per-email limit, so a flood of sign-ins queues
/// for these instead of running thousands of checks at once (spec 0016).
pub const SIGN_IN_CHECKS: usize = 4;

/// Checks `password` against the account's `hash` (the dummy one if there is no such
/// account) on a blocking thread, once one of the [`SIGN_IN_CHECKS`] is free. A sign-in
/// that waits longer than `sign_in_wait` is told to try again.
///
/// The check keeps its slot until it is done, even when the sign-in is given up (the
/// client hung up and the request was dropped): otherwise clients that hang up at once
/// would free slots while their checks still run, and the limit would not hold.
pub async fn check_sign_in(
    state: &AppState,
    password: String,
    hash: Option<String>,
) -> Result<bool, AppError> {
    let slot = state.sign_ins.clone().acquire_owned();
    let slot = tokio::time::timeout(state.config.sign_in_wait, slot)
        .await
        .map_err(|_| AppError::TooManyRequests)?
        .expect("the sign-in semaphore is never closed");
    let valid = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let hash = hash.unwrap_or_else(|| dummy_hash().to_owned());
        verify_password(&password, &hash)
    })
    .await;
    Ok(valid.unwrap_or(false))
}

/// The value of cookie `name`, if sent.
pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

/// Whether the page that sent the request was served over HTTPS (behind the proxies the
/// coordinator itself only sees HTTP). Decides the cookie's `Secure` flag.
fn secure(headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|o| o.starts_with("https://"))
}

/// The token of the session the request came with, if any.
pub fn session_token(headers: &HeaderMap) -> Option<String> {
    cookie(headers, HOST_SESSION_COOKIE).or_else(|| cookie(headers, SESSION_COOKIE))
}

/// `always_secure` marks it `Secure` whatever the page was served over: a coordinator
/// that serves TLS is in production, where no page should be plain (spec 0023).
pub fn session_cookie(token: &str, headers: &HeaderMap, always_secure: bool) -> String {
    // Browsers say where a request comes from; the desktop app does not, and looks for the
    // plain name.
    let name = if always_secure && headers.contains_key("sec-fetch-site") {
        HOST_SESSION_COOKIE
    } else {
        SESSION_COOKIE
    };
    kept_cookie(name, token, SESSION_DAYS, headers, always_secure)
}

/// A cookie for this site only, that scripts cannot read.
pub fn kept_cookie(
    name: &str,
    value: &str,
    days: i64,
    headers: &HeaderMap,
    always_secure: bool,
) -> String {
    let secure = if always_secure || secure(headers) {
        "; Secure"
    } else {
        ""
    };
    format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}",
        days * 24 * 3600
    )
}

/// Takes the session away from the browser, under whichever name it has it.
pub fn clear_session_cookies() -> HeaderMap {
    let mut clear = HeaderMap::new();
    for (name, secure) in [(SESSION_COOKIE, ""), (HOST_SESSION_COOKIE, "; Secure")] {
        let cookie = format!("{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}");
        clear.append(header::SET_COOKIE, cookie.parse().expect("ASCII cookie"));
    }
    clear
}

/// A request that changes something on a session's authority must come from this
/// site's own pages ([`own_origin`]). SameSite cookies already stop most cross-site
/// requests; this closes the rest.
pub fn same_origin(public_hosts: &[String], method: &Method, headers: &HeaderMap) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
        || own_origin(public_hosts, headers)
}

/// Whether the request's `Origin` is this site: the host it was sent to, or over HTTPS one
/// of the coordinator's public hosts, as a proxy in front may pass its upstream's address
/// as `Host` (Caddy does from 2.11 when that upstream is HTTPS).
pub fn own_origin(public_hosts: &[String], headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let Some((scheme, origin)) = text(header::ORIGIN).and_then(|o| o.split_once("://")) else {
        return false;
    };
    text(header::HOST).is_some_and(|host| origin.eq_ignore_ascii_case(host))
        || scheme == "https" && public_hosts.iter().any(|h| origin.eq_ignore_ascii_case(h))
}

#[derive(Debug, Clone)]
pub struct Account {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    /// Signs in with a code from an app too (spec 0052).
    pub second_step: bool,
}

/// The account of the session cookie, if it is valid.
pub async fn session_account(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Account>, AppError> {
    let Some(token) = session_token(headers) else {
        return Ok(None);
    };
    let token = token_hash(&token);
    let row: Option<(Uuid, String, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT a.id, a.email, a.name, a.is_admin, a.totp_on_at IS NOT NULL,
                s.last_used_at < now() - interval '5 minutes'
         FROM sessions s
         JOIN accounts a ON a.id = s.account_id
         WHERE s.token_hash = $1 AND s.expires_at > now()
           AND s.last_used_at > now() - make_interval(days => $2)",
    )
    .bind(&token)
    .bind(IDLE_DAYS)
    .fetch_optional(&state.db)
    .await?;
    let Some((id, email, name, is_admin, second_step, stale)) = row else {
        return Ok(None);
    };
    // For the list of sessions; not on every request, which would write each time.
    if stale {
        sqlx::query("UPDATE sessions SET last_used_at = now() WHERE token_hash = $1")
            .bind(&token)
            .execute(&state.db)
            .await?;
    }
    Ok(Some(Account {
        id,
        email,
        name,
        is_admin,
        second_step,
    }))
}

/// The hash of the session the request came with.
pub fn this_session(headers: &HeaderMap) -> Vec<u8> {
    token_hash(&session_token(headers).unwrap_or_default())
}

/// The browser and the system of whoever signs in, as "Firefox · Windows": names that are
/// the same in every language. Empty when the browser does not say.
pub fn device_words(headers: &HeaderMap) -> String {
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    // Browsers name those they descend from too, so the most particular come first.
    let first = |names: &[(&str, &'static str)]| {
        names
            .iter()
            .find(|(sign, _)| agent.contains(sign))
            .map(|(_, name)| *name)
    };
    let browser = first(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("FxiOS", "Firefox"),
        ("CriOS", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let system = first(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Mac OS X", "macOS"),
        ("Linux", "Linux"),
    ]);
    [browser, system]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The signed-in account, or 401. For requests that change something, also checks
/// that they come from this site.
pub async fn require_account(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
) -> Result<Account, AppError> {
    let account = session_account(state, headers)
        .await?
        .ok_or(AppError::Unauthorized)?;
    if !same_origin(&state.config.public_hosts, method, headers) {
        return Err(AppError::Forbidden);
    }
    Ok(account)
}

/// How a request may act on a network.
#[derive(Debug, Clone)]
pub struct Access {
    pub network_id: Uuid,
    pub role: Role,
    /// None for API keys and the submit token.
    pub account: Option<Account>,
    /// The name of the API key, when one asks (spec 0053).
    pub key: Option<String>,
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// Checks that the request may act on `network_id` with at least `min` role. API keys
/// (and the submit token for the public network) do the work of an admin ([`manager`] says
/// what they may not); accounts act with their membership's role. A network the caller
/// cannot see is "not found", so its existence does not leak.
pub async fn network_access(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    network_id: Uuid,
    min: Role,
) -> Result<Access, AppError> {
    // On a development machine that asks for it, the public network is open to anyone
    // who does not identify themselves, as before networks existed. Only on request: a
    // coordinator that merely lacks its token stays closed.
    if network_id == PUBLIC_NETWORK
        && state.config.open_public
        && state.config.submit_token.is_none()
        && bearer(headers).is_none()
        && session_token(headers).is_none()
    {
        return Ok(Access {
            network_id,
            role: Role::Admin,
            account: None,
            key: None,
        });
    }
    if let Some(key) = bearer(headers) {
        let (key_network, name) = named_key(state, key).await?.ok_or(AppError::Unauthorized)?;
        if key_network != network_id {
            return Err(AppError::NotFound);
        }
        if Role::Admin < min {
            return Err(AppError::Forbidden);
        }
        return Ok(Access {
            network_id,
            role: Role::Admin,
            account: None,
            key: Some(name),
        });
    }
    let account = require_account(state, method, headers).await?;
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM memberships WHERE network_id = $1 AND account_id = $2",
    )
    .bind(network_id)
    .bind(account.id)
    .fetch_optional(&state.db)
    .await?;
    let role = role
        .and_then(|r| Role::parse(&r))
        .ok_or(AppError::NotFound)?;
    if role < min {
        return Err(AppError::Forbidden);
    }
    Ok(Access {
        network_id,
        role,
        account: Some(account),
        key: None,
    })
}

/// As [`network_access`], for what only a person may do: people, keys, rules, devices and
/// the journal. A key that could make keys or invite someone would outlive its own removal
/// (spec 0056).
pub async fn manager(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    network_id: Uuid,
    min: Role,
) -> Result<Access, AppError> {
    let access = network_access(state, method, headers, network_id, min).await?;
    if access.key.is_some() {
        return Err(AppError::Forbidden);
    }
    Ok(access)
}

/// The network an API key (or the submit token) belongs to.
pub async fn key_network(state: &AppState, key: &str) -> Result<Option<Uuid>, AppError> {
    Ok(named_key(state, key).await?.map(|(network, _)| network))
}

/// The network of the request's API key; 401 without one.
pub async fn network_of_bearer(state: &AppState, headers: &HeaderMap) -> Result<Uuid, AppError> {
    let key = bearer(headers).ok_or(AppError::Unauthorized)?;
    key_network(state, key).await?.ok_or(AppError::Unauthorized)
}

/// The network of an API key, and the name it was given.
async fn named_key(state: &AppState, key: &str) -> Result<Option<(Uuid, String)>, AppError> {
    if let Some(token) = &state.config.submit_token {
        // Both sides hashed, so the comparison takes the same time whatever the guess.
        if Sha256::digest(key.as_bytes()) == Sha256::digest(token.as_bytes()) {
            return Ok(Some((PUBLIC_NETWORK, "SWARM_SUBMIT_TOKEN".into())));
        }
    }
    if !key.starts_with(API_KEY_PREFIX) {
        return Ok(None);
    }
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE api_keys SET last_used_at = now()
         WHERE token_hash = $1 AND revoked_at IS NULL RETURNING network_id, label",
    )
    .bind(token_hash(key))
    .fetch_optional(&state.db)
    .await?;
    Ok(found)
}

/// Reads no more than this from someone unknown, where larger bodies are taken.
const SMALL_BODY: u64 = 256 << 10;

/// Before a large body, or one that does not say its size, is read and parsed: whose is it?
/// The handler's own check, which knows the network, comes only after that (spec 0056).
pub async fn known_before_large(
    axum::extract::State(state): axum::extract::State<AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let headers = request.headers();
    let size: Option<u64> = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let small = size.is_some_and(|n| n <= SMALL_BODY) || request.method() == Method::GET;
    let open = state.config.open_public && state.config.submit_token.is_none();
    if !small && !open {
        let known = match bearer(headers) {
            Some(key) => named_key(&state, key).await.map(|k| k.is_some()),
            None => session_account(&state, headers).await.map(|a| a.is_some()),
        };
        match known {
            Ok(true) => {}
            Ok(false) => return AppError::Unauthorized.into_response(),
            Err(e) => return e.into_response(),
        }
    }
    next.run(request).await
}

/// Failed sign-ins per email (and wrong codes per account): after `MAX` within `WINDOW`,
/// further attempts wait.
#[derive(Default)]
pub struct LoginLimiter {
    failures: std::sync::Mutex<std::collections::HashMap<String, (u32, Instant)>>,
}

impl LoginLimiter {
    const MAX: u32 = 8;
    const WINDOW: Duration = Duration::from_secs(15 * 60);

    /// Counts an attempt before it is checked, so that guesses sent all at once do not get
    /// past the limit, or refuses it.
    pub fn attempt<'a>(&'a self, whose: &'a str) -> Result<Attempt<'a>, AppError> {
        let mut map = self.failures.lock().unwrap();
        // Bounded memory under a flood of made-up emails.
        if map.len() > 10_000 {
            map.retain(|_, (_, since)| since.elapsed() < Self::WINDOW);
        }
        let entry = map.entry(whose.to_owned()).or_insert((0, Instant::now()));
        if entry.1.elapsed() >= Self::WINDOW {
            *entry = (0, Instant::now());
        }
        if entry.0 >= Self::MAX {
            return Err(AppError::TooManyRequests);
        }
        entry.0 += 1;
        Ok(Attempt {
            limiter: self,
            whose,
            decided: false,
        })
    }

    /// Forgets the failures: the owner proved who they are.
    pub fn succeeded(&self, whose: &str) {
        self.failures.lock().unwrap().remove(whose);
    }
}

/// One attempt at a password or a code. Dropped before it is decided (the server was busy,
/// or the client hung up and learned nothing), it does not count.
pub struct Attempt<'a> {
    limiter: &'a LoginLimiter,
    whose: &'a str,
    decided: bool,
}

impl Attempt<'_> {
    pub fn wrong(mut self) {
        self.decided = true;
    }

    pub fn right(mut self) {
        self.decided = true;
        self.limiter.succeeded(self.whose);
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if !self.decided
            && let Some((n, _)) = self.limiter.failures.lock().unwrap().get_mut(self.whose)
        {
            *n = n.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn passwords_hash_and_verify() {
        let hash = hash_password("correct horse battery");
        assert!(verify_password("correct horse battery", &hash));
        assert!(!verify_password("correct horse batterY", &hash));
        assert!(!verify_password("anything", "not a hash"));
        // Salted: the same password hashes differently.
        assert_ne!(hash, hash_password("correct horse battery"));
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        let (a, b) = (random_token(), random_token());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert_eq!(token_hash(&a), token_hash(&a));
        assert_ne!(token_hash(&a), token_hash(&b));
    }

    #[test]
    fn cookies_are_read_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; swarm_session=abc; b=2"),
        );
        assert_eq!(cookie(&h, SESSION_COOKIE).as_deref(), Some("abc"));
        assert_eq!(cookie(&h, "missing"), None);
    }

    #[test]
    fn changes_must_come_from_this_site() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("swarm.example"));
        assert!(same_origin(&[], &Method::GET, &h));
        assert!(!same_origin(&[], &Method::POST, &h), "no Origin");
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!same_origin(&[], &Method::POST, &h));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://swarm.example"),
        );
        assert!(same_origin(&[], &Method::DELETE, &h));
        // Behind a proxy that passes its upstream's address as `Host`.
        h.insert(header::HOST, HeaderValue::from_static("coordinator:7700"));
        assert!(!same_origin(&[], &Method::POST, &h));
        let ours = ["swarm.example".to_owned()];
        assert!(same_origin(&ours, &Method::POST, &h));
        for foreign in [
            "https://evil.example",
            "http://swarm.example",
            "https://swarm.example.evil.example",
        ] {
            h.insert(header::ORIGIN, HeaderValue::from_static(foreign));
            assert!(!same_origin(&ours, &Method::POST, &h), "{foreign}");
        }
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://swarm.example"),
        );
        assert!(session_cookie("t", &h, false).ends_with("; Secure"));
    }

    #[test]
    fn cookies_are_secure_on_a_tls_coordinator_whatever_the_page() {
        let mut h = HeaderMap::new();
        assert!(!session_cookie("t", &h, false).contains("Secure"));
        assert!(session_cookie("t", &h, true).ends_with("; Secure"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://lan.example"),
        );
        assert!(!session_cookie("t", &h, false).contains("Secure"));
        assert!(session_cookie("t", &h, true).ends_with("; Secure"));
    }

    #[test]
    fn a_browser_is_named_in_two_words() {
        for (agent, words) in [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0",
                "Firefox · Windows",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0",
                "Edge · Windows",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1",
                "Safari · iPhone",
            ),
            (
                "Mozilla/5.0 (Linux; Android 16; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36",
                "Chrome · Android",
            ),
            ("curl/8.7.1", ""),
        ] {
            let mut h = HeaderMap::new();
            h.insert(header::USER_AGENT, HeaderValue::from_static(agent));
            assert_eq!(device_words(&h), words);
        }
        assert_eq!(device_words(&HeaderMap::new()), "");
    }

    #[test]
    fn repeated_failures_block_sign_in_for_a_while() {
        let limiter = LoginLimiter::default();
        for _ in 0..LoginLimiter::MAX {
            limiter.attempt("a@b").unwrap().wrong();
        }
        assert!(limiter.attempt("a@b").is_err());
        limiter.attempt("c@d").unwrap().right();
        limiter.succeeded("a@b");
        limiter.attempt("a@b").unwrap().right();
    }

    #[test]
    fn attempts_at_the_same_moment_count_before_they_are_checked() {
        let limiter = LoginLimiter::default();
        let running: Vec<_> = (0..LoginLimiter::MAX)
            .map(|_| limiter.attempt("a@b").unwrap())
            .collect();
        assert!(limiter.attempt("a@b").is_err());
        // Given up before an answer: they cost nothing.
        drop(running);
        assert!(limiter.attempt("a@b").is_ok());
    }
}
