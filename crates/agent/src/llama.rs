//! llama-server as a runtime (spec 0025, phase 5): the llama.cpp build pinned in
//! `templates/code/catalog.json`, fetched once into the state folder when the agent is
//! given a model and no `llama-server` of its own. The archive is checked against its
//! pinned size and SHA-256 before anything is unpacked, and unpacked so that nothing
//! lands outside its folder.

use anyhow::{Context, bail, ensure};
use protocol::templates::code::{LlamaPlatform, LlamaServer};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The file in an installed build's folder that names its program; written last, so a
/// folder without it was never completed.
const MARKER: &str = ".program";

/// The pinned build, as the catalog has it.
pub fn pinned() -> LlamaServer {
    crate::model::catalog().llama_server
}

/// The pinned build's archive for this computer, if llama.cpp makes one.
pub fn for_this_computer(build: &LlamaServer) -> Option<&LlamaPlatform> {
    build.for_platform(std::env::consts::OS, std::env::consts::ARCH)
}

/// Where a build lives in the state folder.
pub fn dir(state: &Path, build: &LlamaServer) -> PathBuf {
    state
        .join("runtimes")
        .join(format!("llama-{}", build.build))
}

/// The pinned `llama-server` for this computer, fetched if it is not here yet: from the
/// coordinator of `ws_url` (`/runtimes/<archive>`), else from llama.cpp's release. None
/// when llama.cpp makes no build for this computer (an Intel Mac).
pub async fn prepare(
    state: &Path,
    ws_url: &str,
    ca_pem: Option<&[u8]>,
) -> anyhow::Result<Option<PathBuf>> {
    let build = pinned();
    let Some(platform) = for_this_computer(&build) else {
        return Ok(None);
    };
    let mut sources = Vec::new();
    if let Some(url) = coordinator_url(ws_url, &platform.archive) {
        sources.push(url);
    }
    sources.push(build.release_url(platform));
    install(&dir(state, &build), platform, &sources, &client(ca_pem)?)
        .await
        .map(Some)
}

/// The client that fetches what this program has the hash of: from the coordinator, or
/// from where the project publishes it. GitHub sends its downloads on to another host; the
/// coordinator never does, and one taken over could send this computer to look at an
/// address inside the owner's home (spec 0057).
///
/// A network's own authority (`ca_pem`) is trusted beside the public ones, not instead of
/// them as on the connection for work: its coordinator is signed by the one and GitHub by the
/// others, and the hash decides whatever comes.
pub(crate) fn client(ca_pem: Option<&[u8]>) -> anyhow::Result<reqwest::Client> {
    let policy = reqwest::redirect::Policy::custom(|next| {
        let ours = next.previous()[0].path().starts_with(RUNTIMES);
        if ours || next.url().scheme() != "https" || next.previous().len() > 5 {
            next.stop()
        } else {
            next.follow()
        }
    });
    let mut http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(900))
        .redirect(policy);
    if let Some(pem) = ca_pem {
        http = http.tls_certs_merge(reqwest::Certificate::from_pem_bundle(pem)?);
    }
    Ok(http.build()?)
}

const RUNTIMES: &str = "/runtimes/";

/// `/runtimes/<archive>` on the coordinator a worker URL names.
pub(crate) fn coordinator_url(ws_url: &str, archive: &str) -> Option<String> {
    let mut base = reqwest::Url::parse(ws_url).ok()?;
    let scheme = if base.scheme() == "wss" {
        "https"
    } else {
        "http"
    };
    base.set_scheme(scheme).ok()?;
    base.set_path(&format!("{RUNTIMES}{archive}"));
    base.set_query(None);
    Some(base.to_string())
}

/// The program of the build installed in `target`, fetching and unpacking it first if it
/// is not there: from the first of `sources` that gives the pinned bytes.
pub async fn install(
    target: &Path,
    platform: &LlamaPlatform,
    sources: &[String],
    http: &reqwest::Client,
) -> anyhow::Result<PathBuf> {
    install_program(target, platform, sources, http, "llama-server").await
}

/// As [`install`], for a pinned build whose program is `program` (sd-server, spec 0028).
pub async fn install_program(
    target: &Path,
    platform: &LlamaPlatform,
    sources: &[String],
    http: &reqwest::Client,
    program: &str,
) -> anyhow::Result<PathBuf> {
    if let Some(program) = installed(target) {
        return Ok(program);
    }
    let mut last = None;
    for url in sources {
        match fetch(http, url, platform).await {
            Ok(bytes) => {
                tracing::info!(%url, archive = %platform.archive, "fetched llama-server");
                let (target, archive) = (target.to_path_buf(), platform.archive.clone());
                let program = program.to_owned();
                return tokio::task::spawn_blocking(move || {
                    unpack_program(&bytes, &archive, &target, &program)
                })
                .await?;
            }
            Err(e) => last = Some(e.context(url.clone())),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("nowhere to fetch llama-server from")))
}

