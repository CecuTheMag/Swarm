//! Signed updates (spec 0022, step 7). The coordinator serves a manifest, its minisign
//! signature and the binaries at `/agent/update/`; the agent believes only what the
//! public key built into it has signed, never takes an older or equal version, checks
//! every file against the manifest's size and SHA-256, and runs each new binary once
//! before letting it replace the old one. Anything that fails leaves the running
//! version as it is.

use anyhow::{Context, bail, ensure};
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The owner's update key (a minisign public key, base64), given at build time by the
/// release workflow (`SWARM_UPDATE_KEY`). A build without one never updates; an empty
/// value (the workflow's variable unset) counts as none.
pub fn key() -> Option<&'static str> {
    option_env!("SWARM_UPDATE_KEY")
        .map(str::trim)
        .filter(|k| !k.is_empty())
}

/// What the manifest calls this build's platform.
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos-universal"
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    "linux-x86_64"
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    "linux-aarch64"
} else if cfg!(all(windows, target_arch = "x86_64")) {
    "windows-x86_64"
} else {
    "other"
};

/// The agent's exit code after installing an update: a failed exit, so systemd,
/// launchd and the scheduled task start it again, as the new version.
pub const EXIT_UPDATED: i32 = 75;

/// Between checks.
pub const EVERY: Duration = Duration::from_secs(6 * 3600);

const AGENT_EXE: &str = if cfg!(windows) {
    "swarm-agent.exe"
} else {
    "swarm-agent"
};
const TRAY_EXE: &str = crate::tray_start::TRAY_EXE;
const MANIFEST_MAX: usize = 64 * 1024;
const SIGNATURE_MAX: usize = 4 * 1024;
const FILE_MAX: u64 = 256 * 1024 * 1024;
/// How long a new binary may take to print its version.
const SELF_TEST_WAIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: String,
    /// Per platform ([`PLATFORM`]), the files that make it up.
    pub platforms: BTreeMap<String, Vec<UpdateFile>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateFile {
    /// The program it replaces: `swarm-agent` or `swarm-tray` (`.exe` on Windows).
    pub name: String,
    /// Its file name in the update directory.
    pub path: String,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// The newest version is the running one, or older.
    UpToDate { latest: String },
    /// Newer, but not built for this platform.
    NotHere { latest: String },
    Available {
        version: String,
        files: Vec<UpdateFile>,
    },
}

/// `MAJOR.MINOR.PATCH` as numbers; anything else is not a version we take.
pub fn version(s: &str) -> Option<(u64, u64, u64)> {
    let mut parts = s.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let v = (next()?, next()?, next()?);
    parts.next().is_none().then_some(v)
}

/// The manifest, if `key` signed exactly these bytes, and what it offers a build of
/// `current` on `platform`.
pub fn verify(
    key: &PublicKey,
    manifest: &[u8],
    signature: &str,
    current: &str,
    platform: &str,
) -> anyhow::Result<Found> {
    let sig = Signature::decode(signature).context("reading the manifest's signature")?;
    // Prehashed signatures only (minisign's default since 0.8): no legacy format.
    key.verify(manifest, &sig, false)
        .context("the manifest's signature does not check out")?;
    let m: Manifest = serde_json::from_slice(manifest).context("reading the manifest")?;
    let latest = version(&m.version).context("the manifest's version is not MAJOR.MINOR.PATCH")?;
    let running = version(current).context("this build's version")?;
    if latest <= running {
        return Ok(Found::UpToDate { latest: m.version });
    }
    let Some(files) = m.platforms.get(platform) else {
        return Ok(Found::NotHere { latest: m.version });
    };
    ensure!(
        !files.is_empty(),
        "the manifest lists no files for {platform}"
    );
    let mut names = std::collections::HashSet::new();
    for f in files {
        ensure!(
            f.name == AGENT_EXE || f.name == TRAY_EXE,
            "the manifest names an unknown program: {}",
            f.name
        );
        ensure!(names.insert(&f.name), "the manifest names {} twice", f.name);
        ensure!(
            !f.path.is_empty()
                && f.path.len() <= 128
                && f.path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !f.path.starts_with('.'),
            "the manifest's file name is not plain: {}",
            f.path
        );
        ensure!(f.size <= FILE_MAX, "{} is too large", f.path);
        ensure!(
            f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}'s SHA-256 is not 64 hex digits",
            f.path
        );
    }
    ensure!(
        names.contains(&AGENT_EXE.to_string()),
        "the manifest has no {AGENT_EXE} for {platform}"
    );
    Ok(Found::Available {
        version: m.version,
        files: files.clone(),
    })
}

