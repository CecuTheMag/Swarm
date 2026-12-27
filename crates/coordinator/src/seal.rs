//! Private data sealed in the database (spec 0054): AES-256-GCM, with a key of its own for
//! every value, derived from the server's (`SWARM_DATA_KEY`) and a random salt.
//!
//! Reading needs no care: [`Kept`], [`KeptBytes`] and [`KeptText`] open what is sealed and
//! pass on what is not. Writing says so: [`json`], [`bytes`] and [`text`].

use crate::auth::PUBLIC_NETWORK;
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    hkdf,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, postgres::PgValueRef};
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
};
use uuid::Uuid;

/// What sealed bytes start with; then the key's id. Nine bytes together, so that in base64
/// too (twelve letters) the start says which key sealed a value.
const MAGIC: [u8; 5] = *b"\0RSL\x01";
const ID_LEN: usize = 4;
const HEAD_LEN: usize = MAGIC.len() + ID_LEN;
const SALT_LEN: usize = 16;
/// The one field of a sealed JSON value.
const FIELD: &str = "$sealed";
/// What sealed text starts with.
const TEXT: &str = "$sealed:";

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
struct Key {
    id: [u8; ID_LEN],
    secret: Arc<[u8; 32]>,
}

/// The server's keys: the first seals, all open.
#[derive(Clone)]
pub struct Keys(Vec<Key>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keys({})", self.0.len())
    }
}

impl Keys {
    /// 32 bytes in base64 each, separated by commas.
    pub fn parse(text: &str) -> Result<Self, String> {
        let keys = text
            .split(',')
            .map(|key| {
                let secret: [u8; 32] = STANDARD
                    .decode(key.trim())
                    .ok()
                    .and_then(|k| k.try_into().ok())
                    .ok_or("a data key is 32 bytes in base64 (openssl rand -base64 32)")?;
                Ok(Key::new(secret))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self(keys))
    }

    /// A key nobody keeps, for tests.
    pub fn random() -> Self {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).expect("the OS has a random source");
        Self(vec![Key::new(secret)])
    }

    fn seal(&self, open: &[u8]) -> Vec<u8> {
        let key = &self.0[0];
        let mut salt = [0; SALT_LEN];
        getrandom::fill(&mut salt).expect("the OS has a random source");
        let mut out = Vec::with_capacity(HEAD_LEN + SALT_LEN + open.len() + 16);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&key.id);
        out.extend_from_slice(&salt);
        let mut body = open.to_vec();
        key.for_value(&salt)
            .seal_in_place_append_tag(nonce(), Aad::from(&out[..HEAD_LEN]), &mut body)
            .expect("a value is far below the cipher's limit");
        out.extend_from_slice(&body);
        out
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, BoxError> {
        let (head, rest) = sealed
            .split_at_checked(HEAD_LEN)
            .ok_or("a sealed value is cut short")?;
        let (salt, body) = rest
            .split_at_checked(SALT_LEN)
            .ok_or("a sealed value is cut short")?;
        let key = self
            .0
            .iter()
            .find(|k| k.id == head[MAGIC.len()..])
            .ok_or("sealed with a key this server does not have (SWARM_DATA_KEY)")?;
        let mut body = body.to_vec();
        let len = key
            .for_value(salt)
            .open_in_place(nonce(), Aad::from(head), &mut body)
            .map_err(|_| "a sealed value was altered")?
            .len();
        body.truncate(len);
        Ok(body)
    }

    /// What everything sealed with the first key starts with.
    fn head(&self) -> [u8; HEAD_LEN] {
        let mut head = [0; HEAD_LEN];
        head[..MAGIC.len()].copy_from_slice(&MAGIC);
        head[MAGIC.len()..].copy_from_slice(&self.0[0].id);
        head
    }
}

impl Key {
    fn new(secret: [u8; 32]) -> Self {
        let hash = Sha256::new()
            .chain_update(b"swarm data key id")
            .chain_update(secret)
            .finalize();
        Self {
            id: hash[..ID_LEN].try_into().expect("a hash is longer"),
            secret: Arc::new(secret),
        }
    }

    fn for_value(&self, salt: &[u8]) -> LessSafeKey {
        let derived = hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
            .extract(&self.secret[..])
            .expand(&[b"swarm sealed value"], &AES_256_GCM)
            .map(UnboundKey::from)
            .expect("the cipher's key length is allowed");
        LessSafeKey::new(derived)
    }
}

/// Every value has its own key, so the nonce never repeats under one.
fn nonce() -> Nonce {
    Nonce::assume_unique_for_key([0; NONCE_LEN])
}

