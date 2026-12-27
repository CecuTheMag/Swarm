//! PostgreSQL persistence. Every state transition that must be atomic is a
//! single transaction here, so correctness does not depend on how many
//! coordinator instances run.

use crate::seal::{self, Kept, KeptBytes};
use crate::{auth::PUBLIC_NETWORK, state::Config, templates};
use protocol::{DeviceInfo, JobStatus, JobSummary, TemplateRef};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json};
use time::OffsetDateTime;
use uuid::Uuid;

/// Runs a transaction again when PostgreSQL aborted it to resolve a deadlock or a
/// serialization conflict. Such a transaction was rolled back completely, so running
/// it again is safe. Concurrent completions, releases and bans touch overlapping rows
/// (a ban reverses verdicts on other clients' leases), so deadlocks can happen.
pub async fn retrying<T, F, Fut>(mut tx: F) -> sqlx::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = sqlx::Result<T>>,
{
    const ATTEMPTS: u32 = 5;
    let mut attempt = 1;
    loop {
        match tx().await {
            Err(sqlx::Error::Database(e))
                if attempt < ATTEMPTS && matches!(e.code().as_deref(), Some("40P01" | "40001")) =>
            {
                tracing::debug!(attempt, code = ?e.code(), "retrying transaction");
                // Random back-off so the two sides do not collide again.
                let ms = fastrand::u64(1..=(5 << attempt));
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                attempt += 1;
            }
            result => return result,
        }
    }
}

pub fn unix_ms(t: OffsetDateTime) -> i64 {
    (t.unix_timestamp_nanos() / 1_000_000) as i64
}

#[derive(FromRow)]
struct JobRow {
    id: Uuid,
    network_id: Uuid,
    template: String,
    status: String,
    params: Kept,
    units_total: i32,
    units_done: i32,
    result: Option<Kept>,
    error: Option<String>,
    quorum: i32,
    owner_network_id: Option<Uuid>,
    created_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    hidden: bool,
    no_device: bool,
}

impl From<JobRow> for JobSummary {
    fn from(r: JobRow) -> Self {
        JobSummary {
            id: r.id,
            network_id: r.network_id,
            template: r.template,
            // The CHECK constraint guarantees one of the known values.
            status: JobStatus::parse(&r.status).unwrap_or(JobStatus::Failed),
            params: r.params.0,
            units_total: r.units_total as u32,
            units_done: r.units_done as u32,
            result: r.result.map(|j| j.0),
            error: r.error,
            quorum: r.quorum as u32,
            owner_network_id: r.owner_network_id,
            created_at: unix_ms(r.created_at),
            finished_at: r.finished_at.map(unix_ms),
            hidden: r.hidden,
            no_device: r.no_device,
        }
    }
}

/// Columns of `JobRow`; a macro so queries stay `&'static str` (checked by sqlx).
macro_rules! job_columns {
    () => {
        "id, network_id, template, status, params, units_total, units_done, result, error, quorum,
         owner_network_id, created_at, finished_at, hidden_at IS NOT NULL AS hidden,
         (needs IS NOT NULL AND status IN ('queued', 'running') AND NOT EXISTS (
             SELECT 1 FROM workers w WHERE w.network_id = jobs.network_id
                AND w.disconnected_at IS NULL AND w.capabilities @> ARRAY[jobs.needs]
         )) AS no_device"
    };
}

/// A job to create.
pub struct NewJob<'a> {
    /// The network whose devices compute it.
    pub network_id: Uuid,
    pub template: &'a templates::Registered,
    pub params: &'a Value,
    pub unit_params: Vec<Value>,
    /// Agreeing results each unit needs (spec 0004).
    pub quorum: u32,
    /// Hash of the code workers run: the template's kernel, or a program's module.
    pub kernel_sha256: Option<String>,
    /// The program a program job runs (spec 0012).
    pub program_id: Option<Uuid>,
    /// The network that submitted a job running on the public network.
    pub owner_network_id: Option<Uuid>,
    /// A chat request's conversation hash (spec 0027).
    pub conversation: Option<String>,
    /// The device that should answer it, and for how many seconds only it may.
    pub prefer: Option<(Uuid, f64)>,
}

impl<'a> NewJob<'a> {
    /// A job of one of Рояк's templates.
    pub fn new(
        network_id: Uuid,
        template: &'a templates::Registered,
        params: &'a Value,
        unit_params: Vec<Value>,
        quorum: u32,
    ) -> Self {
        Self {
            network_id,
            template,
            params,
            unit_params,
            quorum,
            kernel_sha256: template.sha256.clone(),
            program_id: None,
            owner_network_id: None,
            conversation: None,
            prefer: None,
        }
    }
}

/// The files (table `blobs`) a job's units read, by their hashes: the one all its units
/// name, or a recording's pieces. Kept beside the sealed values, to know when a file may go.
fn files_of(template: &dyn templates::Template, params: &Value, units: &[Value]) -> Vec<String> {
    let named = template
        .blob_field()
        .and_then(|field| units.first()?[field].as_str());
    let pieces = params["chunks"].as_array().into_iter().flatten();
    let mut files: Vec<String> = pieces
        .filter_map(|c| c["sha256"].as_str())
        .chain(named)
        .map(str::to_owned)
        .collect();
    files.sort();
    files.dedup();
    files
}

/// Creates a job and all its units in one transaction.
pub async fn create_job(db: &PgPool, new: NewJob<'_>) -> sqlx::Result<JobSummary> {
    let mut tx = db.begin().await?;
    // Results are committed without waiting for the disk (see `connect`); a job the
    // API confirmed must survive a crash.
    sqlx::query("SET LOCAL synchronous_commit = on")
        .execute(&mut *tx)
        .await?;
    let job = insert_job(&mut tx, new).await?;
    tx.commit().await?;
    Ok(job.into())
}

/// Inserts a job and its units. A template whose units are not compared between
/// devices runs them with its own quorum; `quorum` is then kept for its follow-up.
async fn insert_job(tx: &mut Transaction<'_, Postgres>, new: NewJob<'_>) -> sqlx::Result<JobRow> {
    let NewJob {
        network_id,
        template,
        params,
        unit_params,
        quorum,
        kernel_sha256,
        program_id,
        owner_network_id,
        conversation,
        prefer,
    } = new;
    let follow_up_quorum = quorum.max(1) as i32;
    let quorum = template.template.fixed_quorum().unwrap_or(quorum).max(1) as i32;
    let job_id = Uuid::now_v7();
    let job: JobRow = sqlx::query_as(concat!(
        "INSERT INTO jobs (id, template, template_version, template_sha256, params, status,
                           units_total, network_id, quorum, program_id, owner_network_id,
                           min_gpu_buffer, needs, follow_up_quorum, conversation,
                           prefer_device, prefer_until, model, iterations, files)
         VALUES ($1, $2, $3, $4, $5, 'queued', $6, $7, $8, $9, $10, $11, $12, $13, $14,
                 $15, now() + make_interval(secs => $16), $17, $18, $19)
         RETURNING ",
        job_columns!(),
        ""
    ))
    .bind(job_id)
    .bind(template.template.id())
    .bind(template.template.version() as i32)
    .bind(&kernel_sha256)
    .bind(Json(seal::json(network_id, params)))
    .bind(unit_params.len() as i32)
    .bind(network_id)
    .bind(quorum)
    .bind(program_id)
    .bind(owner_network_id)
    .bind(
        template
            .template
            .min_gpu_buffer(params)
            .map(|b| i64::try_from(b).unwrap_or(i64::MAX)),
    )
    .bind(template.template.needs(params))
    .bind(follow_up_quorum)
    .bind(conversation)
    .bind(prefer.map(|(device, _)| device))
    .bind(prefer.map_or(0.0, |(_, secs)| secs))
    .bind(params["model"].as_str())
    .bind(params["iterations"].as_f64())
    .bind(files_of(template.template, params, &unit_params))
    .fetch_one(&mut **tx)
    .await?;

    let ids: Vec<Uuid> = (0..unit_params.len()).map(|_| Uuid::now_v7()).collect();
    let seqs: Vec<i32> = (0..unit_params.len() as i32).collect();
    let unit_params: Vec<Value> = unit_params
        .iter()
        .map(|p| seal::json(network_id, p).into_owned())
        .collect();
    sqlx::query(
        "INSERT INTO units (id, job_id, seq, params, status, created_at, target, network_id)
         SELECT id, $2, seq, params, 'pending', $5, $6, $7
         FROM unnest($1::uuid[], $3::int[], $4::jsonb[]) AS u(id, seq, params)",
    )
    .bind(&ids)
    .bind(job_id)
    .bind(&seqs)
    .bind(&unit_params)
    .bind(job.created_at)
    .bind(quorum)
    .bind(network_id)
    .execute(&mut **tx)
    .await?;
    Ok(job)
}

/// Stores bytes that units refer to by their hash, for good; storing them again changes
/// nothing. If they came first as a recording (spec 0036), they are no longer deleted as
/// one.
pub async fn put_blob(db: &PgPool, bytes: &[u8]) -> sqlx::Result<String> {
    let sha256 = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(bytes));
    sqlx::query("INSERT INTO blobs (sha256, bytes) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(&sha256)
        .bind(seal::bytes(bytes))
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM recordings WHERE sha256 = $1")
        .bind(&sha256)
        .execute(db)
        .await?;
    Ok(sha256)
}

