//! Jobs: creating them with their units, the files they read, and their lists.

use super::*;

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
pub(super) async fn insert_job(
    tx: &mut Transaction<'_, Postgres>,
    new: NewJob<'_>,
) -> sqlx::Result<JobRow> {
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
pub(super) async fn load_template_blob(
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
