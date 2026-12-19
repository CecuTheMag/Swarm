//! The pinned llama-server (spec 0025, phase 5): fetched once and checked, the coordinator
//! first, the release second; an archive that is not the pinned one, or that would put
//! anything outside its folder, is refused and leaves nothing behind.

use agent::llama;
use protocol::templates::code::LlamaPlatform;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const PROGRAM: &str = if cfg!(windows) {
    "llama-server.exe"
} else {
    "llama-server"
};

fn pinned(archive: &str, bytes: &[u8]) -> LlamaPlatform {
    LlamaPlatform {
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        archive: archive.into(),
        size: bytes.len() as u64,
        sha256: hex::encode(Sha256::digest(bytes)),
    }
}

/// A tar entry written as its header says, unchecked: how a hostile archive looks.
fn raw_entry(
    tar: &mut tar::Builder<Vec<u8>>,
    kind: tar::EntryType,
    name: &str,
    link: &str,
    data: &[u8],
) {
    let mut h = tar::Header::new_old();
    h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    h.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
    h.set_entry_type(kind);
    h.set_mode(0o755);
    h.set_size(data.len() as u64);
    h.set_cksum();
    tar.append(&h, data).unwrap();
}

fn tar_gz(entries: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    entries(&mut tar);
    let tar = tar.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    gz.finish().unwrap()
}

/// A build as llama.cpp lays one out: a folder with the program, a library and a link.
fn good_build() -> Vec<u8> {
    tar_gz(|t| {
        raw_entry(t, tar::EntryType::Directory, "llama-b1/", "", b"");
        raw_entry(
            t,
            tar::EntryType::Regular,
            &format!("llama-b1/{PROGRAM}"),
            "",
            b"#!/bin/sh\necho ok\n",
        );
        raw_entry(
            t,
            tar::EntryType::Regular,
            "llama-b1/libllama.so.0",
            "",
            b"lib",
        );
        if cfg!(unix) {
            raw_entry(
                t,
                tar::EntryType::Symlink,
                "llama-b1/libllama.so",
                "libllama.so.0",
                b"",
            );
        }
    })
}

/// Serves `bytes` at `/runtimes/<name>` and counts the requests; anything else is 404.
async fn serve(name: &str, bytes: Vec<u8>) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let (path, counted) = (format!("/runtimes/{name}"), hits.clone());
    let app = axum::Router::new().route(
        &path,
        axum::routing::get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let bytes = bytes.clone();
            async move { bytes }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), hits)
}

fn scratch() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("llama-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn the_pinned_build_is_fetched_once_and_its_program_found() {
    let bytes = good_build();
    let platform = pinned("llama-b1-test.tar.gz", &bytes);
    let (base, hits) = serve(&platform.archive, bytes).await;
    let state = scratch();
    let target = state.join("runtimes").join("llama-b1");
    let sources = [format!("{base}/runtimes/{}", platform.archive)];
    let http = reqwest::Client::new();

    let program = llama::install(&target, &platform, &sources, &http)
        .await
        .unwrap();
    assert_eq!(program, target.join("llama-b1").join(PROGRAM));
    assert!(program.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let link = std::fs::read_link(target.join("llama-b1/libllama.so")).unwrap();
        assert_eq!(link, Path::new("libllama.so.0"));
    }
    // Installed: the next start uses it without asking again.
    assert_eq!(llama::installed(&target), Some(program.clone()));
    let again = llama::install(&target, &platform, &sources, &http)
        .await
        .unwrap();
    assert_eq!(again, program);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    std::fs::remove_dir_all(state).unwrap();
}

#[tokio::test]
async fn the_release_is_the_fallback_when_the_coordinator_has_no_copy() {
    let bytes = good_build();
    let platform = pinned("llama-b1-test.tar.gz", &bytes);
    let (base, hits) = serve(&platform.archive, bytes).await;
    let state = scratch();
    let target = state.join("llama");
    let sources = [
        format!("{base}/runtimes/missing.tar.gz"),
        format!("{base}/runtimes/{}", platform.archive),
    ];
    let program = llama::install(&target, &platform, &sources, &reqwest::Client::new())
        .await
        .unwrap();
    assert!(program.is_file());
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    std::fs::remove_dir_all(state).unwrap();
}