pub async fn blob(db: &PgPool, sha256: &str) -> sqlx::Result<Option<Vec<u8>>> {
    let bytes: Option<KeptBytes> = sqlx::query_scalar("SELECT bytes FROM blobs WHERE sha256 = $1")
        .bind(sha256)
        .fetch_optional(db)
        .await?;
    Ok(bytes.map(|b| b.0))
}

/// Gives a template the blob its checks read, when it does not hold it (spec 0024: a
/// coordinator that restarted mid-job). A blob that is missing or that the template
/// refuses is logged; the check then goes on without it.
async fn load_template_blob(
    tx: &mut Transaction<'_, Postgres>,
    template: &dyn templates::Template,
    job_params: &Value,
) -> sqlx::Result<()> {
    let Some(sha256) = template.needs_blob(job_params) else {
        return Ok(());
    };
    let bytes: Option<KeptBytes> = sqlx::query_scalar("SELECT bytes FROM blobs WHERE sha256 = $1")
        .bind(&sha256)
        .fetch_optional(&mut **tx)
        .await?;
    match bytes.map(|b| template.load_blob(&sha256, &b.0)) {
        Some(Ok(())) => {}
        Some(Err(e)) => tracing::error!(%sha256, error = %e, "a job's blob could not be read"),
        None => tracing::error!(%sha256, "a job's blob is missing"),
    }
    Ok(())
}

/// Jobs a network has queued or running on the public network (spec 0012).
pub async fn public_jobs_of(db: &PgPool, network_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM jobs
         WHERE owner_network_id = $1 AND status IN ('queued', 'running')",
    )
    .bind(network_id)
    .fetch_one(db)
    .await
}

/// The accepted output of each unit of a job in unit order; `None` for units not
/// decided yet.
pub async fn unit_outputs(db: &PgPool, job_id: Uuid) -> sqlx::Result<Vec<Option<Value>>> {
    let outputs: Vec<Option<Kept>> = sqlx::query_scalar(
        "SELECT CASE WHEN status = 'done' THEN output END FROM units WHERE job_id = $1 ORDER BY seq",
    )
    .bind(job_id)
    .fetch_all(db)
    .await?;
    Ok(outputs.into_iter().map(|o| o.map(|j| j.0)).collect())
}