/// The process's keys: values are opened where rows are decoded, far from any state.
static KEYS: OnceLock<Keys> = OnceLock::new();

/// Sets the process's keys; the first call counts.
pub fn use_keys(keys: Keys) {
    let _ = KEYS.set(keys);
}

fn open_any(value: &[u8]) -> Result<Vec<u8>, BoxError> {
    KEYS.get()
        .ok_or("sealed, and this server has no key (SWARM_DATA_KEY)")?
        .open(value)
}

/// A job's `value` as it is to be stored: open on the public network, whose jobs any
/// volunteer's browser computes.
pub fn json(network: Uuid, value: &Value) -> Cow<'_, Value> {
    if network == PUBLIC_NETWORK {
        Cow::Borrowed(value)
    } else {
        private(value)
    }
}

/// `value` as it is to be stored, whatever its network.
pub fn private(value: &Value) -> Cow<'_, Value> {
    match KEYS.get() {
        Some(keys) => Cow::Owned(sealed_json(keys, value)),
        None => Cow::Borrowed(value),
    }
}

fn sealed_json(keys: &Keys, value: &Value) -> Value {
    let open = serde_json::to_vec(value).expect("JSON is JSON");
    serde_json::json!({ FIELD: STANDARD.encode(keys.seal(&open)) })
}

fn open_json(value: Value) -> Result<Value, BoxError> {
    let sealed = match &value {
        Value::Object(o) if o.len() == 1 => o.get(FIELD).and_then(Value::as_str),
        _ => None,
    };
    match sealed {
        Some(text) => Ok(serde_json::from_slice(&open_any(&STANDARD.decode(text)?)?)?),
        None => Ok(value),
    }
}

pub fn bytes(open: &[u8]) -> Cow<'_, [u8]> {
    match KEYS.get() {
        Some(keys) => Cow::Owned(keys.seal(open)),
        None => Cow::Borrowed(open),
    }
}

pub fn text(open: &str) -> Cow<'_, str> {
    match KEYS.get() {
        Some(keys) => Cow::Owned(format!(
            "{TEXT}{}",
            STANDARD.encode(keys.seal(open.as_bytes()))
        )),
        None => Cow::Borrowed(open),
    }
}

/// A `jsonb` value, opened if it was sealed.
#[derive(Debug, Clone)]
pub struct Kept(pub Value);

/// A `bytea` value, opened if it was sealed.
#[derive(Debug, Clone)]
pub struct KeptBytes(pub Vec<u8>);

/// A `text` value, opened if it was sealed.
#[derive(Debug, Clone)]
pub struct KeptText(pub String);

impl Kept {
    pub fn read<T: serde::de::DeserializeOwned>(self) -> sqlx::Result<T> {
        serde_json::from_value(self.0).map_err(|e| sqlx::Error::Decode(e.into()))
    }
}

macro_rules! read_as {
    ($kept:ty, $stored:ty, $open:expr) => {
        impl sqlx::Type<Postgres> for $kept {
            fn type_info() -> sqlx::postgres::PgTypeInfo {
                <$stored as sqlx::Type<Postgres>>::type_info()
            }
            fn compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
                <$stored as sqlx::Type<Postgres>>::compatible(ty)
            }
        }
        impl<'r> sqlx::Decode<'r, Postgres> for $kept {
            fn decode(value: PgValueRef<'r>) -> Result<Self, BoxError> {
                let stored = <$stored as sqlx::Decode<Postgres>>::decode(value)?;
                #[allow(clippy::redundant_closure_call)]
                Ok(Self($open(stored)?))
            }
        }
    };
}
read_as!(Kept, Value, open_json);
read_as!(KeptBytes, Vec<u8>, |b: Vec<u8>| if b.starts_with(&MAGIC) {
    open_any(&b)
} else {
    Ok(b)
});
read_as!(KeptText, String, |t: String| match t.strip_prefix(TEXT) {
    Some(sealed) => Ok::<_, BoxError>(String::from_utf8(open_any(&STANDARD.decode(sealed)?)?)?),
    None => Ok(t),
});

const WORD: &[u8] = b"open";

