//! A transcript as people corrected it (spec 0060): the pieces they changed, each with a
//! version, so nobody saves over what a colleague wrote meanwhile. What the computers heard
//! stays in the job.

use crate::{
    api::AppError,
    auth,
    db::unix_ms,
    networks::job_in,
    seal::{self, KeptText},
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method},
};
use protocol::{
    SaveTranscriptEdits, TranscriptEdit,
    api::Role,
    templates::asr::{ID, JobParams},
};
use sqlx::{FromRow, PgExecutor};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use uuid::Uuid;

/// Half a minute of speech is far below it.
const MAX_PIECE: usize = 5000;

#[derive(FromRow)]
struct EditRow {
    piece: i32,
    text: KeptText,
    version: i32,
    updated_at: OffsetDateTime,
    updated_by: Option<String>,
}

async fn edits_of(db: impl PgExecutor<'_>, job_id: Uuid) -> sqlx::Result<Vec<TranscriptEdit>> {
    let rows: Vec<EditRow> = sqlx::query_as(
        "SELECT e.piece, e.text, e.version, e.updated_at, a.name AS updated_by
         FROM transcript_edits e LEFT JOIN accounts a ON a.id = e.updated_by
         WHERE e.job_id = $1 ORDER BY e.piece",
    )
    .bind(job_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| TranscriptEdit {
            piece: r.piece as u32,
            text: r.text.0,
            version: r.version as u32,
            updated_at: unix_ms(r.updated_at),
            updated_by: r.updated_by,
        })
        .collect())
}

/// How many pieces the network's speech job has; refused for any other kind of job.
async fn pieces(state: &AppState, network_id: Uuid, job_id: Uuid) -> Result<usize, AppError> {
    let job = job_in(state, network_id, job_id).await?;
    if job.template != ID {
        return Err(AppError::BadRequest("the job is not a transcript".into()));
    }
    serde_json::from_value::<JobParams>(job.params)
        .map(|p| p.chunks.len())
        .map_err(|e| AppError::BadRequest(format!("the job's recording cannot be read: {e}")))
}

/// `GET /api/networks/{id}/jobs/{job}/transcript` (members): the corrected pieces.
#[utoipa::path(
    operation_id = "transcript_get",
    get,
    path = "/api/networks/{id}/jobs/{job}/transcript",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    responses((status = 200, description = "The pieces people corrected, in order", body = Vec<protocol::TranscriptEdit>), (status = 400, description = "Not a speech job", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn get(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<TranscriptEdit>>, AppError> {
    auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    pieces(&state, id, job_id).await?;
    Ok(Json(edits_of(&state.db, job_id).await?))
}

/// `PUT /api/networks/{id}/jobs/{job}/transcript` (admins): corrects some pieces, all of
/// them or none; 409 when someone changed one of them since.
#[utoipa::path(
    operation_id = "transcript_save",
    put,
    path = "/api/networks/{id}/jobs/{job}/transcript",
    tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("job" = uuid::Uuid, Path, description = "Job")),
    request_body = protocol::SaveTranscriptEdits,
    responses((status = 200, description = "Saved: every corrected piece, in order", body = Vec<protocol::TranscriptEdit>), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError), (status = 409, description = "A piece was changed since", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn save(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, job_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SaveTranscriptEdits>,
) -> Result<Json<Vec<TranscriptEdit>>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    let pieces = pieces(&state, id, job_id).await?;
    let mut seen = BTreeSet::new();
    for change in &body.pieces {
        if change.piece as usize >= pieces || !seen.insert(change.piece) {
            return Err(AppError::BadRequest(format!(
                "piece {} is not in the recording, or is there twice",
                change.piece
            )));
        }
        if change
            .text
            .as_ref()
            .is_some_and(|t| t.chars().count() > MAX_PIECE || t.contains('\0'))
        {
            return Err(AppError::BadRequest(format!(
                "a piece's text of at most {MAX_PIECE} characters"
            )));
        }
    }
    let editor = access.account.as_ref().map(|a| a.id);
    let mut tx = state.db.begin().await?;
    // In the pieces' order, so that two saves at once cannot wait for each other.
    let mut changes: Vec<_> = body.pieces.iter().collect();
    changes.sort_by_key(|c| c.piece);
    for change in changes {
        let piece = change.piece as i32;
        let version = change.version.map(|v| i32::try_from(v).unwrap_or(i32::MAX));
        let saved = match (&change.text, version) {
            (Some(text), None) => sqlx::query(
                "INSERT INTO transcript_edits (job_id, piece, text, updated_by)
                 VALUES ($1, $2, $3, $4) ON CONFLICT (job_id, piece) DO NOTHING",
            )
            .bind(job_id)
            .bind(piece)
            .bind(seal::text(text))
            .bind(editor)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            (Some(text), Some(version)) => sqlx::query(
                "UPDATE transcript_edits
                 SET text = $4, version = version + 1, updated_at = now(), updated_by = $5
                 WHERE job_id = $1 AND piece = $2 AND version = $3",
            )
            .bind(job_id)
            .bind(piece)
            .bind(version)
            .bind(seal::text(text))
            .bind(editor)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            // Back to what the computers heard.
            (None, Some(version)) => sqlx::query(
                "DELETE FROM transcript_edits WHERE job_id = $1 AND piece = $2 AND version = $3",
            )
            .bind(job_id)
            .bind(piece)
            .bind(version)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            (None, None) => 1,
        };
        if saved == 0 {
            return Err(AppError::Conflict(
                "someone else changed this part of the transcript meanwhile".into(),
            ));
        }
    }
    let edits = edits_of(&mut *tx, job_id).await?;
    tx.commit().await?;
    tracing::info!(%job_id, network_id = %id, pieces = body.pieces.len(), "transcript corrected");
    Ok(Json(edits))
}