pub async fn get_job(db: &PgPool, id: Uuid) -> sqlx::Result<Option<JobSummary>> {
    let row: Option<JobRow> = sqlx::query_as(concat!(
        "SELECT ",
        job_columns!(),
        " FROM jobs WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(Into::into))
}

/// A network's latest jobs, newest first.
pub async fn recent_jobs(
    db: &PgPool,
    network_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<JobSummary>> {
    let rows: Vec<JobRow> = sqlx::query_as(concat!(
        "SELECT ",
        job_columns!(),
        " FROM jobs WHERE (network_id = $1 OR owner_network_id = $1)
            AND (hidden_at IS NULL OR status IN ('queued', 'running'))
          ORDER BY created_at DESC, id DESC LIMIT $2"
    ))
    .bind(network_id)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// The jobs created up to `until` (Unix milliseconds, that one included), newest first:
/// those listed, or those put away (spec 0038).
pub async fn older_jobs(
    db: &PgPool,
    network_id: Uuid,
    hidden: bool,
    until: Option<i64>,
    limit: i64,
) -> sqlx::Result<Vec<JobSummary>> {
    let rows: Vec<JobRow> = sqlx::query_as(concat!(
        "SELECT ",
        job_columns!(),
        " FROM jobs WHERE (network_id = $1 OR owner_network_id = $1)
            AND (hidden_at IS NOT NULL AND status IN ('done', 'failed')) = $2
            AND ($3::bigint IS NULL OR created_at < to_timestamp(($3 + 1) / 1000.0))
          ORDER BY created_at DESC, id DESC LIMIT $4"
    ))
    .bind(network_id)
    .bind(hidden)
    .bind(until)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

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
    let record: DeviceRecord = sqlx::query_as(
        "INSERT INTO devices (id, network_id, client_id, status, backend, vendor, architecture,
                              client_version, resting_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, left($8, 64), CASE WHEN $9 THEN now() END)
         ON CONFLICT (network_id, client_id) DO UPDATE
             SET backend = EXCLUDED.backend, vendor = EXCLUDED.vendor,
                 architecture = EXCLUDED.architecture, last_seen_at = now(),
                 client_version = EXCLUDED.client_version,
                 resting_at = EXCLUDED.resting_at
         RETURNING id, name, status, paused",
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
    Ok(Admission::Device(record))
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

/// Names a device that nobody has named yet.
pub async fn name_device(db: &PgPool, device_id: Uuid, name: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE devices SET name = $2 WHERE id = $1 AND name IS NULL")
        .bind(device_id)
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}

/// A device's current state in its network.
pub async fn device_record(db: &PgPool, device_id: Uuid) -> sqlx::Result<Option<DeviceRecord>> {
    sqlx::query_as("SELECT id, name, status, paused FROM devices WHERE id = $1")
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

pub struct Claim {
    pub lease_id: Uuid,
    pub unit_id: Uuid,
    pub job_id: Uuid,
    pub template: TemplateRef,
    pub params: Value,
    pub expires_at: OffsetDateTime,
    /// Set when this claim moved the job from queued to running.
    pub job_started: Option<JobSummary>,
}

/// A worker's client and its standing, and whether the worker runs community programs.
#[derive(FromRow)]
struct ClientStanding {
    id: Uuid,
    correct: i32,
    incorrect: i32,
    banned: bool,
    community: bool,
}

async fn client_of(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
) -> sqlx::Result<ClientStanding> {
    // Workers registered before spec 0004 have no client: each is its own, untrusted.
    let row: Option<ClientStanding> = sqlx::query_as(
        "SELECT coalesce(c.id, w.id) AS id, coalesce(c.correct, 0) AS correct,
                coalesce(c.incorrect, 0) AS incorrect,
                coalesce(c.banned_at IS NOT NULL, false) AS banned, w.community
         FROM workers w LEFT JOIN clients c ON c.id = w.client_id WHERE w.id = $1",
    )
    .bind(worker_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.unwrap_or(ClientStanding {
        id: worker_id,
        correct: 0,
        incorrect: 0,
        banned: false,
        community: true,
    }))
}

/// Leases a unit to `worker_id`, or returns `None` if there is nothing for it (or its
/// client is banned).
///
/// Units are taken in job order. A unit stays claimable until enough copies are out
/// to reach its `target` number of results, so redundant copies run in parallel, and a
/// client never gets a unit it holds or has answered: one client cannot verify itself.
/// A client whose lease of a unit was released may get it again.
/// `SKIP LOCKED` lets concurrent claimers pass over rows another transaction is taking.
/// Sometimes the answer is a copy of an already verified unit instead (a honeypot), and
/// a trusted client may get a unit to compute alone (spec 0004).
///
/// A device works for its own network; when that has nothing pending and `lend` is set,
/// for the public network (spec 0010). Honeypots come from either, never from another
/// client's network. Program units of the public network go only to devices that allow
/// community programs (spec 0012).
pub async fn claim_unit(
    db: &PgPool,
    worker_id: Uuid,
    network_id: Uuid,
    lend: bool,
    cfg: &Config,
) -> sqlx::Result<Option<Claim>> {
    let mut tx = db.begin().await?;
    let client = client_of(&mut tx, worker_id).await?;
    if client.banned {
        return Ok(None);
    }
    let trusted = cfg.is_trusted(client.correct, client.incorrect);

    let honeypot_rate = if trusted {
        cfg.honeypot_rate
    } else {
        cfg.new_client_honeypot_rate
    };
    if fastrand::f64() < honeypot_rate
        && let Some(claim) = claim_honeypot(&mut tx, worker_id, client.id, network_id, cfg).await?
    {
        tx.commit().await?;
        return Ok(Some(claim));
    }

    let own_programs = network_id != PUBLIC_NETWORK || client.community;
    let mut unit = pending_unit(&mut tx, client.id, worker_id, network_id, own_programs).await?;
    if unit.is_none() && lend && network_id != PUBLIC_NETWORK {
        unit = pending_unit(
            &mut tx,
            client.id,
            worker_id,
            PUBLIC_NETWORK,
            client.community,
        )
        .await?;
    }
    if unit.is_none() {
        unit =
            straggling_unit(&mut tx, client.id, worker_id, network_id, own_programs, cfg).await?;
        if let Some(u) = &unit {
            tracing::info!(%worker_id, unit_id = %u.id, job_id = %u.job_id, "backup copy of a straggling unit");
        }
    }
    let Some(PendingUnit {
        id: unit_id,
        job_id,
        params: Kept(params),
        target,
        quorum,
    }) = unit
    else {
        return Ok(None);
    };

    let (active, results) = unit_copies(&mut tx, unit_id).await?;
    let solo = quorum > 1
        && trusted
        && active == 0
        && results == 0
        && target == quorum
        && fastrand::f64() >= cfg.spot_check_rate;
    if solo || active + results + 1 >= i64::from(target) {
        sqlx::query("UPDATE units SET status = 'leased' WHERE id = $1")
            .bind(unit_id)
            .execute(&mut *tx)
            .await?;
    }

    let (lease_id, expires_at) =
        insert_lease(&mut tx, unit_id, worker_id, cfg, false, solo).await?;

    let job_started: Option<JobRow> = sqlx::query_as(concat!(
        "UPDATE jobs SET status = 'running' WHERE id = $1 AND status = 'queued'
         RETURNING ",
        job_columns!(),
        ""
    ))
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let template = template_ref(&mut tx, job_id).await?;
    tx.commit().await?;

    Ok(Some(Claim {
        lease_id,
        unit_id,
        job_id,
        template,
        params,
        expires_at,
        job_started: job_started.map(Into::into),
    }))
}

/// The network of row `u` is the public one, where anyone may bring a device.
macro_rules! open_to_all {
    () => {
        "u.network_id = '00000000-0000-0000-0000-000000000001'"
    };
}

/// Client `c` has given as many right results as trust takes by default (spec 0004). In
/// the public network only such devices can show quickly that a unit cannot be computed:
/// anyone may connect a few and give everything back (spec 0002).
macro_rules! proven {
    () => {
        "(c.correct >= 20 AND c.banned_at IS NULL)"
    };
}

/// How long the public network keeps a unit that only unproven devices gave back.
const STRANGERS_GIVE_UP_HOURS: i32 = 24;
/// Results there that may disagree when too few are from proven devices.
const STRANGERS_RESULTS: usize = 40;

/// A unit a client may take, with what deciding it needs.
#[derive(FromRow)]
struct PendingUnit {
    id: Uuid,
    job_id: Uuid,
    params: Kept,
    target: i32,
    quorum: i32,
}

/// Whether a device of unit `u`'s network is connected that could compute it (job `j`) and
/// never had it. Only read for units given back at least once (spec 0002).
macro_rules! untried_device {
    () => {
        "EXISTS (
               SELECT 1 FROM workers ow
               JOIN devices od ON od.id = ow.device_id AND od.status = 'active' AND NOT od.paused
               LEFT JOIN clients oc ON oc.id = ow.client_id
               WHERE ow.network_id = u.network_id AND ow.disconnected_at IS NULL
                 AND oc.banned_at IS NULL
                 AND (j.min_gpu_buffer IS NULL OR j.min_gpu_buffer <= ow.max_buffer_size)
                 AND (j.needs IS NULL OR ow.capabilities @> ARRAY[j.needs])
                 AND NOT j.id = ANY(ow.unfit_jobs)
                 AND NOT EXISTS (
                     SELECT 1 FROM leases tl JOIN workers tw ON tw.id = tl.worker_id
                     WHERE tl.unit_id = u.id AND NOT tl.honeypot
                       AND (tl.worker_id = ow.id OR tw.client_id = ow.client_id)))"
    };
}

/// Whether the device (`$2`, of client `$1`) may take unit `u` of job `j`; programs and
/// Python-test units only with `$4`, at most `$5` model units at once.
macro_rules! device_fits {
    () => {
        concat!(
            "
           -- Code written by others (a network's programs, Python tests: spec 0012,
           -- 0025) only where the device agreed to run it.
           -- (A timetable's newer rules, spec 0062, are nobody's code.)
           AND ((j.program_id IS NULL AND (j.needs IS NULL OR j.needs LIKE 'tt:%')) OR $4)
           -- A language model only for a device whose GPU can hold it (spec 0017).
           AND (j.min_gpu_buffer IS NULL OR j.min_gpu_buffer <=
                (SELECT w.max_buffer_size FROM workers w WHERE w.id = $2))
           -- Units that need a capability only for a device that has it (spec 0025).
           AND (j.needs IS NULL OR
                (SELECT w.capabilities FROM workers w WHERE w.id = $2) @> ARRAY[j.needs])
           -- A model's units no more at once than the device's model serves (spec 0025).
           AND (j.needs IS NULL OR j.needs NOT LIKE 'model:%' OR $5 > (
                SELECT count(*) FROM leases l
                JOIN units lu ON lu.id = l.unit_id JOIN jobs lj ON lj.id = lu.job_id
                WHERE l.worker_id = $2 AND l.completed_at IS NULL AND l.released_at IS NULL
                  AND lj.needs LIKE 'model:%'))
           -- A chat request another device should answer (spec 0027): only after its
           -- time, or once that device is gone or paused.
           AND (j.prefer_device IS NULL OR j.prefer_until < now()
                OR j.prefer_device = (SELECT w.device_id FROM workers w WHERE w.id = $2)
                OR NOT EXISTS (SELECT 1 FROM workers pw
                               JOIN devices pd ON pd.id = pw.device_id
                               WHERE pw.device_id = j.prefer_device
                                 AND pw.disconnected_at IS NULL AND NOT pd.paused))
           -- Nor for one that computes the job's model wrongly.
           AND NOT EXISTS (SELECT 1 FROM workers w WHERE w.id = $2 AND j.id = ANY(w.unfit_jobs))
           -- One answer from each client. An answer given to the unit as a known one decided
           -- nothing: once a ban reopens the unit, the device may be the only one left.
           AND NOT EXISTS (
               SELECT 1 FROM leases l JOIN workers w ON w.id = l.worker_id
               WHERE l.unit_id = u.id AND l.released_at IS NULL
                 AND NOT (l.honeypot AND l.completed_at IS NOT NULL)
                 AND (w.client_id = $1 OR l.worker_id = $2)
           )
           -- A device that just gave the unit back lets the others try it first (spec
           -- 0002): one broken device must not use up all of a unit's tries. In the public
           -- network an unproven one waits even when there is no other.
           AND (u.releases = 0 OR NOT EXISTS (
                   SELECT 1 FROM leases gl JOIN workers gw ON gw.id = gl.worker_id
                   WHERE gl.unit_id = u.id AND gl.released_at > now() - interval '1 minute'
                     AND gl.release_reason IN ('failed', 'invalid', 'expired', 'disconnected')
                     AND (gw.client_id = $1 OR gl.worker_id = $2))
                OR (NOT ",
            untried_device!(),
            " AND (NOT ",
            open_to_all!(),
            " OR EXISTS (SELECT 1 FROM clients c WHERE c.id = $1 AND ",
            proven!(),
            "))))"
        )
    };
}

const PENDING_UNIT: &str = concat!(
    "SELECT u.id, u.job_id, u.params, u.target, j.quorum FROM units u
     JOIN jobs j ON j.id = u.job_id
     WHERE u.network_id = $3 AND u.status = 'pending'",
    device_fits!(),
    "
     -- A chat request first: someone is waiting for it (spec 0027).
     ORDER BY j.template = 'chat' DESC, u.created_at, u.job_id, u.seq
     LIMIT 1
     FOR UPDATE OF u SKIP LOCKED"
);

/// A unit out on a device far slower than its job's pace, in a job with nothing pending
/// (spec 0029). `$6`: the least time out, in seconds.
const STRAGGLING_UNIT: &str = concat!(
    "WITH out AS MATERIALIZED (
             SELECT l.unit_id, min(l.issued_at) AS since FROM leases l
             WHERE l.completed_at IS NULL AND l.released_at IS NULL AND NOT l.honeypot
             GROUP BY l.unit_id
             HAVING min(l.issued_at) < now() - make_interval(secs => $6)
         )
         SELECT u.id, u.job_id, u.params, u.target, j.quorum FROM out
         JOIN units u ON u.id = out.unit_id
         JOIN jobs j ON j.id = u.job_id
         -- The job's pace: the median of some of its timed units.
         CROSS JOIN LATERAL (
             SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY t.elapsed_ms) AS median_ms,
                    count(*) AS timed
             FROM (SELECT l.elapsed_ms FROM units tu JOIN leases l ON l.unit_id = tu.id
                   WHERE tu.job_id = j.id AND l.elapsed_ms IS NOT NULL AND NOT l.honeypot
                   ORDER BY tu.seq LIMIT 64) t
         ) pace
         WHERE u.network_id = $3 AND u.status = 'leased' AND j.status = 'running'
           AND pace.timed >= 3
           AND out.since < now() - make_interval(secs => 3 * pace.median_ms / 1000.0)
           -- The job's tail: nothing of it is waiting for a device.
           AND NOT EXISTS (SELECT 1 FROM units p WHERE p.job_id = j.id AND p.status = 'pending')
           -- No backup out yet: no more copies than the unit needs.
           AND (SELECT count(*) FROM leases l
                WHERE l.unit_id = u.id AND NOT l.honeypot AND l.released_at IS NULL
                  AND (l.completed_at IS NULL OR l.verdict IS NULL)) <= u.target",
    device_fits!(),
    "
         ORDER BY out.since
         LIMIT 1
         FOR UPDATE OF u SKIP LOCKED"
);

/// The next pending unit of `network_id` this client may take, locked; program and
/// Python-test units only with `programs`.
async fn pending_unit(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    worker_id: Uuid,
    network_id: Uuid,
    programs: bool,
) -> sqlx::Result<Option<PendingUnit>> {
    sqlx::query_as(PENDING_UNIT)
        .bind(client_id)
        .bind(worker_id)
        .bind(network_id)
        .bind(programs)
        .bind(protocol::templates::code::SLOTS)
        .fetch_optional(&mut **tx)
        .await
}

/// A unit of `network_id` held up on a slow device that this one may back up, locked
/// (spec 0029).
async fn straggling_unit(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    worker_id: Uuid,
    network_id: Uuid,
    programs: bool,
    cfg: &Config,
) -> sqlx::Result<Option<PendingUnit>> {
    sqlx::query_as(STRAGGLING_UNIT)
        .bind(client_id)
        .bind(worker_id)
        .bind(network_id)
        .bind(programs)
        .bind(protocol::templates::code::SLOTS)
        .bind(cfg.straggler_after.as_secs_f64())
        .fetch_optional(&mut **tx)
        .await
}

/// A copy of a unit verified in a finished job of this network or the public one, as
/// long as this client has not answered it.
async fn claim_honeypot(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
    client_id: Uuid,
    network_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Option<Claim>> {
    // A few random picks: a client that has answered many of the known units would
    // otherwise rarely be given one.
    let mut unit = None;
    for _ in 0..HONEYPOT_PICKS {
        unit = pick_honeypot(tx, worker_id, client_id, network_id).await?;
        if unit.is_some() {
            break;
        }
    }
    let Some((unit_id, job_id, Kept(params))) = unit else {
        return Ok(None);
    };
    let template = template_ref(tx, job_id).await?;
    if template.sha256.is_empty() {
        // The job's template is no longer registered.
        return Ok(None);
    }
    let (lease_id, expires_at) = insert_lease(tx, unit_id, worker_id, cfg, true, false).await?;
    Ok(Some(Claim {
        lease_id,
        unit_id,
        job_id,
        template,
        params,
        expires_at,
        job_started: None,
    }))
}

const HONEYPOT_PICKS: usize = 4;
/// Units looked through from the drawn one on, for one that was verified: among trusted
/// clients a tenth are (`spot_check_rate`).
const HONEYPOT_REACH: i32 = 32;

/// A random verified unit of a random finished job that this client has not answered.
/// Only jobs computed with today's kernels qualify: a known answer from another kernel
/// would fail honest workers.
async fn pick_honeypot(
    tx: &mut Transaction<'_, Postgres>,
    worker_id: Uuid,
    client_id: Uuid,
    network_id: Uuid,
) -> sqlx::Result<Option<(Uuid, Uuid, Kept)>> {
    sqlx::query_as(
        // A number is drawn once, with the job: a random() in the join condition would be
        // drawn again for every unit of the job, scanning them all and matching none or
        // several.
        "SELECT u.id, j.id, u.params
         -- A thinned job (spec 0039) has only every kept_every-th unit left.
         FROM (SELECT id, kept_every, floor(random() * ceil(units_total::float8 / kept_every))::int
                              * kept_every AS seq
               FROM jobs WHERE status = 'done' AND template_sha256 = ANY($3)
                 AND network_id = ANY($4)
                 -- Not language models: an honest device on another kind of GPU may
                 -- choose a different token at a near-tie, and a wrong answer to a
                 -- known unit bans (spec 0017, phase 3; a model's code, spec 0025).
                 AND template NOT IN ('ai', 'asr', 'code', 'chat')
                 -- A job of single results: nobody checked them.
                 AND quorum > 1
                 -- A known unit that needs a capability only for a device that has it.
                 AND (needs IS NULL OR
                      (SELECT w.capabilities FROM workers w WHERE w.id = $2) @> ARRAY[needs])
               ORDER BY random() LIMIT 1) j
         -- The first unit from that number on that two clients in good standing answered
         -- alike. Most units of a trusted client were done by it alone (spec 0004): were
         -- one made up, honest devices would be banned for the right answer.
         CROSS JOIN LATERAL (
             SELECT k.id, k.params FROM units k
             WHERE k.job_id = j.id AND k.status = 'done'
               AND k.seq >= j.seq AND k.seq < j.seq + $5 * j.kept_every
               AND (SELECT count(DISTINCT w.client_id) FROM leases l
                    JOIN workers w ON w.id = l.worker_id
                    JOIN clients c ON c.id = w.client_id
                    WHERE l.unit_id = k.id AND NOT l.honeypot
                      AND l.verdict IN ('agreed', 'trusted') AND c.banned_at IS NULL) > 1
               AND NOT EXISTS (
                   SELECT 1 FROM leases l JOIN workers w ON w.id = l.worker_id
                   WHERE l.unit_id = k.id AND l.released_at IS NULL
                     AND (w.client_id = $1 OR l.worker_id = $2))
             ORDER BY k.seq LIMIT 1
         ) u",
    )
    .bind(client_id)
    .bind(worker_id)
    .bind(templates::current_hashes())
    .bind([network_id, PUBLIC_NETWORK])
    .bind(HONEYPOT_REACH)
    .fetch_optional(&mut **tx)
    .await
}

async fn insert_lease(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
    worker_id: Uuid,
    cfg: &Config,
    honeypot: bool,
    solo: bool,
) -> sqlx::Result<(Uuid, OffsetDateTime)> {
    let lease_id = Uuid::now_v7();
    let expires_at = sqlx::query_scalar(
        "INSERT INTO leases (id, unit_id, worker_id, expires_at, honeypot, solo)
         VALUES ($1, $2, $3, now() + $4, $5, $6)
         RETURNING expires_at",
    )
    .bind(lease_id)
    .bind(unit_id)
    .bind(worker_id)
    .bind(cfg.lease_ttl)
    .bind(honeypot)
    .bind(solo)
    .fetch_one(&mut **tx)
    .await?;
    Ok((lease_id, expires_at))
}

/// The code a worker must run for the job's units: today's kernel of its template, or
/// the module of its program. Empty for a template no longer registered.
async fn template_ref(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
) -> sqlx::Result<TemplateRef> {
    let (id, version, stored): (String, i32, Option<String>) = sqlx::query_as(
        "SELECT template, template_version, template_sha256 FROM jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&mut **tx)
    .await?;
    let sha256 = match templates::get(&id) {
        Some(t) => t.sha256.clone().or(stored).unwrap_or_default(),
        None => String::new(),
    };
    Ok(TemplateRef {
        id,
        version: version as u32,
        sha256,
    })
}

/// Copies of a unit still out, and results that still count towards deciding it
/// (undecided, not from a banned client).
async fn unit_copies(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as(
        "SELECT
             count(*) FILTER (WHERE l.completed_at IS NULL AND l.released_at IS NULL),
             count(*) FILTER (WHERE l.completed_at IS NOT NULL AND l.verdict IS NULL
                                    AND c.banned_at IS NULL)
         FROM leases l
         JOIN workers w ON w.id = l.worker_id
         LEFT JOIN clients c ON c.id = w.client_id
         WHERE l.unit_id = $1 AND NOT l.honeypot",
    )
    .bind(unit_id)
    .fetch_one(&mut **tx)
    .await
}

#[derive(Debug)]
pub enum Completion {
    /// The result was recorded; the unit waits for more results to compare with.
    Recorded,
    /// This result decided the unit. `output` is the accepted one; `agreed` says
    /// whether this worker's result was among those that agreed.
    Decided {
        job_id: Uuid,
        /// The job's network, whose dashboards hear about the unit.
        network_id: Uuid,
        unit_id: Uuid,
        unit_params: Value,
        output: Value,
        agreed: bool,
        units_done: u32,
        units_total: u32,
        /// Present when this completion finished the job.
        job_finished: Option<JobSummary>,
        /// The job that finishing it created (spec 0025: the checks of written code).
        job_created: Option<Box<JobSummary>>,
        /// Clients this completion got banned, and what that reopened.
        bans: Bans,
    },
    /// The results disagree; the unit asks one more client to break the tie.
    Disputed { bans: Bans },
    /// The results never agreed: the unit and its job failed.
    Unresolved { job: Option<JobSummary> },
    /// A copy of a verified unit; `correct` says whether the result matched.
    Honeypot { correct: bool, bans: Bans },
    /// The unit was already decided; the result only counted for reputation.
    Late { agreed: bool, bans: Bans },
    /// The lease is unknown, not owned by this worker, or no longer active.
    StaleLease,
    /// The output failed template validation; the unit was returned to the queue
    /// (or, released too often, failed its job).
    InvalidOutput {
        reason: String,
        released: Released,
        bans: Bans,
    },
}

/// A client banned for wrong results (spec 0004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ban {
    pub client_id: Uuid,
    /// Wrong results it returned, known answers included.
    pub wrong_results: u32,
    /// Units it had helped decide that go back to the queue.
    pub units_redone: u32,
}

/// Bans caused by one completion, and the jobs whose units they reopened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bans {
    pub clients: Vec<Ban>,
    pub reopened_jobs: Vec<Uuid>,
}

impl Bans {
    fn extend(&mut self, other: Bans) {
        self.clients.extend(other.clients);
        for job in other.reopened_jobs {
            if !self.reopened_jobs.contains(&job) {
                self.reopened_jobs.push(job);
            }
        }
    }
}

impl Completion {
    /// Whether the worker is told its result was accepted. Honeypots always say yes,
    /// so they cannot be told apart from real work.
    pub fn accepted(&self) -> bool {
        match self {
            Self::Recorded | Self::Disputed { .. } | Self::Honeypot { .. } => true,
            Self::Decided { agreed, .. } | Self::Late { agreed, .. } => *agreed,
            Self::Unresolved { .. } | Self::StaleLease | Self::InvalidOutput { .. } => false,
        }
    }

    /// Clients this completion got banned, and the jobs whose results that reopened.
    pub fn bans(&self) -> Option<&Bans> {
        match self {
            Self::Decided { bans, .. }
            | Self::Disputed { bans }
            | Self::Honeypot { bans, .. }
            | Self::Late { bans, .. }
            | Self::InvalidOutput { bans, .. } => Some(bans),
            _ => None,
        }
    }

    /// Jobs whose accepted results were reopened by a ban in this completion.
    pub fn reopened(&self) -> &[Uuid] {
        self.bans().map_or(&[], |b| &b.reopened_jobs)
    }
}

/// A lease that can still be completed, with what deciding its unit needs.
#[derive(FromRow)]
struct ActiveLease {
    unit_id: Uuid,
    job_id: Uuid,
    network_id: Uuid,
    template: String,
    job_params: Kept,
    params: Kept,
    honeypot: bool,
    solo: bool,
    quorum: i32,
}

/// Records a worker's result for a lease and, when enough results are in, decides the
/// unit (spec 0004). The unit row lock serialises completions of one unit; the job row
/// lock serialises progress, so exactly one completion finishes and aggregates the job.
pub async fn complete_lease(
    db: &PgPool,
    worker_id: Uuid,
    lease_id: Uuid,
    output: &Value,
    elapsed_ms: u32,
    cfg: &Config,
) -> sqlx::Result<Completion> {
    let mut tx = db.begin().await?;

    let lease: Option<ActiveLease> = sqlx::query_as(
        "SELECT u.id AS unit_id, u.job_id, j.network_id, j.template, j.params AS job_params, u.params,
                l.honeypot, l.solo, j.quorum
         FROM leases l
         JOIN units u ON u.id = l.unit_id
         JOIN jobs j ON j.id = u.job_id
         WHERE l.id = $1 AND l.worker_id = $2
           AND l.completed_at IS NULL AND l.released_at IS NULL
           AND (l.honeypot OR j.status IN ('queued', 'running'))
         FOR UPDATE OF l",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(ActiveLease {
        unit_id,
        job_id,
        network_id,
        template: template_id,
        job_params: Kept(job_params),
        params: Kept(unit_params),
        honeypot,
        solo,
        quorum,
    }) = lease
    else {
        return Ok(Completion::StaleLease);
    };
    let client = client_of(&mut tx, worker_id).await?;

    let template = templates::get(&template_id);
    if let Some(t) = template {
        load_template_blob(&mut tx, t.template, &job_params).await?;
    }
    let invalid = match template {
        None => Some(format!("unknown template {template_id}")),
        Some(t) => t
            .template
            .check_output(&job_params, &unit_params, output)
            .err(),
    };
    if let Some(reason) = invalid {
        let released = release_leases(&mut tx, &[lease_id], ReleaseReason::Invalid, cfg).await?;
        let change = Standing {
            incorrect: 1,
            ..Standing::default()
        };
        let bans = adjust_client(&mut tx, client.id, change, cfg).await?;
        tx.commit().await?;
        return Ok(Completion::InvalidOutput {
            reason,
            released,
            bans,
        });
    }
    let template = template.expect("checked above");

    sqlx::query(
        "UPDATE leases SET completed_at = now(), output = $2, elapsed_ms = $3 WHERE id = $1",
    )
    .bind(lease_id)
    .bind(Json(seal::json(network_id, output)))
    .bind(elapsed_ms as i32)
    .execute(&mut *tx)
    .await?;

    let (status, accepted, target, seq): (String, Option<Kept>, i32, i32) =
        sqlx::query_as("SELECT status, output, target, seq FROM units WHERE id = $1 FOR UPDATE")
            .bind(unit_id)
            .fetch_one(&mut *tx)
            .await?;

    // A honeypot, or a result for a unit that others already decided: compare it with
    // the known output, for reputation only.
    if honeypot || status == "done" {
        let Some(Kept(known)) = accepted else {
            tx.commit().await?;
            return Ok(Completion::StaleLease);
        };
        let agreed = template.template.agree(&unit_params, output, &known);
        let verdict = match (honeypot, agreed) {
            (true, true) => "honeypot_ok",
            (true, false) => "honeypot_bad",
            // Where nothing is compared (a model's code, a chat), a late result is
            // neither right nor wrong: another device was simply first (spec 0029).
            (false, _) if template.template.fixed_quorum() == Some(1) => "superseded",
            (false, true) => "agreed",
            (false, false) => "disagreed",
        };
        let bans = record_verdicts(&mut tx, &[(lease_id, verdict)], cfg).await?;
        tx.commit().await?;
        return Ok(if honeypot {
            Completion::Honeypot {
                correct: agreed,
                bans,
            }
        } else {
            Completion::Late {
                agreed: agreed || verdict == "superseded",
                bans,
            }
        });
    }
    if status == "failed" {
        tx.commit().await?;
        return Ok(Completion::StaleLease);
    }

    // A trusted client's solo unit, or no verification at all: one result decides.
    if solo || quorum <= 1 {
        let bans = record_verdicts(&mut tx, &[(lease_id, "trusted")], cfg).await?;
        let decided = decide(
            &mut tx,
            template,
            job_id,
            unit_id,
            unit_params,
            output.clone(),
            true,
            bans,
        )
        .await?;
        tx.commit().await?;
        return Ok(decided);
    }

    // The last: whether it counts towards giving the unit up.
    let results: Vec<(Uuid, Kept, bool)> = sqlx::query_as(concat!(
        "SELECT l.id, l.output, NOT ",
        open_to_all!(),
        " OR coalesce(",
        proven!(),
        ", false)
         FROM leases l
         JOIN units u ON u.id = l.unit_id
         JOIN workers w ON w.id = l.worker_id
         LEFT JOIN clients c ON c.id = w.client_id
         WHERE l.unit_id = $1 AND l.completed_at IS NOT NULL AND l.verdict IS NULL
           AND NOT l.honeypot AND c.banned_at IS NULL
         ORDER BY l.completed_at, l.id"
    ))
    .bind(unit_id)
    .fetch_all(&mut *tx)
    .await?;
    let quorum = quorum as usize;

    if results.len() >= quorum {
        // The largest group of mutually agreeing results; the earliest wins ties.
        let groups: Vec<Vec<usize>> = (0..results.len())
            .map(|i| {
                (0..results.len())
                    .filter(|&j| {
                        template
                            .template
                            .agree(&unit_params, &results[i].1.0, &results[j].1.0)
                    })
                    .collect()
            })
            .collect();
        let best = (0..groups.len())
            .max_by_key(|&i| (groups[i].len(), std::cmp::Reverse(i)))
            .expect("at least one result");
        if groups[best].len() >= quorum {
            let verdicts: Vec<(Uuid, &str)> = results
                .iter()
                .enumerate()
                .map(|(i, (id, _, _))| {
                    (
                        *id,
                        if groups[best].contains(&i) {
                            "agreed"
                        } else {
                            "disagreed"
                        },
                    )
                })
                .collect();
            let agreed = verdicts
                .iter()
                .any(|(id, v)| *id == lease_id && *v == "agreed");
            let bans = record_verdicts(&mut tx, &verdicts, cfg).await?;
            let accepted = results[best].1.0.clone();
            let decided = decide(
                &mut tx,
                template,
                job_id,
                unit_id,
                unit_params,
                accepted,
                agreed,
                bans,
            )
            .await?;
            tx.commit().await?;
            return Ok(decided);
        }
        let counted = results.iter().filter(|r| r.2).count();
        if counted >= quorum + cfg.max_extra_results as usize || results.len() >= STRANGERS_RESULTS
        {
            let error = format!(
                "results for unit {seq} never agreed ({} results)",
                results.len()
            );
            let job = fail_job(&mut tx, job_id, &error).await?;
            tx.commit().await?;
            return Ok(Completion::Unresolved { job });
        }
        // No agreement yet: ask one more client.
        let target = results.len() as i32 + 1;
        sqlx::query("UPDATE units SET target = $2 WHERE id = $1")
            .bind(unit_id)
            .bind(target)
            .execute(&mut *tx)
            .await?;
        update_assignment(&mut tx, unit_id, target).await?;
        tx.commit().await?;
        return Ok(Completion::Disputed {
            bans: Bans::default(),
        });
    }

    update_assignment(&mut tx, unit_id, target).await?;
    tx.commit().await?;
    Ok(Completion::Recorded)
}

/// Marks an undecided unit `leased` when enough copies are out to reach `target`
/// results, and `pending` (claimable) otherwise.
async fn update_assignment(
    tx: &mut Transaction<'_, Postgres>,
    unit_id: Uuid,
    target: i32,
) -> sqlx::Result<()> {
    let (active, results) = unit_copies(tx, unit_id).await?;
    let status = if active + results >= i64::from(target) {
        "leased"
    } else {
        "pending"
    };
    sqlx::query("UPDATE units SET status = $2 WHERE id = $1 AND status IN ('pending', 'leased')")
        .bind(unit_id)
        .bind(status)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The first result of a unit that no other device has checked.
#[derive(FromRow)]
struct WaitingResult {
    unit_id: Uuid,
    unit_params: Kept,
    lease_id: Uuid,
    worker_id: Uuid,
    output: Kept,
    template: String,
}

/// An owner accepts, for every unit of `job_id` that holds a result and waits for a second
/// device to check it, that result as it stands (spec 0018). Each unit is decided as a
/// trusted client's solo unit is: the lease's verdict is `trusted`, which does not count
/// towards anyone's reputation. Units without any result are left alone. Returns, for each
/// unit decided, the worker whose result was taken and the completion to announce.
pub async fn accept_unchecked(
    db: &PgPool,
    job_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Vec<(Uuid, Completion)>> {
    let mut decided = Vec::new();
    loop {
        let mut tx = db.begin().await?;
        let waiting: Option<WaitingResult> = sqlx::query_as(
            "SELECT u.id AS unit_id, u.params AS unit_params, l.id AS lease_id, l.worker_id,
                    l.output, j.template
             FROM units u
             JOIN jobs j ON j.id = u.job_id
             JOIN LATERAL (
                 SELECT l.id, l.worker_id, l.output FROM leases l
                 JOIN workers w ON w.id = l.worker_id
                 LEFT JOIN clients c ON c.id = w.client_id
                 WHERE l.unit_id = u.id AND l.completed_at IS NOT NULL
                   AND l.verdict IS NULL AND NOT l.honeypot AND c.banned_at IS NULL
                 ORDER BY l.completed_at, l.id
                 LIMIT 1
             ) l ON true
             WHERE u.job_id = $1 AND u.status IN ('pending', 'leased')
               AND j.status IN ('queued', 'running')
             LIMIT 1
             FOR UPDATE OF u",
        )
        .bind(job_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(WaitingResult {
            unit_id,
            unit_params: Kept(unit_params),
            lease_id,
            worker_id,
            output: Kept(output),
            template: template_id,
        }) = waiting
        else {
            return Ok(decided);
        };
        let Some(template) = templates::get(&template_id) else {
            return Ok(decided);
        };
        let bans = record_verdicts(&mut tx, &[(lease_id, "trusted")], cfg).await?;
        let completion = decide(
            &mut tx,
            template,
            job_id,
            unit_id,
            unit_params,
            output,
            true,
            bans,
        )
        .await?;
        tx.commit().await?;
        decided.push((worker_id, completion));
    }
}

/// Accepts `output` for the unit and counts it towards the job; the completion that
/// counts the last unit aggregates the job.
#[allow(clippy::too_many_arguments)]
async fn decide(
    tx: &mut Transaction<'_, Postgres>,
    template: &templates::Registered,
    job_id: Uuid,
    unit_id: Uuid,
    unit_params: Value,
    output: Value,
    agreed: bool,
    bans: Bans,
) -> sqlx::Result<Completion> {
    let (units_done, units_total, Kept(job_params), network_id): (i32, i32, Kept, Uuid) =
        sqlx::query_as(
            "UPDATE jobs SET units_done = units_done + 1 WHERE id = $1
             RETURNING units_done, units_total, params, network_id",
        )
        .bind(job_id)
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("UPDATE units SET status = 'done', output = $2 WHERE id = $1")
        .bind(unit_id)
        .bind(Json(seal::json(network_id, &output)))
        .execute(&mut **tx)
        .await?;

    let mut job_created = None;
    let job_finished = if units_done == units_total {
        load_template_blob(tx, template.template, &job_params).await?;
        let outputs: Vec<Kept> =
            sqlx::query_scalar("SELECT output FROM units WHERE job_id = $1 ORDER BY seq")
                .bind(job_id)
                .fetch_all(&mut **tx)
                .await?;
        let outputs: Vec<Value> = outputs.into_iter().map(|j| j.0).collect();
        let (status, mut result, error) = match template.template.aggregate(&job_params, &outputs) {
            Ok(result) => ("done", Some(result), None),
            Err(e) => {
                tracing::error!(%job_id, error = %e, "aggregation failed");
                ("failed", None, Some(format!("aggregation failed: {e}")))
            }
        };
        if let Some(result) = &mut result {
            job_created = follow_up(tx, template, job_id, &job_params, result).await?;
        }
        let row: JobRow = sqlx::query_as(concat!(
            "UPDATE jobs SET status = $2, result = $3, error = $4, finished_at = now()
             WHERE id = $1 RETURNING ",
            job_columns!(),
            ""
        ))
        .bind(job_id)
        .bind(status)
        .bind(result.as_ref().map(|r| Json(seal::json(network_id, r))))
        .bind(error)
        .fetch_one(&mut **tx)
        .await?;
        Some(row.into())
    } else {
        None
    };

    Ok(Completion::Decided {
        job_id,
        network_id,
        unit_id,
        unit_params,
        output,
        agreed,
        units_done: units_done as u32,
        units_total: units_total as u32,
        job_finished,
        job_created,
        bans,
    })
}

/// The follow-up of a finished job, created in the same network with the quorum the job
/// was given; its id goes into the job's result as `check_job`.
async fn follow_up(
    tx: &mut Transaction<'_, Postgres>,
    template: &templates::Registered,
    job_id: Uuid,
    job_params: &Value,
    result: &mut Value,
) -> sqlx::Result<Option<Box<JobSummary>>> {
    let Some((next, params)) = template.template.follow_up(job_params, result) else {
        return Ok(None);
    };
    let Some(next) = templates::get(next) else {
        tracing::error!(%job_id, template = next, "follow-up of an unknown template");
        return Ok(None);
    };
    let units = match next.template.split(&params) {
        Ok(units) => units,
        Err(e) => {
            tracing::error!(%job_id, error = %e, "the follow-up job is invalid");
            return Ok(None);
        }
    };
    let (network_id, owner_network_id, quorum): (Uuid, Option<Uuid>, Option<i32>) = sqlx::query_as(
        "SELECT network_id, owner_network_id, follow_up_quorum FROM jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&mut **tx)
    .await?;
    let stored = next.template.stored_params(&params);
    let job = insert_job(
        tx,
        NewJob {
            owner_network_id,
            ..NewJob::new(
                network_id,
                next,
                &stored,
                units,
                quorum.unwrap_or(1).max(1) as u32,
            )
        },
    )
    .await?;
    if let Some(r) = result.as_object_mut() {
        r.insert("check_job".into(), Value::String(job.id.to_string()));
    }
    tracing::info!(%job_id, follow_up = %job.id, template = next.template.id(), "follow-up job created");
    Ok(Some(Box::new(job.into())))
}

/// The error of a job its organiser stopped.
pub const CANCELLED: &str = "cancelled";

/// Stops a queued or running job: no more of its units are handed out, and results
/// still in flight are ignored. Returns the job as it now is, or `None` if there is no
/// such job; a finished job stays as it was.
pub async fn cancel_job(db: &PgPool, job_id: Uuid) -> sqlx::Result<Option<JobSummary>> {
    let cancelled = retrying(|| async {
        let mut tx = db.begin().await?;
        let cancelled = fail_job(&mut tx, job_id, CANCELLED).await?;
        tx.commit().await?;
        Ok(cancelled)
    })
    .await?;
    match cancelled {
        Some(job) => Ok(Some(job)),
        None => get_job(db, job_id).await,
    }
}

/// Fails a running job and stops handing out its units. The units come first, as when a
/// result is recorded: taking the job first would deadlock with a result on its way in.
async fn fail_job(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
    error: &str,
) -> sqlx::Result<Option<JobSummary>> {
    // Results still in flight become stale.
    sqlx::query(
        "UPDATE units SET status = 'failed'
         WHERE job_id = $1 AND status IN ('pending', 'leased')
           AND EXISTS (SELECT 1 FROM jobs WHERE id = $1 AND status IN ('queued', 'running'))",
    )
    .bind(job_id)
    .execute(&mut **tx)
    .await?;
    let job: Option<JobRow> = sqlx::query_as(concat!(
        "UPDATE jobs SET status = 'failed', error = $2, finished_at = now()
         WHERE id = $1 AND status IN ('queued', 'running')
         RETURNING ",
        job_columns!(),
        ""
    ))
    .bind(job_id)
    .bind(error)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(job.map(Into::into))
}

/// Stores verdicts on leases and updates their clients' reputation. Returns the bans
/// this caused.
async fn record_verdicts(
    tx: &mut Transaction<'_, Postgres>,
    verdicts: &[(Uuid, &str)],
    cfg: &Config,
) -> sqlx::Result<Bans> {
    let ids: Vec<Uuid> = verdicts.iter().map(|(id, _)| *id).collect();
    let values: Vec<String> = verdicts.iter().map(|(_, v)| (*v).to_owned()).collect();
    let per_client: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "WITH v AS (
             UPDATE leases l SET verdict = x.verdict
             FROM unnest($1::uuid[], $2::text[]) AS x(id, verdict)
             WHERE l.id = x.id
             RETURNING l.worker_id, x.verdict
         )
         SELECT w.client_id,
                count(*) FILTER (WHERE v.verdict IN ('agreed', 'honeypot_ok')),
                count(*) FILTER (WHERE v.verdict IN ('disagreed', 'honeypot_bad')),
                count(*) FILTER (WHERE v.verdict = 'honeypot_bad')
         FROM v JOIN workers w ON w.id = v.worker_id
         WHERE w.client_id IS NOT NULL
         GROUP BY w.client_id",
    )
    .bind(&ids)
    .bind(&values)
    .fetch_all(&mut **tx)
    .await?;
    let mut bans = Bans::default();
    for (client_id, correct, incorrect, honeypot_failures) in per_client {
        if correct > 0 || incorrect > 0 {
            let change = Standing {
                correct: correct as i32,
                incorrect: incorrect as i32,
                honeypot_failures: honeypot_failures as i32,
            };
            bans.extend(adjust_client(tx, client_id, change, cfg).await?);
        }
    }
    Ok(bans)
}

/// Changes to a client's record.
#[derive(Default)]
struct Standing {
    correct: i32,
    incorrect: i32,
    honeypot_failures: i32,
}

/// Adds to a client's counts of correct and incorrect results and bans it if it falls
/// below the bar. Returns the ban, if any, and what it reopened (see
/// [`reopen_after_ban`]).
async fn adjust_client(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    change: Standing,
    cfg: &Config,
) -> sqlx::Result<Bans> {
    let row: Option<(i32, i32, i32, bool)> = sqlx::query_as(
        "UPDATE clients SET correct = correct + $2, incorrect = incorrect + $3,
                            honeypot_failures = honeypot_failures + $4
         WHERE id = $1 RETURNING correct, incorrect, honeypot_failures, banned_at IS NOT NULL",
    )
    .bind(client_id)
    .bind(change.correct)
    .bind(change.incorrect)
    .bind(change.honeypot_failures)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((correct, incorrect, honeypot_failures, banned)) = row else {
        return Ok(Bans::default());
    };
    if banned || !cfg.should_ban(correct, incorrect, honeypot_failures) {
        return Ok(Bans::default());
    }
    sqlx::query("UPDATE clients SET banned_at = now() WHERE id = $1")
        .bind(client_id)
        .execute(&mut **tx)
        .await?;
    tracing::warn!(%client_id, correct, incorrect, honeypot_failures, "client banned");

    let (reopened_jobs, units_redone) = reopen_after_ban(tx, client_id, cfg).await?;
    Ok(Bans {
        clients: vec![Ban {
            client_id,
            wrong_results: incorrect as u32,
            units_redone,
        }],
        reopened_jobs,
    })
}

/// Undoes what a banned client's results decided in jobs running or done: every unit it
/// helped decide (alone, or by agreeing) that no longer has its job's quorum of agreeing
/// results from clients in good standing goes back to the queue, and a done job runs
/// again until they are decided anew. The other clients' verdicts on those units are
/// reversed, since they were measured against a result that may be wrong: their
/// results count again in the new decision, and answers to the unit as a known-answer
/// unit (which compared them with that result) no longer count for or against them.
/// This is what limits colluding cheaters: what they got accepted before being caught
/// is redone, also when the job had already finished.
///
/// The same goes for clients banned earlier: one that stays under the limits once those
/// verdicts are taken back was banned for contradicting a cheater, and may work again
/// (spec 0052).
async fn reopen_after_ban(
    tx: &mut Transaction<'_, Postgres>,
    client_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<(Vec<Uuid>, u32)> {
    let units: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT DISTINCT u.id, u.job_id, j.thinned_at IS NOT NULL FROM leases l
         JOIN workers w ON w.id = l.worker_id
         JOIN units u ON u.id = l.unit_id
         JOIN jobs j ON j.id = u.job_id
         WHERE w.client_id = $1 AND l.verdict IN ('agreed', 'trusted') AND NOT l.honeypot
           AND u.status = 'done' AND j.status IN ('running', 'done')
           AND (SELECT count(*) FROM leases l2
                JOIN workers w2 ON w2.id = l2.worker_id
                JOIN clients c2 ON c2.id = w2.client_id
                WHERE l2.unit_id = u.id AND l2.verdict IN ('agreed', 'trusted')
                  AND c2.banned_at IS NULL) < j.quorum",
    )
    .bind(client_id)
    .fetch_all(&mut **tx)
    .await?;
    if units.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let unit_ids: Vec<Uuid> = units.iter().map(|(u, ..)| *u).collect();

    // Reverse the other clients' verdicts on these units; their results count again,
    // and their answers to them as known-answer units count neither way. RETURNING
    // shows rows after the update, so the old verdicts are read first.
    let reversed: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "WITH old AS (
             SELECT l.id, w.client_id, l.verdict
             FROM leases l
             JOIN workers w ON w.id = l.worker_id
             JOIN clients c ON c.id = w.client_id
             WHERE l.unit_id = ANY($1) AND c.id <> $2
               AND l.verdict IN ('agreed', 'disagreed', 'honeypot_ok', 'honeypot_bad')
             FOR UPDATE OF l
         ), r AS (
             UPDATE leases SET verdict = NULL FROM old WHERE leases.id = old.id
             RETURNING old.client_id, old.verdict
         )
         SELECT client_id,
                count(*) FILTER (WHERE verdict IN ('agreed', 'honeypot_ok')),
                count(*) FILTER (WHERE verdict IN ('disagreed', 'honeypot_bad')),
                count(*) FILTER (WHERE verdict = 'honeypot_bad')
         FROM r GROUP BY client_id",
    )
    .bind(&unit_ids)
    .bind(client_id)
    .fetch_all(&mut **tx)
    .await?;
    for (client, correct, incorrect, honeypot_failures) in reversed {
        let (correct, incorrect, honeypot_failures, banned): (i32, i32, i32, bool) =
            sqlx::query_as(
                "UPDATE clients SET correct = correct - $2, incorrect = incorrect - $3,
                     honeypot_failures = honeypot_failures - $4
                 WHERE id = $1
                 RETURNING correct, incorrect, honeypot_failures, banned_at IS NOT NULL",
            )
            .bind(client)
            .bind(correct as i32)
            .bind(incorrect as i32)
            .bind(honeypot_failures as i32)
            .fetch_one(&mut **tx)
            .await?;
        if banned && !cfg.should_ban(correct, incorrect, honeypot_failures) {
            sqlx::query("UPDATE clients SET banned_at = NULL WHERE id = $1")
                .bind(client)
                .execute(&mut **tx)
                .await?;
            tracing::warn!(client_id = %client, because_of = %client_id, "ban lifted");
        }
    }

    // A job whose other parts are deleted (spec 0039) cannot be put together again: its
    // result stays, and the parts kept as known answers go, since they may be wrong.
    let (gone, units): (Vec<_>, Vec<_>) = units.into_iter().partition(|(.., thinned)| *thinned);
    if !gone.is_empty() {
        sqlx::query("DELETE FROM units WHERE id = ANY($1)")
            .bind(gone.iter().map(|(u, ..)| *u).collect::<Vec<_>>())
            .execute(&mut **tx)
            .await?;
    }
    let unit_ids: Vec<Uuid> = units.iter().map(|(u, ..)| *u).collect();

    // Back to the queue. The results that count again plus one more are needed, so the
    // next result triggers a fresh decision over all of them.
    sqlx::query(
        "UPDATE units u SET status = 'pending', output = NULL,
             target = GREATEST((SELECT quorum FROM jobs WHERE id = u.job_id), 1 + (
                 SELECT count(*) FROM leases l
                 JOIN workers w ON w.id = l.worker_id
                 JOIN clients c ON c.id = w.client_id
                 WHERE l.unit_id = u.id AND l.completed_at IS NOT NULL AND l.verdict IS NULL
                   AND NOT l.honeypot AND c.banned_at IS NULL))
         WHERE u.id = ANY($1)",
    )
    .bind(&unit_ids)
    .execute(&mut **tx)
    .await?;

    let mut per_job: std::collections::BTreeMap<Uuid, i32> = Default::default();
    for (_, job_id, _) in &units {
        *per_job.entry(*job_id).or_default() += 1;
    }
    // A done job runs again; its result is aggregated anew once the units are decided.
    for (job_id, n) in &per_job {
        sqlx::query(
            "UPDATE jobs SET units_done = units_done - $2,
                 status = CASE WHEN status = 'done' THEN 'running' ELSE status END,
                 result = CASE WHEN status = 'done' THEN NULL ELSE result END,
                 finished_at = CASE WHEN status = 'done' THEN NULL ELSE finished_at END
             WHERE id = $1",
        )
        .bind(job_id)
        .bind(n)
        .execute(&mut **tx)
        .await?;
    }
    Ok((per_job.into_keys().collect(), units.len() as u32))
}

/// Why a lease ended without a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseReason {
    /// The worker's connection ended.
    Disconnected,
    /// The worker reported that it could not compute the unit.
    Failed,
    /// The worker's output did not pass the template's validation.
    Invalid,
    /// No heartbeat in time, or the lease reached its maximum lifetime.
    Expired,
    /// The worker cannot compute the unit's job correctly (spec 0017).
    Unfit,
    /// Nobody needs the copy any more: its unit was decided or its job ended (spec 0029).
    Cancelled,
}

impl ReleaseReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Failed => "failed",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
            Self::Unfit => "unfit",
            Self::Cancelled => "cancelled",
        }
    }
}

/// The effect of releasing leases.
#[derive(Debug, Default)]
pub struct Released {
    /// Leases released.
    pub leases: u64,
    /// Jobs that failed because one of the released units ran out of releases.
    pub failed_jobs: Vec<JobSummary>,
}

/// Releases one lease held by `worker_id` (the worker reported failure).
pub async fn release_lease(
    db: &PgPool,
    worker_id: Uuid,
    lease_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let owned: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases WHERE id = $1 AND worker_id = $2
           AND completed_at IS NULL AND released_at IS NULL FOR UPDATE",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &owned, ReleaseReason::Failed, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Releases a lease whose worker cannot compute the unit's job correctly: its answer to
/// the model's known question was wrong (spec 0017). The unit goes back to the queue
/// without being charged a try, since the device, not the unit, is at fault, and the
/// worker is given none of the job's units again.
pub async fn release_unfit(db: &PgPool, worker_id: Uuid, lease_id: Uuid) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let lease: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE leases l SET released_at = now(), release_reason = 'unfit'
         FROM units u
         WHERE l.id = $1 AND l.worker_id = $2 AND u.id = l.unit_id
           AND l.completed_at IS NULL AND l.released_at IS NULL
         RETURNING l.unit_id, u.job_id, l.honeypot",
    )
    .bind(lease_id)
    .bind(worker_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((unit_id, job_id, honeypot)) = lease else {
        return Ok(Released::default());
    };
    if !honeypot {
        sqlx::query("UPDATE units SET status = 'pending' WHERE id = $1 AND status = 'leased'")
            .bind(unit_id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE workers SET unfit_jobs = array_append(unfit_jobs, $2)
         WHERE id = $1 AND NOT $2 = ANY(unfit_jobs)",
    )
    .bind(worker_id)
    .bind(job_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Released {
        leases: 1,
        failed_jobs: Vec::new(),
    })
}

/// Open copies (lease, worker) of `unit_id` other than known-answer copies: once the
/// unit is decided, nobody needs them (spec 0029).
pub async fn open_copies_of_unit(db: &PgPool, unit_id: Uuid) -> sqlx::Result<Vec<(Uuid, Uuid)>> {
    sqlx::query_as(
        "SELECT id, worker_id FROM leases
         WHERE unit_id = $1 AND NOT honeypot AND completed_at IS NULL AND released_at IS NULL",
    )
    .bind(unit_id)
    .fetch_all(db)
    .await
}

/// Open copies (lease, worker) of the units of `job_id`, other than known-answer copies:
/// once the job has ended, nobody needs them (spec 0029).
pub async fn open_copies_of_job(db: &PgPool, job_id: Uuid) -> sqlx::Result<Vec<(Uuid, Uuid)>> {
    sqlx::query_as(
        "SELECT l.id, l.worker_id FROM leases l JOIN units u ON u.id = l.unit_id
         WHERE u.job_id = $1 AND NOT l.honeypot
           AND l.completed_at IS NULL AND l.released_at IS NULL",
    )
    .bind(job_id)
    .fetch_all(db)
    .await
}

/// Releases a copy held by `worker_id` that nobody needs any more (spec 0029): only while
/// its unit is still decided or failed, never one that a ban has reopened since. The unit
/// is charged no try and the worker no standing. Returns whether it was released.
pub async fn cancel_lease(db: &PgPool, worker_id: Uuid, lease_id: Uuid) -> sqlx::Result<bool> {
    let done = sqlx::query(
        "UPDATE leases l SET released_at = now(), release_reason = 'cancelled'
         FROM units u
         WHERE l.id = $1 AND l.worker_id = $2 AND u.id = l.unit_id AND NOT l.honeypot
           AND l.completed_at IS NULL AND l.released_at IS NULL
           AND u.status IN ('done', 'failed')",
    )
    .bind(lease_id)
    .bind(worker_id)
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Releases every active lease of a worker (it disconnected).
pub async fn release_worker_leases(
    db: &PgPool,
    worker_id: Uuid,
    cfg: &Config,
) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases WHERE worker_id = $1
           AND completed_at IS NULL AND released_at IS NULL FOR UPDATE",
    )
    .bind(worker_id)
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &ids, ReleaseReason::Disconnected, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Returns every expired lease's unit to the queue: the worker stopped sending
/// heartbeats, the lease outlived `max_lease_duration`, or its coordinator went away.
/// `SKIP LOCKED` lets several coordinators reap concurrently without blocking.
pub async fn reap_expired(db: &PgPool, cfg: &Config) -> sqlx::Result<Released> {
    let mut tx = db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leases
         WHERE completed_at IS NULL AND released_at IS NULL AND expires_at < now()
         FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    let released = release_leases(&mut tx, &ids, ReleaseReason::Expired, cfg).await?;
    tx.commit().await?;
    Ok(released)
}

/// Marks leases released and returns their units to the queue, unless another lease
/// already completed them. A unit released `max_releases` times fails instead, and so
/// does its job: one missing unit makes an exact result impossible. It is not given up
/// while a connected device that could compute it has not tried, for up to
/// `give_up_after` since it was first given back. In the public network the devices that
/// gave it back must be proven ones, or a day must have passed.
async fn release_leases(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
    reason: ReleaseReason,
    cfg: &Config,
) -> sqlx::Result<Released> {
    if ids.is_empty() {
        return Ok(Released::default());
    }
    let released: Vec<(Uuid, bool)> = sqlx::query_as(
        "UPDATE leases SET released_at = now(), release_reason = $2
         WHERE id = ANY($1) RETURNING unit_id, honeypot",
    )
    .bind(ids)
    .bind(reason.as_str())
    .fetch_all(&mut **tx)
    .await?;
    // A honeypot's unit was decided long ago; losing the copy costs it nothing.
    let units: Vec<Uuid> = released
        .iter()
        .filter(|(_, honeypot)| !honeypot)
        .map(|(unit, _)| *unit)
        .collect();
    let returned: Vec<(Uuid, i32, i32, bool)> = sqlx::query_as(concat!(
        "UPDATE units u
         SET releases = u.releases + 1,
             status = CASE WHEN u.releases + 1 >= $2 AND (
                     (SELECT min(fl.released_at) FROM leases fl WHERE fl.unit_id = u.id)
                         < now() - make_interval(secs => $3)
                     OR NOT ",
        untried_device!(),
        ") AND (NOT ",
        open_to_all!(),
        " OR (SELECT min(fl.released_at) FROM leases fl WHERE fl.unit_id = u.id)
                         < now() - make_interval(hours => $4)
                     OR $2 <= (SELECT count(*) FROM leases pl
                               JOIN workers pw ON pw.id = pl.worker_id
                               JOIN clients c ON c.id = pw.client_id
                               WHERE pl.unit_id = u.id AND pl.released_at IS NOT NULL
                                 AND pl.release_reason <> 'cancelled' AND ",
        proven!(),
        ")) THEN 'failed' ELSE 'pending' END
         FROM jobs j
         WHERE u.id = ANY($1) AND u.status IN ('pending', 'leased') AND j.id = u.job_id
         RETURNING u.job_id, u.seq, u.releases, u.status = 'failed'"
    ))
    .bind(&units)
    .bind(cfg.max_releases as i32)
    .bind(cfg.give_up_after.as_secs_f64())
    .bind(STRANGERS_GIVE_UP_HOURS)
    .fetch_all(&mut **tx)
    .await?;
    let exhausted = returned
        .into_iter()
        .filter(|(_, _, _, failed)| *failed)
        .map(|(job_id, seq, releases, _)| (job_id, seq, releases));

    let mut failed_jobs = Vec::new();
    for (job_id, seq, releases) in exhausted {
        let error = format!(
            "unit {seq} was given out {releases} times without a result (last: {})",
            reason.as_str()
        );
        // Nothing else of the job is handed out; results still in flight are stale.
        failed_jobs.extend(fail_job(tx, job_id, &error).await?);
    }
    Ok(Released {
        leases: released.len() as u64,
        failed_jobs,
    })
}

/// Extends the given leases if they are still active and owned by the worker, but
/// never beyond `max_lease_duration` after they were issued.
pub async fn heartbeat(
    db: &PgPool,
    worker_id: Uuid,
    lease_ids: &[Uuid],
    cfg: &Config,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE workers SET last_seen_at = now() WHERE id = $1")
        .bind(worker_id)
        .execute(db)
        .await?;
    if !lease_ids.is_empty() {
        sqlx::query(
            "UPDATE leases SET expires_at = LEAST(now() + $3, issued_at + $4)
             WHERE id = ANY($1) AND worker_id = $2
               AND completed_at IS NULL AND released_at IS NULL",
        )
        .bind(lease_ids)
        .bind(worker_id)
        .bind(cfg.lease_ttl)
        .bind(cfg.max_lease_duration)
        .execute(db)
        .await?;
    }
    Ok(())
}

/// Each device's copy of a unit's result is needed only while the unit is decided; once
/// its job has finished, only the accepted result in `units` is read (renders, the verify
/// page). Clears the copies of jobs finished more than `older_than` ago, a few thousand
/// leases at a time so no transaction grows large. Returns how many were cleared.
pub async fn compact_finished(db: &PgPool, older_than: std::time::Duration) -> sqlx::Result<u64> {
    let mut cleared = 0;
    loop {
        let n = sqlx::query(
            "UPDATE leases SET output = NULL WHERE id IN (
                 SELECT l.id FROM leases l
                 JOIN units u ON u.id = l.unit_id
                 JOIN jobs j ON j.id = u.job_id
                 WHERE l.output IS NOT NULL AND j.status IN ('done', 'failed')
                   AND j.finished_at < now() - make_interval(secs => $1)
                 LIMIT 5000)",
        )
        .bind(older_than.as_secs_f64())
        .execute(db)
        .await?
        .rows_affected();
        cleared += n;
        if n < 5000 {
            return Ok(cleared);
        }
    }
}
