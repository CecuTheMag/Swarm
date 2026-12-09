//! Encrypted traffic on the server's own hops (spec 0023, L2).
//!
//! - [`TlsListener`]: the coordinator serves HTTPS and WSS itself, TLS 1.3 only.
//! - [`plaintext_allowed`]: the rule that a coordinator without TLS serves only on a
//!   loopback address, unless the owner says otherwise (`SWARM_ALLOW_PLAINTEXT=1`).
//! - [`init`]: `coordinator tls-init`, a private CA and a certificate per service of the
//!   server's compose file, so the deployment needs no `openssl` by hand.

use anyhow::Context;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::mpsc,
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

/// Where the coordinator's certificate and key are (`SWARM_TLS_CERT`, `SWARM_TLS_KEY`).
#[derive(Debug, Clone)]
pub struct TlsFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

/// Whether a coordinator may serve `addr`: with TLS always; without it only on a loopback
/// address, or anywhere when the owner sets `SWARM_ALLOW_PLAINTEXT=1`. `Ok(true)` asks the
/// caller to warn that it serves plain HTTP off loopback.
pub fn plaintext_allowed(addr: SocketAddr, tls: bool, allow: bool) -> Result<bool, String> {
    if tls || addr.ip().is_loopback() {
        return Ok(false);
    }
    if allow {
        return Ok(true);
    }
    Err(format!(
        "refusing to serve plain HTTP on {addr}, which is not a loopback address: set \
         SWARM_TLS_CERT and SWARM_TLS_KEY (`coordinator tls-init`), bind to 127.0.0.1, or \
         set SWARM_ALLOW_PLAINTEXT=1 for a test that knows its network is private"
    ))
}

/// The server side of the coordinator's TLS: TLS 1.3 only, HTTP/1.1 (WebSockets upgrade
/// from it), on aws-lc-rs, whose key exchange prefers the post-quantum hybrid
/// X25519MLKEM768 and falls back to X25519 for a client without it.
pub fn server_config(files: &TlsFiles) -> anyhow::Result<Arc<rustls::ServerConfig>> {
    let certs = CertificateDer::pem_file_iter(&files.cert)
        .with_context(|| format!("reading {}", files.cert.display()))?
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("reading {}", files.cert.display()))?;
    anyhow::ensure!(
        !certs.is_empty(),
        "no certificate in {}",
        files.cert.display()
    );
    let key = PrivateKeyDer::from_pem_file(&files.key)
        .with_context(|| format!("reading {}", files.key.display()))?;
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .context("the certificate and key do not match")?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// How long a client has to finish its TLS handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Finished handshakes waiting for the server to take them.
const READY_QUEUE: usize = 64;

/// A TCP listener whose connections are TLS. Handshakes run in tasks of their own, so a
/// client that stalls in one does not hold up the others; failed ones are dropped.
pub struct TlsListener {
    local: SocketAddr,
    ready: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
}

impl TlsListener {
    pub fn new(tcp: TcpListener, config: Arc<rustls::ServerConfig>) -> io::Result<Self> {
        let local = tcp.local_addr()?;
        let acceptor = TlsAcceptor::from(config);
        let (tx, ready) = mpsc::channel(READY_QUEUE);
        tokio::spawn(async move {
            loop {
                let (stream, peer) = match tcp.accept().await {
                    Ok(conn) => conn,
                    Err(e) => {
                        // As axum's own listener: out of file descriptors and the like
                        // pass; wait a little rather than spin.
                        tracing::warn!(error = %e, "accepting a connection");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                };
                if tx.is_closed() {
                    return;
                }
                let (acceptor, tx) = (acceptor.clone(), tx.clone());
                tokio::spawn(async move {
                    match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                        Ok(Ok(tls)) => {
                            let _ = tx.send((tls, peer)).await;
                        }
                        Ok(Err(e)) => tracing::debug!(%peer, error = %e, "TLS handshake failed"),
                        Err(_) => tracing::debug!(%peer, "TLS handshake timed out"),
                    }
                });
            }
        });
        Ok(Self { local, ready })
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(conn) => conn,
            // The accept task never ends while this receiver lives.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

/// One certificate `init` issues: `<name>.crt` and `<name>.key`, valid for these DNS
/// names or IP addresses. The key is given to `owner` (uid, gid) when set, so a service
/// that runs as another user than `init` can read its own key and no other.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    pub name: String,
    pub sans: Vec<String>,
    pub owner: Option<(u32, u32)>,
}

impl std::str::FromStr for Leaf {
    type Err = String;

