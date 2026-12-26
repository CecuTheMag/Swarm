//! Recordings for speech to text (spec 0036): a piece of sound is uploaded before its job,
//! stored by hash, given to the devices that transcribe it and deleted once the job ends.
//! Private networks only: pupils' voices do not go to strangers' devices.

use crate::{
    api::AppError,
    auth::{self, PUBLIC_NETWORK},
    state::AppState,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
};
use protocol::{
    api::Role,
    templates::asr::{Chunk, JobParams, MAX_CHUNK_BYTES, SAMPLE_RATE},
};
use serde::Serialize;
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

/// A piece whose job never came is kept this long.
pub const UNUSED_FOR: Duration = Duration::from_secs(3600);

#[derive(Serialize, utoipa::ToSchema)]
pub struct Uploaded {
    pub sha256: String,
    pub ms: u32,
}

/// `POST /api/networks/{id}/recordings`: one piece of a recording.
#[utoipa::path(
    operation_id = "recordings_upload",
    post,
    path = "/api/networks/{id}/recordings",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "At most 30 s of sound: 16 kHz mono, one G.711 μ-law byte a sample"),
    responses((status = 201, description = "Stored until its job ends, or for an hour without one", body = Uploaded), (status = 400, description = "Empty or longer than 30 s", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, the public network, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn upload(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    sound: Bytes,
) -> Result<(StatusCode, Json<Uploaded>), AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    if id == PUBLIC_NETWORK {
        return Err(AppError::Forbidden);
    }
    if sound.is_empty() || sound.len() > MAX_CHUNK_BYTES {
        return Err(AppError::BadRequest(format!(
            "a piece is 1 to {MAX_CHUNK_BYTES} bytes"
        )));
    }
    let sha256 = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&sound));
    let mut tx = state.db.begin().await?;
    let new =
        sqlx::query("INSERT INTO blobs (sha256, bytes) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(&sha256)
            .bind(&sound[..])
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
    // Blobs are shared by hash between networks: bytes some job keeps for good (a
    // school, a database) must not become a recording, or they would be deleted as one.
    let recording: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM recordings WHERE sha256 = $1)")
            .bind(&sha256)
            .fetch_one(&mut *tx)
            .await?;
    if !new && !recording {
        return Err(AppError::BadRequest("this is not a piece of sound".into()));
    }
    sqlx::query(
        "INSERT INTO recordings (sha256, network_id) VALUES ($1, $2)
         ON CONFLICT (sha256, network_id) DO UPDATE SET uploaded_at = now()",
    )
    .bind(&sha256)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let ms = sound.len() as u32 / (SAMPLE_RATE / 1000);
    Ok((StatusCode::CREATED, Json(Uploaded { sha256, ms })))
}

/// Whether a speech job may start: in a private network, with every piece uploaded to it.
pub async fn check_job(
    db: &PgPool,
    network_id: Uuid,
    params: &serde_json::Value,
) -> Result<(), AppError> {
    if network_id == PUBLIC_NETWORK {
        return Err(AppError::BadRequest(
            "speech is transcribed only in private networks: on the public one, voices would reach strangers' devices".into(),
        ));
    }
    let p: JobParams = serde_json::from_value(params.clone())
        .map_err(|e| AppError::BadRequest(format!("invalid params: {e}")))?;
    let wanted: std::collections::BTreeSet<String> =
        p.chunks.into_iter().map(|c: Chunk| c.sha256).collect();
    let wanted: Vec<String> = wanted.into_iter().collect();
    // The pieces are fresh again, so none is deleted between this and the job's start.
    let found = sqlx::query(
        "UPDATE recordings SET uploaded_at = now() WHERE network_id = $1 AND sha256 = ANY($2)",
    )
    .bind(network_id)
    .bind(&wanted)
    .execute(db)
    .await?
    .rows_affected();
    if found != wanted.len() as u64 {
        return Err(AppError::BadRequest(
            "a piece of the recording was not uploaded, or was deleted since".into(),
        ));
    }
    Ok(())
}

/// Whether a blob is a piece of a recording: its sound is never cached on its way.
pub async fn is_recording(db: &PgPool, sha256: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM recordings WHERE sha256 = $1)")
        .bind(sha256)
        .fetch_one(db)
        .await
}

/// Deletes the sound of recordings no job needs: their jobs have ended, or an hour went
/// by without one, or their network was deleted. A piece some queued or running job names
/// is kept. Returns how many.
pub async fn delete_unneeded(db: &PgPool, unused_for: Duration) -> sqlx::Result<u64> {
    let gone = sqlx::query(
        "DELETE FROM blobs b USING recordings r
         WHERE b.sha256 = r.sha256
           AND NOT EXISTS (
               SELECT 1 FROM jobs j WHERE j.template = 'asr'
                 AND j.status IN ('queued', 'running')
                 AND j.params->'chunks' @> jsonb_build_array(jsonb_build_object('sha256', b.sha256)))
           AND NOT EXISTS (
               SELECT 1 FROM recordings o WHERE o.sha256 = b.sha256
                 AND o.uploaded_at > now() - make_interval(secs => $1)
                 AND EXISTS (SELECT 1 FROM networks n WHERE n.id = o.network_id)
                 AND NOT EXISTS (
                     SELECT 1 FROM jobs j WHERE j.template = 'asr' AND j.network_id = o.network_id
                       AND j.created_at >= o.uploaded_at
                       AND j.params->'chunks' @> jsonb_build_array(jsonb_build_object('sha256', o.sha256))))",
    )
    .bind(unused_for.as_secs_f64())
    .execute(db)
    .await?;
    Ok(gone.rows_affected())
}
