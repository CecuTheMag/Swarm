//! Devices: joining a network, their connections and their records.

use super::*;

/// How a worker connection was registered.
pub enum Registration {
    /// The client returned wrong results and is blocked everywhere (spec 0004).
    Banned,
    /// The network's owner removed this device (spec 0010).
    Removed,
    Registered {
        connected_at: OffsetDateTime,
        device: DeviceRecord,
    },
}

/// A device's state in its network, as its session needs it.
#[derive(Debug, Clone, FromRow)]
pub struct DeviceRecord {
    pub id: Uuid,
    pub name: Option<String>,
    /// Its number in a private network, for a computer with the app (spec 0071).
    pub number: Option<i32>,
    pub status: String,
    pub paused: bool,
}

/// What a connection joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Joining {
    pub network_id: Uuid,
    /// A new device waits for approval.
    pub approval: bool,
    /// The device also runs reviewed community programs on the public network (spec 0012).
    pub community: bool,
}

impl Joining {
    pub fn open(network_id: Uuid) -> Self {
        Self {
            network_id,
            approval: false,
            community: true,
        }
    }
}

/// The public key a client id is bound to (spec 0023, L4), if any.
pub async fn client_key(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Vec<u8>>> {
    let key: Option<Option<Vec<u8>>> =
        sqlx::query_scalar("SELECT public_key FROM clients WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(key.flatten())
}

/// Binds `id` to `key` unless it is bound already, and returns the key it is bound to:
/// `key` itself, or another one, which the caller refuses. One statement, so two
/// connections racing for the same id cannot both win.
pub async fn bind_client_key(pool: &PgPool, id: Uuid, key: &[u8]) -> sqlx::Result<Vec<u8>> {
    sqlx::query_scalar(
        "INSERT INTO clients (id, public_key) VALUES ($1, $2)
         ON CONFLICT (id) DO UPDATE SET public_key = COALESCE(clients.public_key, EXCLUDED.public_key)
         RETURNING public_key",
    )
    .bind(id)
    .bind(key)
    .fetch_one(pool)
    .await
}

/// Whether a client may connect as a device of a network, and as which.
enum Admission {
    Banned,
    Removed,
    Device(DeviceRecord),
}

/// Finds or creates the client and its device in the network joined.
async fn admit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    device: &DeviceInfo,
    client_version: &str,
    client_id: Uuid,
    joining: Joining,
    resting: bool,
) -> sqlx::Result<Admission> {
    let Joining {
        network_id,
        approval,
        ..
    } = joining;
    let backend = backend_text(device.backend);
    sqlx::query("INSERT INTO clients (id) VALUES ($1) ON CONFLICT (id) DO NOTHING")
        .bind(client_id)
        .execute(&mut **tx)
        .await?;
    let banned: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT banned_at FROM clients WHERE id = $1")
            .bind(client_id)
            .fetch_one(&mut **tx)
            .await?;
    if banned.is_some() {
        return Ok(Admission::Banned);
    }
    let mut record: DeviceRecord = sqlx::query_as(
        "INSERT INTO devices (id, network_id, client_id, status, backend, vendor, architecture,
                              client_version, resting_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, left($8, 64), CASE WHEN $9 THEN now() END)
         ON CONFLICT (network_id, client_id) DO UPDATE
             SET backend = EXCLUDED.backend, vendor = EXCLUDED.vendor,
                 architecture = EXCLUDED.architecture, last_seen_at = now(),
                 client_version = EXCLUDED.client_version,
                 resting_at = EXCLUDED.resting_at
         RETURNING id, name, number, status, paused",
    )
    .bind(Uuid::now_v7())
    .bind(network_id)
    .bind(client_id)
    .bind(if approval { "pending" } else { "active" })
    .bind(&backend)
    .bind(&device.vendor)
    .bind(&device.architecture)
    .bind(client_version)
    .bind(resting)
    .fetch_one(&mut **tx)
    .await?;
    if record.status == "removed" {
        return Ok(Admission::Removed);
    }
    if record.number.is_none()
        && device.backend == protocol::Backend::Native
        && network_id != PUBLIC_NETWORK
    {
        record.number = Some(number(tx, network_id, record.id).await?);
    }
    Ok(Admission::Device(record))
}

/// Gives a device the next number of its network. The network's row is locked until the
/// transaction ends, so two that join at once get different ones.
async fn number(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    network_id: Uuid,
    device_id: Uuid,
) -> sqlx::Result<i32> {
    sqlx::query_scalar(
        "WITH next AS (UPDATE networks SET numbered = numbered + 1 WHERE id = $1
                       RETURNING numbered)
         UPDATE devices SET number = next.numbered FROM next WHERE devices.id = $2
         RETURNING number",
    )
    .bind(network_id)
    .bind(device_id)
    .fetch_one(&mut **tx)
    .await
}