/// Talks to the coordinator's update directory.
pub struct Updater {
    http: reqwest::Client,
    base: reqwest::Url,
    key: PublicKey,
}

impl Updater {
    /// For the coordinator of the worker endpoint `ws_url`, trusting `ca_pem` instead of
    /// the public roots when given, and believing `key`.
    pub fn new(ws_url: &str, ca_pem: Option<&[u8]>, key: &str) -> anyhow::Result<Self> {
        let mut base = reqwest::Url::parse(ws_url)?;
        let scheme = match base.scheme() {
            "ws" => "http",
            "wss" => "https",
            other => bail!("unsupported scheme {other}"),
        };
        base.set_scheme(scheme)
            .map_err(|()| anyhow::anyhow!("cannot use {scheme} for {ws_url}"))?;
        base.set_path("/agent/update/");
        base.set_query(None);
        let mut http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60));
        if let Some(pem) = ca_pem {
            http = http.tls_certs_only(
                reqwest::Certificate::from_pem_bundle(pem).context("reading the CA file")?,
            );
        }
        let key = PublicKey::from_base64(key.trim()).context("reading the update key")?;
        Ok(Self {
            http: http.build()?,
            base,
            key,
        })
    }

    async fn fetch_small(&self, name: &str, max: usize) -> anyhow::Result<Vec<u8>> {
        let url = self.base.join(name)?;
        let mut res = self
            .http
            .get(url.clone())
            .send()
            .await
            .with_context(|| format!("fetching {url}"))?
            .error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            body.extend_from_slice(&chunk);
            ensure!(body.len() <= max, "{url} is larger than {max} bytes");
        }
        Ok(body)
    }

    /// What the coordinator offers this build.
    pub async fn check(&self, current: &str) -> anyhow::Result<Found> {
        let manifest = self.fetch_small("manifest.json", MANIFEST_MAX).await?;
        let signature = self
            .fetch_small("manifest.json.minisig", SIGNATURE_MAX)
            .await?;
        let signature = String::from_utf8(signature).context("the signature is not text")?;
        verify(&self.key, &manifest, &signature, current, PLATFORM)
    }

    /// Downloads `files` next to the programs in `dir` as `<name>.new`, each checked
    /// against its size and SHA-256 and run once with `--version`, which must say
    /// `version`. Nothing in `dir` is replaced yet.
    pub async fn stage(
        &self,
        files: &[UpdateFile],
        version: &str,
        dir: &Path,
    ) -> anyhow::Result<Vec<Staged>> {
        let mut staged: Vec<Staged> = Vec::new();
        for f in files {
            let new = dir.join(format!("{}.new", f.name));
            let result = self
                .download(f, &new)
                .await
                .and_then(|()| self_test(&new, f.name.trim_end_matches(".exe"), version));
            if let Err(e) = result {
                let _ = std::fs::remove_file(&new);
                for s in &staged {
                    let _ = std::fs::remove_file(&s.new);
                }
                return Err(e);
            }
            staged.push(Staged {
                new,
                target: dir.join(&f.name),
            });
        }
        Ok(staged)
    }

    async fn download(&self, f: &UpdateFile, to: &Path) -> anyhow::Result<()> {
        let url = self.base.join(&f.path)?;
        let mut res = self
            .http
            .get(url.clone())
            .send()
            .await
            .with_context(|| format!("fetching {url}"))?
            .error_for_status()?;
        let mut out =
            std::fs::File::create(to).with_context(|| format!("writing {}", to.display()))?;
        let mut hash = Sha256::new();
        let mut size = 0u64;
        while let Some(chunk) = res.chunk().await? {
            size += chunk.len() as u64;
            ensure!(
                size <= f.size,
                "{} is larger than the manifest says",
                f.path
            );
            hash.update(&chunk);
            out.write_all(&chunk)?;
        }
        out.sync_all()?;
        drop(out);
        ensure!(size == f.size, "{} is {size} bytes, not {}", f.path, f.size);
        let got = hex::encode(hash.finalize());
        ensure!(
            got.eq_ignore_ascii_case(&f.sha256),
            "{}'s SHA-256 is {got}, not the manifest's",
            f.path
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    }
}

