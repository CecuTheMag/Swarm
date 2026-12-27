//! The Windows installer for a computer room (spec 0051). One file for every network; the
//! name it is downloaded under says which one it joins. It comes with the agents' signed
//! updates (`SWARM_AGENT_UPDATES`), as the platform `windows-lab` of their manifest, whose
//! signature therefore covers its checksum.

use crate::{AppState, api::AppError};
use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use protocol::api::LabInstaller;
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};
use tower_http::services::ServeFile;

const PLATFORM: &str = "windows-lab";

#[derive(Deserialize)]
struct Manifest {
    version: String,
    platforms: BTreeMap<String, Vec<File>>,
}

#[derive(Deserialize)]
struct File {
    path: String,
    size: u64,
    sha256: String,
}

/// The installer in the updates' directory now, and where it is.
async fn installer(state: &AppState) -> Option<(LabInstaller, PathBuf)> {
    let dir = state.config.agent_updates.as_ref()?;
    let manifest = tokio::fs::read(dir.join("manifest.json")).await.ok()?;
    let mut manifest: Manifest = serde_json::from_slice(&manifest).ok()?;
    let file = manifest.platforms.remove(PLATFORM)?.into_iter().next()?;
    // A file of the directory itself, whatever the manifest says.
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    if file.path.starts_with('.') || !file.path.chars().all(plain) {
        return None;
    }
    let path = dir.join(&file.path);
    tokio::fs::try_exists(&path).await.ok()?.then_some((
        LabInstaller {
            version: manifest.version,
            size: file.size,
            sha256: file.sha256,
        },
        path,
    ))
}

/// `GET /api/lab-installer`: the installer's version, size and checksum.
#[utoipa::path(
    operation_id = "lab_installer",
    get,
    path = "/api/lab-installer",
    tag = "devices",
    responses((status = 200, description = "The Windows installer for shared computers", body = LabInstaller), (status = 404, description = "This coordinator offers none", body = protocol::ApiError)),
    security(())
)]
pub async fn info(State(state): State<AppState>) -> Result<Json<LabInstaller>, AppError> {
    let (info, _) = installer(&state).await.ok_or(AppError::NotFound)?;
    Ok(Json(info))
}

/// `GET /api/lab-installer/Royak-<join code>.msi`: the same file for every code. Whether
/// the code is a network's is not said here; the installed computer finds out.
#[utoipa::path(
    operation_id = "lab_installer_file",
    get,
    path = "/api/lab-installer/{file}",
    tag = "devices",
    params(("file" = String, Path, description = "`Royak-<join code>.msi`")),
    responses((status = 200, description = "The installer", content_type = "application/x-msi"), (status = 404, description = "None, or not such a name", body = protocol::ApiError)),
    security(())
)]
pub async fn file(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Request,
) -> Result<Response, AppError> {
    // Only names made here reach the header.
    let name = protocol::code_in_file_name(&name)
        .map(protocol::installer_name)
        .filter(|made| *made == name)
        .ok_or(AppError::NotFound)?;
    let (_, path) = installer(&state).await.ok_or(AppError::NotFound)?;
    let mut response = ServeFile::new(path)
        .try_call(request)
        .await
        .map_err(|_| AppError::NotFound)?
        .into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-msi"),
    );
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(response)
}