/// Checks at start that this server can open what the database holds, and notes its key.
pub async fn check(db: &PgPool, keys: Option<&Keys>) -> anyhow::Result<()> {
    let known: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as("SELECT id, word FROM seal_keys")
        .fetch_all(db)
        .await?;
    let Some(keys) = keys else {
        anyhow::ensure!(
            known.is_empty(),
            "this database holds sealed data: set SWARM_DATA_KEY to its key (it is kept \
             beside every backup, see docs/specs/0054-private-data-sealed.md)"
        );
        return Ok(());
    };
    for (id, word) in known {
        anyhow::ensure!(
            keys.open(&word).is_ok_and(|w| w == WORD),
            "SWARM_DATA_KEY lacks the key {} that data in this database is sealed with: add \
             it after the new one, separated by a comma",
            hex::encode(id)
        );
    }
    sqlx::query("INSERT INTO seal_keys (id, word) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(&keys.0[0].id[..])
        .bind(keys.seal(WORD))
        .execute(db)
        .await?;
    Ok(())
}

/// A column that holds private data, and which of its rows.
struct Column {
    table: &'static str,
    key: &'static str,
    name: &'static str,
    kind: Kind,
    /// Joins and conditions on the row `t`.
    of: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Json,
    Bytes,
    Text,
}

/// Every column with private data. Public jobs are not ([`PUBLIC_NETWORK`]).
const COLUMNS: &[Column] = {
    const JOB: &str = "t.network_id <> '00000000-0000-0000-0000-000000000001'";
    const LEASE: &str = "EXISTS (SELECT 1 FROM units u WHERE u.id = t.unit_id
         AND u.network_id <> '00000000-0000-0000-0000-000000000001')";
    const fn of(
        table: &'static str,
        key: &'static str,
        name: &'static str,
        kind: Kind,
        of: &'static str,
    ) -> Column {
        Column {
            table,
            key,
            name,
            kind,
            of,
        }
    }
    &[
        of("accounts", "id", "totp_secret", Kind::Bytes, "true"),
        of("schools", "id", "data", Kind::Json, "true"),
        of("jobs", "id", "params", Kind::Json, JOB),
        of("jobs", "id", "result", Kind::Json, JOB),
        of("units", "id", "params", Kind::Json, JOB),
        of("units", "id", "output", Kind::Json, JOB),
        of("leases", "id", "output", Kind::Json, LEASE),
        of("transcript_edits", "id", "text", Kind::Text, "true"),
        of("team_runs", "id", "goal", Kind::Text, "true"),
        of("team_runs", "id", "tests", Kind::Text, "true"),
        of("team_runs", "id", "plan", Kind::Json, "true"),
        of("team_runs", "id", "result", Kind::Json, "true"),
        of("blobs", "sha256", "bytes", Kind::Bytes, "true"),
        of("modules", "sha256", "bytes", Kind::Bytes, "true"),
        of("job_images", "job_id", "png", Kind::Bytes, "true"),
    ]
};

/// How many rows are sealed between two breaths.
const BATCH: i64 = 100;

/// Seals what was stored open, or with an older key; then forgets the older keys. Returns
/// how many values it sealed. Safe to stop and start again.
pub async fn seal_rest(db: &PgPool, keys: &Keys) -> sqlx::Result<u64> {
    let mut total = 0;
    for column in COLUMNS {
        total += seal_column(db, keys, column).await?;
    }
    sqlx::query("DELETE FROM seal_keys WHERE id <> $1")
        .bind(&keys.0[0].id[..])
        .execute(db)
        .await?;
    Ok(total)
}