    /// `name=san,san,...`, e.g. `coordinator=coordinator,localhost`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (name, sans) = s
            .split_once('=')
            .ok_or_else(|| format!("{s:?}: expected NAME=SAN,SAN,..."))?;
        let valid_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid_name {
            return Err(format!("{name:?}: a name is letters, digits, - and _"));
        }
        let sans: Vec<String> = sans
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if sans.is_empty() {
            return Err(format!("{name}: no host names"));
        }
        Ok(Self {
            name: name.to_owned(),
            sans,
            owner: None,
        })
    }
}

/// The CA's files in the `init` directory. The key never leaves it.
pub const CA_CERT: &str = "ca.pem";
const CA_KEY: &str = "ca.key";
/// The CA lives about ten years; certificates two, and every `init` (each deploy)
/// issues them anew.
const CA_DAYS: i64 = 3650;
const LEAF_DAYS: i64 = 730;

/// Makes the private CA in `dir` if there is none, then issues each leaf certificate
/// anew. Keys are written mode 600, the CA's to whoever runs `init`.
pub fn init(dir: &Path, leaves: &[Leaf]) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let ca_key_path = dir.join(CA_KEY);
    let ca_key = if ca_key_path.exists() {
        let pem = std::fs::read_to_string(&ca_key_path)
            .with_context(|| format!("reading {}", ca_key_path.display()))?;
        KeyPair::from_pem(&pem).context("reading the CA key")?
    } else {
        let key = KeyPair::generate()?;
        let cert = ca_params()?.self_signed(&key)?;
        write_private(&ca_key_path, &key.serialize_pem(), None)?;
        write_public(&dir.join(CA_CERT), &cert.pem())?;
        tracing::info!(dir = %dir.display(), "new private CA");
        key
    };
    // An issuer needs the CA's name and key, not its certificate: the same parameters
    // as when it was made name the same CA.
    let issuer = Issuer::new(ca_params()?, ca_key);
    for leaf in leaves {
        let mut params = CertificateParams::new(leaf.sans.clone())?;
        params.distinguished_name = DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, leaf.sans[0].clone());
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::hours(1);
        params.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(LEAF_DAYS);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let key = KeyPair::generate()?;
        let cert = params.signed_by(&key, &issuer)?;
        write_private(
            &dir.join(format!("{}.key", leaf.name)),
            &key.serialize_pem(),
            leaf.owner,
        )?;
        write_public(&dir.join(format!("{}.crt", leaf.name)), &cert.pem())?;
        tracing::info!(name = %leaf.name, sans = ?leaf.sans, "certificate issued");
    }
    Ok(())
}

fn ca_params() -> anyhow::Result<CertificateParams> {
    let mut params = CertificateParams::new(Vec::<String>::new())?;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "Swarm private CA");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.not_before = time::OffsetDateTime::now_utc() - time::Duration::hours(1);
    params.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(CA_DAYS);
    Ok(params)
}

/// Replaces `path` without a moment in which another process sees half a file.
fn write_public(path: &Path, contents: &str) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents).with_context(|| format!("writing {}", tmp.display()))?;
    set_mode(&tmp, 0o644)?;
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))
}

fn write_private(path: &Path, contents: &str, owner: Option<(u32, u32)>) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        use std::io::Write;
        let mut file = open_private(&tmp)?;
        file.write_all(contents.as_bytes())
            .with_context(|| format!("writing {}", tmp.display()))?;
    }
    if let Some((uid, gid)) = owner {
        chown(&tmp, uid, gid)?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))
}