fn backend_text(backend: protocol::Backend) -> String {
    let text = serde_json::to_value(backend).expect("enum serializes");
    text.as_str().unwrap_or_default().to_owned()
}

/// Notes a device that is there but does not compute now, because somebody uses it (spec
/// 0051): its place in the network, without a connection to give work to.
pub async fn check_in(
    db: &PgPool,
    device: &DeviceInfo,
    client_version: &str,
    client_id: Uuid,
    joining: Joining,
) -> sqlx::Result<Registration> {
    let mut tx = db.begin().await?;
    let admission = admit(&mut tx, device, client_version, client_id, joining, true).await?;
    tx.commit().await?;
    Ok(match admission {
        Admission::Banned => Registration::Banned,
        Admission::Removed => Registration::Removed,
        Admission::Device(device) => Registration::Registered {
            connected_at: OffsetDateTime::now_utc(),
            device,
        },
    })
}

/// Registers a worker connection under its client and its device in its network,
/// creating either on first sight.
pub async fn insert_worker(
    db: &PgPool,
    id: Uuid,
    device: &DeviceInfo,
    client_version: &str,
    client_id: Uuid,
    joining: Joining,
) -> sqlx::Result<Registration> {
    let Joining {
        network_id,
        community,
        ..
    } = joining;
    let mut tx = db.begin().await?;
    let record = match admit(&mut tx, device, client_version, client_id, joining, false).await? {
        Admission::Device(record) => record,
        refused => {
            tx.commit().await?;
            return Ok(match refused {
                Admission::Banned => Registration::Banned,
                _ => Registration::Removed,
            });
        }
    };
    let connected_at = sqlx::query_scalar(
        "INSERT INTO workers (id, backend, vendor, architecture, client_version, client_id,
                              network_id, device_id, community, max_buffer_size,
                              capabilities)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING connected_at",
    )
    .bind(id)
    .bind(backend_text(device.backend))
    .bind(&device.vendor)
    .bind(&device.architecture)
    .bind(client_version)
    .bind(client_id)
    .bind(network_id)
    .bind(record.id)
    .bind(community)
    .bind(
        device
            .max_buffer_size
            .map(|b| i64::try_from(b).unwrap_or(i64::MAX)),
    )
    .bind(&device.capabilities)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Registration::Registered {
        connected_at,
        device: record,
    })
}

/// Names a device that nobody has named yet; whether it did.
pub async fn name_device(db: &PgPool, device_id: Uuid, name: &str) -> sqlx::Result<bool> {
    let named = sqlx::query("UPDATE devices SET name = $2 WHERE id = $1 AND name IS NULL")
        .bind(device_id)
        .bind(name)
        .execute(db)
        .await?;
    Ok(named.rows_affected() > 0)
}

/// A device's current state in its network.
pub async fn device_record(db: &PgPool, device_id: Uuid) -> sqlx::Result<Option<DeviceRecord>> {
    sqlx::query_as("SELECT id, name, number, status, paused FROM devices WHERE id = $1")
        .bind(device_id)
        .fetch_optional(db)
        .await
}

/// Adds decided units to their devices' totals and marks them seen.
pub async fn add_device_units(db: &PgPool, counts: &[(Uuid, i32)]) -> sqlx::Result<()> {
    if counts.is_empty() {
        return Ok(());
    }
    let (ids, units): (Vec<Uuid>, Vec<i32>) = counts.iter().copied().unzip();
    sqlx::query(
        "UPDATE devices d SET units_done = d.units_done + c.units, last_seen_at = now()
         FROM unnest($1::uuid[], $2::int[]) AS c(id, units) WHERE d.id = c.id",
    )
    .bind(&ids)
    .bind(&units)
    .execute(db)
    .await?;
    Ok(())
}

/// Whether the worker's client is banned.
pub async fn worker_banned(db: &PgPool, worker_id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workers w JOIN clients c ON c.id = w.client_id
                        WHERE w.id = $1 AND c.banned_at IS NOT NULL)",
    )
    .bind(worker_id)
    .fetch_one(db)
    .await
}

/// At start-up no device is connected to this coordinator, whatever rows a previous run
/// left (a crash, a kill): their rows say so.
pub async fn mark_all_disconnected(db: &PgPool) -> sqlx::Result<u64> {
    sqlx::query("UPDATE workers SET disconnected_at = now() WHERE disconnected_at IS NULL")
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

pub async fn mark_worker_disconnected(db: &PgPool, id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE workers SET disconnected_at = now(), last_seen_at = now() WHERE id = $1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