async fn seal_column(db: &PgPool, keys: &Keys, c: &Column) -> sqlx::Result<u64> {
    let Column {
        table,
        key,
        name,
        kind,
        of,
    } = c;
    let head = keys.head();
    let start = STANDARD.encode(head);
    // Not yet sealed with today's key.
    let open = match kind {
        Kind::Json => format!("left(coalesce(t.{name}->>'{FIELD}', ''), 12) <> '{start}'"),
        Kind::Text => format!("left(t.{name}, 20) <> '{TEXT}{start}'"),
        Kind::Bytes => format!(
            "substring(t.{name} FROM 1 FOR {HEAD_LEN}) <> '\\x{}'::bytea",
            hex::encode(head)
        ),
    };
    let id = if *key == "sha256" { "text" } else { "uuid" };
    // In order of the key, so nothing is looked at twice. The names are this file's own.
    let next = format!(
        "SELECT t.{key}::text, t.{name} FROM {table} t
         WHERE ($1::{id} IS NULL OR t.{key} > $1::{id}) AND t.{name} IS NOT NULL
           AND {open} AND {of}
         ORDER BY t.{key} LIMIT {BATCH}"
    );
    // Only if it is still what was read: a job may have finished meanwhile.
    let replace =
        format!("UPDATE {table} t SET {name} = $2 WHERE t.{key} = $1::{id} AND t.{name} = $3");
    let mut after: Option<String> = None;
    let mut sealed = 0;
    loop {
        let sql = sqlx::AssertSqlSafe(next.clone());
        let mut last = None;
        macro_rules! batch {
            ($stored:ty, $open:expr, $seal:expr) => {{
                let rows: Vec<(String, $stored)> =
                    sqlx::query_as(sql).bind(&after).fetch_all(db).await?;
                for (id, old) in rows {
                    let open = $open(old.clone()).map_err(sqlx::Error::Decode)?;
                    let new = $seal(&open);
                    // Read back before the open copy goes.
                    if $open(new.clone()).map_err(sqlx::Error::Decode)? != open {
                        return Err(sqlx::Error::Decode("a sealed value reads otherwise".into()));
                    }
                    sealed += sqlx::query(sqlx::AssertSqlSafe(replace.clone()))
                        .bind(&id)
                        .bind(new)
                        .bind(old)
                        .execute(db)
                        .await?
                        .rows_affected();
                    last = Some(id);
                }
            }};
        }
        match kind {
            Kind::Json => batch!(
                Value,
                |v: Value| match v.get(FIELD).and_then(Value::as_str) {
                    Some(s) => Ok::<Value, BoxError>(serde_json::from_slice(
                        &keys.open(&STANDARD.decode(s)?)?
                    )?),
                    None => Ok(v),
                },
                |v: &Value| sealed_json(keys, v)
            ),
            Kind::Bytes => batch!(
                Vec<u8>,
                |b: Vec<u8>| if b.starts_with(&MAGIC) {
                    keys.open(&b)
                } else {
                    Ok(b)
                },
                |b: &Vec<u8>| keys.seal(b)
            ),
            Kind::Text => batch!(
                String,
                |t: String| match t.strip_prefix(TEXT) {
                    Some(s) =>
                        Ok::<String, BoxError>(String::from_utf8(keys.open(&STANDARD.decode(s)?)?)?),
                    None => Ok(t),
                },
                |t: &String| format!("{TEXT}{}", STANDARD.encode(keys.seal(t.as_bytes())))
            ),
        }
        if last.is_none() {
            return Ok(sealed);
        }
        after = last;
        tokio::task::yield_now().await;
    }
}

/// What a log may hold of a reason a device or a parser gave: a parser quotes the data it
/// could not read, so whatever is quoted goes, and a long text is cut.
pub fn for_log(reason: &str) -> String {
    let quote = ['"', '`', '\'', '„'];
    let open = match (reason.find(quote), reason.rfind(['"', '`', '\'', '“'])) {
        (Some(from), Some(to)) if from < to => {
            let after = reason[to..].chars().skip(1);
            reason[..from].chars().chain(['…']).chain(after).collect()
        }
        (Some(from), _) => format!("{}…", &reason[..from]),
        _ => reason.to_owned(),
    };
    open.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_in_the_log_quotes_nothing() {
        for (reason, logged) in [
            ("7 hits, not 8", "7 hits, not 8"),
            (
                r#"invalid type: string "Иванова \"Х\"", expected u32"#,
                "invalid type: string …, expected u32",
            ),
            (
                "no teacher „Иванова“ in `a` or `b`: gone",
                "no teacher …: gone",
            ),
            ("cut short: \"Ива", "cut short: …"),
        ] {
            assert_eq!(for_log(reason), logged);
        }
        assert_eq!(for_log(&"я".repeat(900)).chars().count(), 200);
    }

    #[test]
    fn a_value_opens_with_its_key_only_and_unaltered() {
        let (keys, others) = (Keys::random(), Keys::random());
        let sealed = keys.seal("Иванова".as_bytes());
        assert_eq!(keys.open(&sealed).unwrap(), "Иванова".as_bytes());
        assert_ne!(sealed, keys.seal("Иванова".as_bytes()));
        assert!(others.open(&sealed).is_err());
        for i in 0..sealed.len() {
            let mut altered = sealed.clone();
            altered[i] ^= 1;
            assert!(keys.open(&altered).is_err(), "byte {i}");
            assert!(keys.open(&sealed[..i]).is_err(), "cut at {i}");
        }
    }

    #[test]
    fn a_new_first_key_seals_and_the_old_one_still_opens() {
        let (a, b) = (STANDARD.encode([1; 32]), STANDARD.encode([2; 32]));
        let old = Keys::parse(&a).unwrap();
        let both = Keys::parse(&format!("{b}, {a}")).unwrap();
        assert_eq!(both.open(&old.seal(b"x")).unwrap(), b"x");
        assert!(old.open(&both.seal(b"x")).is_err());
        assert!(both.seal(b"x").starts_with(&both.head()));
        assert!(
            STANDARD
                .encode(both.seal(b"x"))
                .starts_with(&STANDARD.encode(both.head()))
        );
        for bad in ["", "abc", &a[..20], &format!("{a},")] {
            assert!(Keys::parse(bad).is_err(), "{bad}");
        }
    }
}