/// The program of a completed install in `target`, if there is one.
pub fn installed(target: &Path) -> Option<PathBuf> {
    let relative = std::fs::read_to_string(target.join(MARKER)).ok()?;
    let program = target.join(safe_relative(Path::new(relative.trim()))?);
    program.is_file().then_some(program)
}

/// The archive's bytes, if they are the pinned ones: never more than the pinned size is
/// read.
async fn fetch(
    http: &reqwest::Client,
    url: &str,
    platform: &LlamaPlatform,
) -> anyhow::Result<Vec<u8>> {
    let mut res = http.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        bytes.extend_from_slice(&chunk);
        ensure!(
            bytes.len() as u64 <= platform.size,
            "larger than the pinned {} bytes",
            platform.size
        );
    }
    ensure!(
        bytes.len() as u64 == platform.size,
        "{} bytes, not the pinned {}",
        bytes.len(),
        platform.size
    );
    let got = hex::encode(Sha256::digest(&bytes));
    ensure!(
        got == platform.sha256,
        "SHA-256 {got}, not the pinned {}",
        platform.sha256
    );
    Ok(bytes)
}

/// Unpacks `bytes` (`.tar.gz` or `.zip`, by `archive`'s name) into `target` and returns
/// its `llama-server`. The folder appears complete or not at all.
pub fn unpack(bytes: &[u8], archive: &str, target: &Path) -> anyhow::Result<PathBuf> {
    unpack_program(bytes, archive, target, "llama-server")
}