#[cfg(unix)]
fn open_private(path: &Path) -> anyhow::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> anyhow::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .with_context(|| format!("setting the mode of {}", path.display()))
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn chown(path: &Path, uid: u32, gid: u32) -> anyhow::Result<()> {
    std::os::unix::fs::chown(path, Some(uid), Some(gid))
        .with_context(|| format!("giving {} to {uid}:{gid}", path.display()))
}

#[cfg(not(unix))]
fn chown(_: &Path, _: u32, _: u32) -> anyhow::Result<()> {
    anyhow::bail!("--owner works on Unix only")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn plaintext_only_on_loopback_unless_allowed() {
        assert_eq!(
            plaintext_allowed(addr("127.0.0.1:7700"), false, false),
            Ok(false)
        );
        assert_eq!(
            plaintext_allowed(addr("[::1]:7700"), false, false),
            Ok(false)
        );
        assert!(plaintext_allowed(addr("0.0.0.0:7700"), false, false).is_err());
        assert!(plaintext_allowed(addr("[::]:7700"), false, false).is_err());
        assert!(plaintext_allowed(addr("192.168.1.5:7700"), false, false).is_err());
        // The owner's override starts it, with a warning.
        assert_eq!(
            plaintext_allowed(addr("0.0.0.0:7700"), false, true),
            Ok(true)
        );
        // With TLS any address will do, and there is nothing to warn about.
        assert_eq!(
            plaintext_allowed(addr("0.0.0.0:7700"), true, false),
            Ok(false)
        );
    }

    #[test]
    fn leaf_specs() {
        assert_eq!(
            "coordinator=coordinator, localhost".parse::<Leaf>(),
            Ok(Leaf {
                name: "coordinator".into(),
                sans: vec!["coordinator".into(), "localhost".into()],
                owner: None,
            })
        );
        assert!("coordinator".parse::<Leaf>().is_err());
        assert!("coordinator=".parse::<Leaf>().is_err());
        assert!("../etc=x".parse::<Leaf>().is_err());
        assert!("=x".parse::<Leaf>().is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swarm-tls-{name}-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn init_keeps_the_ca_and_issues_leaves_anew() {
        let dir = scratch("init");
        let leaves = ["coordinator=coordinator,localhost".parse::<Leaf>().unwrap()];
        init(&dir, &leaves).unwrap();
        let ca = std::fs::read(dir.join(CA_CERT)).unwrap();
        let first = std::fs::read(dir.join("coordinator.crt")).unwrap();
        init(&dir, &leaves).unwrap();
        assert_eq!(
            std::fs::read(dir.join(CA_CERT)).unwrap(),
            ca,
            "the CA stays"
        );
        assert_ne!(std::fs::read(dir.join("coordinator.crt")).unwrap(), first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                |f: &str| std::fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(CA_KEY), 0o600);
            assert_eq!(mode("coordinator.key"), 0o600);
            assert_eq!(mode("coordinator.crt"), 0o644);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A client that trusts only the private CA reaches a server with a certificate from
    /// a later `init` (the CA was reloaded from its key), over TLS 1.3, and is refused
    /// for a name the certificate does not carry.
    #[tokio::test]
    async fn serves_tls_13_with_a_certificate_from_init() {
        let dir = scratch("serve");
        init(
            &dir,
            &["coordinator=coordinator,localhost".parse().unwrap()],
        )
        .unwrap();
        init(
            &dir,
            &["coordinator=coordinator,localhost".parse().unwrap()],
        )
        .unwrap();
        let files = TlsFiles {
            cert: dir.join("coordinator.crt"),
            key: dir.join("coordinator.key"),
        };
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = TlsListener::new(tcp, server_config(&files).unwrap()).unwrap();
        let app = axum::Router::new().route("/healthz", axum::routing::get(|| async { "ok" }));
        tokio::spawn(async move { axum::serve(listener, app).await });

        // A client stalled in its handshake does not keep others out.
        let _stalled = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        let ca = std::fs::read(dir.join(CA_CERT)).unwrap();
        let client = |host: &str| {
            reqwest::Client::builder()
                .tls_certs_only(reqwest::Certificate::from_pem_bundle(&ca).unwrap())
                .resolve(host, ([127, 0, 0, 1], port).into())
                .build()
                .unwrap()
        };
        let ok = client("localhost")
            .get(format!("https://localhost:{port}/healthz"))
            .send()
            .await
            .unwrap();
        assert_eq!(ok.text().await.unwrap(), "ok");
        let wrong_name = client("elsewhere.test")
            .get(format!("https://elsewhere.test:{port}/healthz"))
            .send()
            .await;
        assert!(
            wrong_name.is_err(),
            "a name not on the certificate is refused"
        );
        // A client that does not trust the private CA is refused too.
        let public_roots = reqwest::Client::new()
            .get(format!("https://localhost:{port}/healthz"))
            .send()
            .await;
        assert!(public_roots.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A coordinator serving `server_config` on an ephemeral loopback port, for `localhost`;
    /// returns its scratch directory, its port and its CA's certificate.
    async fn serve_localhost(name: &str) -> (PathBuf, u16, Vec<u8>) {
        let dir = scratch(name);
        init(&dir, &["coordinator=localhost".parse().unwrap()]).unwrap();
        let files = TlsFiles {
            cert: dir.join("coordinator.crt"),
            key: dir.join("coordinator.key"),
        };
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = TlsListener::new(tcp, server_config(&files).unwrap()).unwrap();
        let app = axum::Router::new().route("/", axum::routing::get(|| async { "ok" }));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let ca = std::fs::read(dir.join(CA_CERT)).unwrap();
        (dir, port, ca)
    }

    /// A client that trusts `ca`, offers only `version`, and the key exchange groups of
    /// `provider`.
    fn client(
        ca: &[u8],
        version: &'static rustls::SupportedProtocolVersion,
        provider: rustls::crypto::CryptoProvider,
    ) -> rustls::ClientConfig {
        let mut roots = rustls::RootCertStore::empty();
        for cert in CertificateDer::pem_slice_iter(ca) {
            roots.add(cert.unwrap()).unwrap();
        }
        rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[version])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth()
    }

    /// A handshake with `localhost:port`; returns the key exchange group the server chose.
    async fn handshake(port: u16, config: rustls::ClientConfig) -> io::Result<rustls::NamedGroup> {
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let tls = connector.connect(name, tcp).await?;
        Ok(tls
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .unwrap()
            .name())
    }

    /// TLS 1.2 is refused: only 1.3 is offered.
    #[tokio::test]
    async fn refuses_tls_12() {
        let (dir, port, ca) = serve_localhost("tls12").await;
        let provider = rustls::crypto::aws_lc_rs::default_provider;
        // The same client, offering only 1.2, is refused; offering 1.3 it gets in.
        let tls12 = client(&ca, &rustls::version::TLS12, provider());
        assert!(handshake(port, tls12).await.is_err());
        let tls13 = client(&ca, &rustls::version::TLS13, provider());
        assert!(handshake(port, tls13).await.is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The key exchange is the post-quantum hybrid X25519MLKEM768 with a client that offers
    /// it, as the workers' own client does, and classical X25519 with one that does not.
    #[tokio::test]
    async fn prefers_post_quantum_key_exchange() {
        let (dir, port, ca) = serve_localhost("pq").await;
        let tokio_tungstenite::Connector::Rustls(worker) = sim_worker::private_ca(&ca).unwrap()
        else {
            panic!("the worker's private CA client is not rustls");
        };
        let group = handshake(port, (*worker).clone()).await.unwrap();
        assert_eq!(group, rustls::NamedGroup::X25519MLKEM768);

        let classical = rustls::crypto::CryptoProvider {
            kx_groups: vec![rustls::crypto::aws_lc_rs::kx_group::X25519],
            ..rustls::crypto::aws_lc_rs::default_provider()
        };
        let classical = client(&ca, &rustls::version::TLS13, classical);
        assert_eq!(
            handshake(port, classical).await.unwrap(),
            rustls::NamedGroup::X25519
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
