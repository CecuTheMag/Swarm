//! A coordinator that serves TLS with a certificate from `coordinator tls-init`: jobs
//! over HTTPS, workers over WSS that trust only the private CA (spec 0023).

use coordinator::{
    Config, State,
    tls::{self, Leaf, TlsFiles, TlsListener},
};
use protocol::{JobStatus, JobSummary};
use sqlx::PgPool;
use std::path::{Path, PathBuf};

/// The coordinator on an ephemeral loopback port, serving TLS with a certificate for
/// `localhost`; returns its port and the CA's certificate.
async fn serve_tls(db: PgPool, dir: &Path) -> (u16, Vec<u8>) {
    tls::init(
        dir,
        &["coordinator=coordinator,localhost".parse::<Leaf>().unwrap()],
    )
    .unwrap();
    let files = TlsFiles {
        cert: dir.join("coordinator.crt"),
        key: dir.join("coordinator.key"),
    };
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = tcp.local_addr().unwrap().port();
    let listener = TlsListener::new(tcp, tls::server_config(&files).unwrap()).unwrap();
    let state = State::new(
        db,
        Config {
            open_public: true,
            redundancy: 2,
            honeypot_rate: 0.0,
            new_client_honeypot_rate: 0.0,
            trust_min_correct: u32::MAX,
            secure_cookies: true,
            ..Config::default()
        },
    );
    coordinator::spawn_reaper(state.clone());
    coordinator::spawn_progress(state.clone());
    let app = coordinator::router(state);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (port, std::fs::read(dir.join(tls::CA_CERT)).unwrap())
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swarm-tls-e2e-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn workers_that_trust_the_private_ca_complete_a_job_over_tls(db: PgPool) {
    let dir = scratch();
    let (port, ca) = serve_tls(db, &dir).await;
    let https = reqwest::Client::builder()
        .tls_certs_only(reqwest::Certificate::from_pem_bundle(&ca).unwrap())
        .build()
        .unwrap();
    let job: JobSummary = https
        .post(format!("https://localhost:{port}/api/jobs"))
        .json(&sim_worker::pi_job(6, 20_000, 7))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();

    let worker = || sim_worker::Options {
        url: format!("wss://localhost:{port}/ws/worker"),
        exit_when_idle: true,
        ca_pem: Some(ca.clone()),
        ..Default::default()
    };
    let workers: Vec<_> = (0..2)
        .map(|_| tokio::spawn(sim_worker::run(worker())))
        .collect();
    let mut accepted = 0;
    for w in workers {
        accepted += w.await.unwrap().unwrap().accepted;
    }
    assert_eq!(accepted, 6 * 2);
    let done: JobSummary = https
        .get(format!("https://localhost:{port}/api/jobs/{}", job.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(done.status, JobStatus::Done);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn plain_and_untrusting_clients_are_refused(db: PgPool) {
    let dir = scratch();
    let (port, _) = serve_tls(db, &dir).await;
    // Plain WebSocket and plain HTTP to the TLS port get nothing.
    let plain_ws = sim_worker::run(sim_worker::Options {
        url: format!("ws://localhost:{port}/ws/worker"),
        exit_when_idle: true,
        ..Default::default()
    })
    .await;
    assert!(plain_ws.is_err());
    assert!(
        reqwest::get(format!("http://localhost:{port}/healthz"))
            .await
            .is_err()
    );
    // A worker that trusts only the public roots does not accept the private CA.
    let public_roots = sim_worker::run(sim_worker::Options {
        url: format!("wss://localhost:{port}/ws/worker"),
        exit_when_idle: true,
        ..Default::default()
    })
    .await;
    assert!(public_roots.is_err());
    // Nor does one that trusts another private CA.
    let other = scratch();
    tls::init(&other, &[]).unwrap();
    let wrong_ca = sim_worker::run(sim_worker::Options {
        url: format!("wss://localhost:{port}/ws/worker"),
        exit_when_idle: true,
        ca_pem: Some(std::fs::read(other.join(tls::CA_CERT)).unwrap()),
        ..Default::default()
    })
    .await;
    assert!(wrong_ca.is_err());
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(other).unwrap();
}