#[tokio::test]
async fn an_archive_that_is_not_the_pinned_one_is_refused() {
    let bytes = good_build();
    let platform = pinned("llama-b1-test.tar.gz", &bytes);
    let http = reqwest::Client::new();

    // Same size, other bytes.
    let mut tampered = bytes.clone();
    *tampered.last_mut().unwrap() ^= 1;
    let (base, _) = serve(&platform.archive, tampered).await;
    let state = scratch();
    let target = state.join("llama");
    let sources = [format!("{base}/runtimes/{}", platform.archive)];
    let e = llama::install(&target, &platform, &sources, &http)
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("SHA-256"), "{e:#}");
    assert!(!target.exists());

    // Longer than pinned: the download stops there.
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 4096]);
    let (base, _) = serve(&platform.archive, longer).await;
    let sources = [format!("{base}/runtimes/{}", platform.archive)];
    let e = llama::install(&target, &platform, &sources, &http)
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("bytes"), "{e:#}");
    assert!(!target.exists());
    std::fs::remove_dir_all(state).unwrap();
}

#[test]
fn entries_that_would_leave_the_folder_are_refused() {
    let program = |t: &mut tar::Builder<Vec<u8>>| {
        raw_entry(
            t,
            tar::EntryType::Regular,
            &format!("b/{PROGRAM}"),
            "",
            b"x",
        );
    };
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "a parent path",
            tar_gz(|t| {
                program(t);
                raw_entry(t, tar::EntryType::Regular, "../escaped", "", b"x");
            }),
        ),
        (
            "an absolute path",
            tar_gz(|t| {
                program(t);
                raw_entry(
                    t,
                    tar::EntryType::Regular,
                    "/tmp/escaped-llama-test",
                    "",
                    b"x",
                );
            }),
        ),
        (
            "a link out",
            tar_gz(|t| {
                program(t);
                raw_entry(t, tar::EntryType::Symlink, "b/out", "../../escaped", b"");
            }),
        ),
        (
            "an absolute link",
            tar_gz(|t| {
                program(t);
                raw_entry(t, tar::EntryType::Symlink, "b/etc", "/etc", b"");
            }),
        ),
        (
            "a hard link",
            tar_gz(|t| {
                program(t);
                raw_entry(t, tar::EntryType::Link, "b/hard", "b/llama-server", b"");
            }),
        ),
        (
            "a device",
            tar_gz(|t| {
                program(t);
                raw_entry(t, tar::EntryType::Char, "b/dev", "", b"");
            }),
        ),
        (
            "no program",
            tar_gz(|t| raw_entry(t, tar::EntryType::Regular, "b/other", "", b"x")),
        ),
    ];
    for (what, bytes) in cases {
        let state = scratch();
        let target = state.join("runtimes").join("llama");
        let result = llama::unpack(&bytes, "x.tar.gz", &target);
        assert!(result.is_err(), "{what} was accepted");
        assert!(!target.exists(), "{what}: a folder was left");
        assert!(
            !target.with_extension("new").exists(),
            "{what}: the temporary folder was left"
        );
        assert!(!state.join("escaped").exists() && !state.join("runtimes/escaped").exists());
        std::fs::remove_dir_all(state).unwrap();
    }
    assert!(!Path::new("/tmp/escaped-llama-test").exists());
}

#[test]
fn a_zip_build_unpacks_and_a_zip_path_out_is_refused() {
    let zip = |names: &[&str]| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in names {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    let state = scratch();
    let target = state.join("llama");
    let program = llama::unpack(
        &zip(&[&format!("llama/{PROGRAM}"), "llama/ggml.dll"]),
        "x.zip",
        &target,
    )
    .unwrap();
    assert_eq!(program, target.join("llama").join(PROGRAM));

    let other = state.join("other");
    let bad = zip(&[&format!("llama/{PROGRAM}"), "../escaped"]);
    assert!(llama::unpack(&bad, "x.zip", &other).is_err());
    assert!(!other.exists() && !state.join("escaped").exists());
    std::fs::remove_dir_all(state).unwrap();
}

/// The real pinned archive, where `SWARM_REAL_LLAMA` is set (CI on Linux and Windows):
/// fetched from llama.cpp's release (no coordinator answers here), checked, unpacked, and
/// its program runs. On a computer with no pinned build (an Intel Mac) there is none.
#[tokio::test]
async fn the_real_pinned_build_runs_here() {
    if std::env::var_os("SWARM_REAL_LLAMA").is_none() {
        return;
    }
    let build = llama::pinned();
    let state = scratch();
    let program = llama::prepare(&state, "ws://127.0.0.1:9/ws/worker", None)
        .await
        .unwrap();
    let Some(program) = program else {
        assert!(llama::for_this_computer(&build).is_none());
        return;
    };
    let out = std::process::Command::new(&program)
        .arg("--version")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains(&build.build[1..]), "{text}");
    println!("{}: {}", program.display(), text.trim());
    std::fs::remove_dir_all(state).unwrap();
}