/// As [`unpack`], returning the archive's `program` (without `.exe`).
pub fn unpack_program(
    bytes: &[u8],
    archive: &str,
    target: &Path,
    program: &str,
) -> anyhow::Result<PathBuf> {
    let parent = target.parent().context("the build's folder has a parent")?;
    std::fs::create_dir_all(parent)?;
    let tmp = target.with_extension("new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let unpacked = if archive.ends_with(".tar.gz") {
        unpack_tar_gz(bytes, &tmp)
    } else if archive.ends_with(".zip") {
        unpack_zip(bytes, &tmp)
    } else {
        Err(anyhow::anyhow!("{archive}: neither .tar.gz nor .zip"))
    };
    let program = unpacked.and_then(|()| find_program(&tmp, program));
    let program = match program {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    let relative = program.strip_prefix(&tmp)?.to_path_buf();
    std::fs::write(tmp.join(MARKER), relative.to_string_lossy().as_bytes())?;
    let _ = std::fs::remove_dir_all(target);
    std::fs::rename(&tmp, target)?;
    Ok(target.join(relative))
}

/// `path` if it is relative and stays where it starts: only plain names (and `.`).
fn safe_relative(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Whether a link at `entry` (relative to the root) pointing to `link` stays inside the
/// root, worked out from the names alone.
fn link_stays_inside(entry: &Path, link: &Path) -> bool {
    let mut depth: Vec<&std::ffi::OsStr> = entry
        .parent()
        .map(|p| {
            p.components()
                .filter_map(|c| match c {
                    Component::Normal(n) => Some(n),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for c in link.components() {
        match c {
            Component::Normal(n) => depth.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth.pop().is_none() {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

fn unpack_tar_gz(bytes: &[u8], root: &Path) -> anyhow::Result<()> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let raw = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        if kind == tar::EntryType::XGlobalHeader {
            continue;
        }
        let Some(name) = safe_relative(&raw) else {
            bail!("the archive has an unsafe path: {}", raw.display());
        };
        let out = root.join(&name);
        if kind.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        if kind.is_symlink() {
            let link = entry
                .link_name()?
                .context("a link without a target")?
                .into_owned();
            ensure!(
                link_stays_inside(&name, &link),
                "the archive has a link out of its folder: {} -> {}",
                raw.display(),
                link.display()
            );
            symlink(&link, &out)?;
            continue;
        }
        ensure!(
            kind.is_file(),
            "the archive has an entry of a kind not allowed: {} ({kind:?})",
            raw.display()
        );
        let mode = entry.header().mode().unwrap_or(0o644);
        let mut file = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut file)?;
        set_mode(&out, mode)?;
    }
    Ok(())
}

fn unpack_zip(bytes: &[u8], root: &Path) -> anyhow::Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
        let Some(name) = entry.enclosed_name().and_then(|n| safe_relative(&n)) else {
            bail!("the archive has an unsafe path: {raw}");
        };
        ensure!(!entry.is_symlink(), "the archive has a link: {raw}");
        let out = root.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut data)?;
        std::fs::write(&out, data)?;
        set_mode(&out, entry.unix_mode().unwrap_or(0o644))?;
    }
    Ok(())
}

/// The `program` nearest the top of `root`.
fn find_program(root: &Path, program: &str) -> anyhow::Result<PathBuf> {
    let name = if cfg!(windows) {
        format!("{program}.exe")
    } else {
        program.to_owned()
    };
    let mut level = vec![root.to_path_buf()];
    while !level.is_empty() {
        let mut next = Vec::new();
        for dir in level {
            let mut entries: Vec<_> = std::fs::read_dir(&dir)?.collect::<Result<_, _>>()?;
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let kind = e.file_type()?;
                if kind.is_file() && e.file_name() == name.as_str() {
                    return Ok(e.path());
                }
                if kind.is_dir() {
                    next.push(e.path());
                }
            }
        }
        level = next;
    }
    bail!("the archive has no {name}")
}

#[cfg(unix)]
fn symlink(link: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(link, at)
}

#[cfg(not(unix))]
fn symlink(link: &Path, at: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other(format!(
        "links are not unpacked here: {} -> {}",
        at.display(),
        link.display()
    )))
}

/// Executable for everyone if the archive says so for anyone; otherwise readable.
#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coordinator cannot send this computer to an address of its choice; whoever else
    /// has the file may, and only over HTTPS.
    #[tokio::test]
    async fn the_coordinator_sends_nobody_on() {
        use axum::{Router, response::Redirect, routing::get};
        let visits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = visits.clone();
        let app = Router::new()
            .route(
                "/runtimes/a.zip",
                get(async || Redirect::temporary("/at-home")),
            )
            .route(
                "/agent/update/manifest.json",
                get(async || Redirect::temporary("/at-home")),
            )
            .route("/release", get(async || Redirect::temporary("/at-home")))
            .route(
                "/at-home",
                get(async move || {
                    seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    "a page"
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let ws = format!("ws://{addr}/ws/worker");
        let http = client(None).unwrap();
        for url in [
            coordinator_url(&ws, "a.zip").unwrap(),
            format!("http://{addr}/release"),
        ] {
            let status = http.get(url).send().await.unwrap().status();
            assert_eq!(status.as_u16(), 307);
        }
        let key = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        let updater = crate::update::Updater::new(&ws, None, &key.pk.to_base64()).unwrap();
        assert!(updater.check("0.1.0").await.is_err());
        assert_eq!(visits.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[test]
    fn the_pinned_build_names_five_platforms_by_hash() {
        let build = pinned();
        assert!(build.build.starts_with('b'));
        for (os, arch) in [
            ("macos", "aarch64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
            ("windows", "aarch64"),
        ] {
            let p = build.for_platform(os, arch).expect("a build for each");
            assert!(p.archive.contains(&build.build), "{}", p.archive);
            assert!(
                p.archive
                    .ends_with(if os == "windows" { ".zip" } else { ".tar.gz" })
            );
            assert_eq!(p.sha256.len(), 64);
            assert!(p.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(p.size > 1_000_000);
        }
        // llama.cpp builds no Intel Mac version.
        assert!(build.for_platform("macos", "x86_64").is_none());
        assert_eq!(
            build.release_url(&build.platforms[0]),
            format!(
                "https://github.com/ggml-org/llama.cpp/releases/download/{}/{}",
                build.build, build.platforms[0].archive
            )
        );
    }

    #[test]
    fn paths_and_links_may_not_leave_the_folder() {
        assert_eq!(
            safe_relative(Path::new("./a/b")),
            Some(PathBuf::from("a/b"))
        );
        for bad in ["../a", "a/../../b", "/etc/passwd", "", "."] {
            assert_eq!(safe_relative(Path::new(bad)), None, "{bad}");
        }
        let at = Path::new("build/bin/libllama.so");
        assert!(link_stays_inside(at, Path::new("libllama.so.0")));
        assert!(link_stays_inside(at, Path::new("../lib/x.so")));
        assert!(link_stays_inside(at, Path::new("../../top")));
        assert!(!link_stays_inside(at, Path::new("../../../out")));
        assert!(!link_stays_inside(at, Path::new("/usr/lib/x.so")));
    }

    #[test]
    fn coordinator_serves_the_archive_beside_the_python_runtime() {
        assert_eq!(
            coordinator_url("wss://swarm.example/ws/worker?x=1", "a.tar.gz").as_deref(),
            Some("https://swarm.example/runtimes/a.tar.gz")
        );
        assert_eq!(
            coordinator_url("ws://127.0.0.1:7700/ws/worker", "a.zip").as_deref(),
            Some("http://127.0.0.1:7700/runtimes/a.zip")
        );
    }
}