/// A checked new file and the program it is to replace.
#[derive(Debug)]
pub struct Staged {
    pub new: PathBuf,
    pub target: PathBuf,
}

/// Runs `bin --version`, which must print `<name> <version>`: a binary for another
/// processor, or one that does not start, fails here instead of after the swap.
pub fn self_test(bin: &Path, name: &str, version: &str) -> anyhow::Result<()> {
    let mut child = std::process::Command::new(bin)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .with_context(|| format!("starting {}", bin.display()))?;
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if started.elapsed() > SELF_TEST_WAIT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{} did not answer --version", bin.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        use std::io::Read;
        stdout.read_to_string(&mut out)?;
    }
    let want = format!("{name} {version}");
    ensure!(
        status.success() && out.trim() == want,
        "{} says {:?}, not {want:?}",
        bin.display(),
        out.trim()
    );
    Ok(())
}

/// Puts each staged file in place of its program, keeping the old one as `.old`. A
/// running program survives it: on Unix the rename leaves its file open; on Windows the
/// running file is renamed aside first, which Windows allows.
pub fn install(staged: &[Staged]) -> anyhow::Result<()> {
    for s in staged {
        let old = s
            .target
            .with_extension(if cfg!(windows) { "old.exe" } else { "old" });
        // An older `.old` may still run (a tray from before): then it stays.
        let _ = std::fs::remove_file(&old);
        if s.target.exists() {
            if cfg!(windows) {
                std::fs::rename(&s.target, &old)
            } else {
                std::fs::hard_link(&s.target, &old)
                    .or_else(|_| std::fs::copy(&s.target, &old).map(|_| ()))
            }
            .with_context(|| format!("keeping {} as {}", s.target.display(), old.display()))?;
        }
        std::fs::rename(&s.new, &s.target)
            .with_context(|| format!("installing {}", s.target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Keys {
        pair: minisign::KeyPair,
        public: String,
    }

    fn keys() -> Keys {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public = pair.pk.to_base64();
        Keys { pair, public }
    }

    fn sign(k: &Keys, bytes: &[u8]) -> String {
        minisign::sign(Some(&k.pair.pk), &k.pair.sk, bytes, None, None)
            .unwrap()
            .into_string()
    }

    fn manifest(version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        let files: Vec<_> = files
            .iter()
            .map(|(name, body)| {
                serde_json::json!({
                    "name": name, "path": format!("{name}-{version}"),
                    "size": body.len(), "sha256": hex::encode(Sha256::digest(body)),
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "version": version, "platforms": { PLATFORM: files },
        }))
        .unwrap()
    }

    fn key(k: &Keys) -> PublicKey {
        PublicKey::from_base64(&k.public).unwrap()
    }

    #[test]
    fn versions() {
        assert_eq!(version("0.1.0"), Some((0, 1, 0)));
        assert_eq!(version("10.20.30"), Some((10, 20, 30)));
        assert!(version("0.1").is_none());
        assert!(version("0.1.0.1").is_none());
        assert!(version("0.1.0-rc1").is_none());
        assert!(version("v0.1.0").is_none());
        assert!((0, 10, 0) > version("0.9.9").unwrap());
    }

    #[test]
    fn a_newer_signed_version_is_offered() {
        let k = keys();
        let m = manifest(
            "0.2.0",
            &[(AGENT_EXE, b"new agent"), (TRAY_EXE, b"new tray")],
        );
        let found = verify(&key(&k), &m, &sign(&k, &m), "0.1.0", PLATFORM).unwrap();
        let Found::Available { version, files } = found else {
            panic!("{found:?}");
        };
        assert_eq!(version, "0.2.0");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].size, 9);
    }

    #[test]
    fn a_manifest_changed_after_signing_is_refused() {
        let k = keys();
        let m = manifest("0.2.0", &[(AGENT_EXE, b"new agent")]);
        let sig = sign(&k, &m);
        // Another file's hash, the same length: only the signature can tell.
        let mut changed = m.clone();
        let at = changed.len() - 10;
        changed[at] = if changed[at] == b'0' { b'1' } else { b'0' };
        assert!(verify(&key(&k), &changed, &sig, "0.1.0", PLATFORM).is_err());
        // A space added after signing.
        let mut longer = m.clone();
        longer.push(b' ');
        assert!(verify(&key(&k), &longer, &sig, "0.1.0", PLATFORM).is_err());
    }

    #[test]
    fn another_key_is_not_believed() {
        let (owner, stranger) = (keys(), keys());
        let m = manifest("0.2.0", &[(AGENT_EXE, b"new agent")]);
        let err = verify(&key(&owner), &m, &sign(&stranger, &m), "0.1.0", PLATFORM).unwrap_err();
        assert!(format!("{err:#}").contains("signature"), "{err:#}");
        assert!(verify(&key(&owner), &m, "not a signature", "0.1.0", PLATFORM).is_err());
    }

    #[test]
    fn no_downgrade_and_no_replay() {
        let k = keys();
        for (offered, running) in [("0.1.0", "0.1.0"), ("0.1.0", "0.2.0"), ("0.9.9", "0.10.0")] {
            let m = manifest(offered, &[(AGENT_EXE, b"agent")]);
            assert_eq!(
                verify(&key(&k), &m, &sign(&k, &m), running, PLATFORM).unwrap(),
                Found::UpToDate {
                    latest: offered.into()
                },
                "{offered} offered to {running}"
            );
        }
    }

    #[test]
    fn only_plain_files_of_known_programs() {
        let k = keys();
        let check = |m: serde_json::Value| {
            let m = serde_json::to_vec(&m).unwrap();
            verify(&key(&k), &m, &sign(&k, &m), "0.1.0", PLATFORM)
        };
        let file = |name: &str, path: &str| serde_json::json!({"name": name, "path": path, "size": 1, "sha256": "ab".repeat(32)});
        let with = |files: serde_json::Value| serde_json::json!({"version": "0.2.0", "platforms": {PLATFORM: files}});
        assert!(check(with(serde_json::json!([file(AGENT_EXE, "a-0.2.0")]))).is_ok());
        for bad in [
            with(serde_json::json!([file(AGENT_EXE, "../a")])),
            with(serde_json::json!([file(AGENT_EXE, "a/b")])),
            with(serde_json::json!([file(AGENT_EXE, ".hidden")])),
            with(serde_json::json!([file("rm", "a")])),
            with(serde_json::json!([file(TRAY_EXE, "t")])),
            with(serde_json::json!([
                file(AGENT_EXE, "a"),
                file(AGENT_EXE, "b")
            ])),
            with(serde_json::json!([])),
            serde_json::json!({"version": "0.2.0", "platforms": {}, "extra": 1}),
        ] {
            assert!(check(bad.clone()).is_err(), "{bad}");
        }
        // Not built for this platform: nothing to do, and no error.
        assert!(matches!(
            check(serde_json::json!({"version": "0.2.0", "platforms": {"elsewhere": []}})),
            Ok(Found::NotHere { .. })
        ));
    }

    /// The whole way, against a server: offered, downloaded, checked, run, installed;
    /// and a wrong file or a wrong version leaves the old program alone.
    #[cfg(unix)]
    #[tokio::test]
    async fn stages_checks_and_installs() {
        let k = keys();
        let dir = std::env::temp_dir().join(format!("swarm-update-{}", uuid::Uuid::new_v4()));
        let (served, bin) = (dir.join("served"), dir.join("bin"));
        std::fs::create_dir_all(&served).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let script = |v: &str| format!("#!/bin/sh\necho \"swarm-agent {v}\"\n").into_bytes();
        std::fs::write(bin.join(AGENT_EXE), script("0.1.0")).unwrap();

        let app = axum::Router::new().fallback_service(axum::routing::get({
            let served = served.clone();
            move |uri: axum::http::Uri| {
                let served = served.clone();
                async move {
                    let name = uri.path().trim_start_matches("/agent/update/").to_owned();
                    match std::fs::read(served.join(name)) {
                        Ok(b) => (axum::http::StatusCode::OK, b),
                        Err(_) => (axum::http::StatusCode::NOT_FOUND, vec![]),
                    }
                }
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let updater = Updater::new(&format!("ws://{addr}/ws/worker"), None, &k.public).unwrap();
        let publish = |version: &str, body: &[u8], served_body: &[u8]| {
            let m = manifest(version, &[(AGENT_EXE, body)]);
            std::fs::write(served.join("manifest.json.minisig"), sign(&k, &m)).unwrap();
            std::fs::write(served.join("manifest.json"), &m).unwrap();
            std::fs::write(served.join(format!("{AGENT_EXE}-{version}")), served_body).unwrap();
        };
        let old = std::fs::read(bin.join(AGENT_EXE)).unwrap();

        // The served file differs from the one signed for.
        publish("0.2.0", &script("0.2.0"), &script("0.6.6"));
        let Found::Available { version, files } = updater.check("0.1.0").await.unwrap() else {
            panic!("expected an update");
        };
        let err = updater.stage(&files, &version, &bin).await.unwrap_err();
        assert!(format!("{err:#}").contains("SHA-256"), "{err:#}");
        assert_eq!(std::fs::read(bin.join(AGENT_EXE)).unwrap(), old);
        assert!(!bin.join(format!("{AGENT_EXE}.new")).exists());

        // Signed and served alike, but the program says another version.
        publish("0.2.0", &script("0.3.0"), &script("0.3.0"));
        let Found::Available { version, files } = updater.check("0.1.0").await.unwrap() else {
            panic!("expected an update");
        };
        let err = updater.stage(&files, &version, &bin).await.unwrap_err();
        assert!(
            format!("{err:#}").contains("not \"swarm-agent 0.2.0\""),
            "{err:#}"
        );
        assert_eq!(std::fs::read(bin.join(AGENT_EXE)).unwrap(), old);

        // Correct: installed, the old one kept.
        publish("0.2.0", &script("0.2.0"), &script("0.2.0"));
        let Found::Available { version, files } = updater.check("0.1.0").await.unwrap() else {
            panic!("expected an update");
        };
        let staged = updater.stage(&files, &version, &bin).await.unwrap();
        install(&staged).unwrap();
        self_test(&bin.join(AGENT_EXE), "swarm-agent", "0.2.0").unwrap();
        assert_eq!(
            std::fs::read(bin.join(format!("{AGENT_EXE}.old"))).unwrap(),
            old
        );
        // Now it is the running version: nothing more to take.
        assert!(matches!(
            updater.check("0.2.0").await.unwrap(),
            Found::UpToDate { .. }
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
