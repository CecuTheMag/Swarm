//! The coding agent's sandbox on this computer (spec 0025): CPython for WASI, fetched
//! once into the state folder, checked against the pinned SHA-256
//! (`templates/pytest/runtime.json`), and loaded in the background. Until it is ready the
//! agent does not offer to run Python tests.

use anyhow::{Context, bail, ensure};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Most bytes the runtime's zip may have.
const ZIP_MAX: u64 = 64 << 20;

/// Where the runtime lives in the state folder.
pub fn dir(state: &Path) -> PathBuf {
    let r = sandbox::runtime();
    state
        .join("runtimes")
        .join(format!("python-{}", r.python.version))
}

/// CPython for WASI, once loaded.
pub type Ready = Arc<OnceLock<Arc<sandbox::Python>>>;

/// Fetches the runtime if this computer does not have it (from the coordinator of
/// `ws_url`, else from its pinned release), then loads it. The coordinator serves it at
/// `/runtimes/<zip>`.
pub async fn prepare(
    state: PathBuf,
    ws_url: String,
    ca_pem: Option<Vec<u8>>,
    ready: Ready,
) -> Result<(), String> {
    let result = async {
        let target = dir(&state);
        if !target.join("python.wasm").is_file() {
            let zip = download(&ws_url, ca_pem.as_deref()).await?;
            let target = target.clone();
            tokio::task::spawn_blocking(move || unpack(&zip, &target)).await??;
        }
        let compiled = state.join("runtimes").join("compiled");
        let python =
            tokio::task::spawn_blocking(move || sandbox::Python::load(&target, Some(&compiled)))
                .await??;
        let _ = ready.set(Arc::new(python));
        anyhow::Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            tracing::info!("the Python sandbox is ready (spec 0025)");
            Ok(())
        }
        Err(e) => {
            tracing::warn!("no Python sandbox on this computer: {e:#}");
            Err(format!("{e:#}"))
        }
    }
}

/// Self-healing's `python_refetch` (spec 0034): removes the runtime and its compiled
/// code, so that [`prepare`] fetches them again.
pub fn remove(state: &Path) -> std::io::Result<()> {
    for d in [dir(state), state.join("runtimes").join("compiled")] {
        match std::fs::remove_dir_all(&d) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

async fn download(ws_url: &str, ca_pem: Option<&[u8]>) -> anyhow::Result<Vec<u8>> {
    let r = sandbox::runtime();
    let mut from = Vec::new();
    if let Ok(mut base) = reqwest::Url::parse(ws_url) {
        let scheme = if base.scheme() == "wss" {
            "https"
        } else {
            "http"
        };
        if base.set_scheme(scheme).is_ok() {
            base.set_path(&format!("/runtimes/{}", r.python.zip));
            base.set_query(None);
            from.push(base.to_string());
        }
    }
    from.push(r.python.url.clone());
    let mut http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(600));
    if let Some(pem) = ca_pem {
        http = http.tls_certs_only(reqwest::Certificate::from_pem_bundle(pem)?);
    }
    let http = http.build()?;
    let mut last = None;
    for url in from {
        match fetch(&http, &url).await {
            Ok(bytes) => {
                let got = hex::encode(Sha256::digest(&bytes));
                if got == r.python.sha256 {
                    return Ok(bytes);
                }
                last = Some(anyhow::anyhow!("{url}: SHA-256 {got}, not the pinned one"));
            }
            Err(e) => last = Some(e.context(url)),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("nowhere to fetch the runtime from")))
}

async fn fetch(http: &reqwest::Client, url: &str) -> anyhow::Result<Vec<u8>> {
    let mut res = http.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        bytes.extend_from_slice(&chunk);
        ensure!(bytes.len() as u64 <= ZIP_MAX, "larger than {ZIP_MAX} bytes");
    }
    Ok(bytes)
}

/// Unpacks the runtime into `target`, entry by entry, refusing any path that would leave
/// it; the folder appears complete or not at all.
fn unpack(zip: &[u8], target: &Path) -> anyhow::Result<()> {
    let parent = target
        .parent()
        .context("the runtime's folder has a parent")?;
    std::fs::create_dir_all(parent)?;
    let tmp = target.with_extension("new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(name) = entry.enclosed_name() else {
            bail!(
                "the runtime's zip has an unsafe path: {}",
                String::from_utf8_lossy(entry.name_raw())
            );
        };
        let out = tmp.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        std::fs::write(&out, bytes)?;
    }
    ensure!(
        tmp.join("python.wasm").is_file(),
        "the runtime's zip has no python.wasm"
    );
    let _ = std::fs::remove_dir_all(target);
    std::fs::rename(&tmp, target)?;
    Ok(())
}

/// One `pytest` unit in the sandbox.
pub fn check(
    python: &sandbox::Python,
    params: &serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let task: protocol::templates::pytest::Task = serde_json::from_value(params.clone())?;
    Ok(serde_json::to_value(sandbox::check_task(python, &task)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_safely() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("swarm-unpack-{}", uuid::Uuid::new_v4()));
        let zip_of = |entries: &[(&str, &[u8])]| {
            let mut buf = std::io::Cursor::new(Vec::new());
            {
                let mut w = zip::ZipWriter::new(&mut buf);
                for (name, bytes) in entries {
                    w.start_file(*name, zip::write::SimpleFileOptions::default())
                        .unwrap();
                    w.write_all(bytes).unwrap();
                }
                w.finish().unwrap();
            }
            buf.into_inner()
        };
        let good = zip_of(&[("python.wasm", b"\0asm"), ("lib/python3.15/os.py", b"# os")]);
        unpack(&good, &dir.join("python-3.15.2")).unwrap();
        assert!(dir.join("python-3.15.2/lib/python3.15/os.py").is_file());
        let evil = zip_of(&[("python.wasm", b"\0asm"), ("../escaped.txt", b"x")]);
        assert!(unpack(&evil, &dir.join("python-evil")).is_err());
        assert!(!dir.join("escaped.txt").exists());
        let empty = zip_of(&[("readme", b"x")]);
        assert!(unpack(&empty, &dir.join("python-empty")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
