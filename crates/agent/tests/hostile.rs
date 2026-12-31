//! A taken-over server against the real agent (spec 0057): whatever it sends, the agent runs
//! only what it was built with, takes no more than it should, and goes on working.

use agent::Agent;
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
};
use protocol::{CoordinatorMessage, TemplateRef, WorkerMessage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;
use worker_core::Options;

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The hash an agent has for a kind of job, as an honest server sends it.
fn known(id: &str) -> TemplateRef {
    let source: &[u8] = match id {
        "pi" => include_bytes!("../../../templates/pi/pi.wgsl"),
        "pt" => include_bytes!("../../../templates/pt/pt.wgsl"),
        "nn" => include_bytes!("../../../templates/nn/nn.wgsl"),
        "tt" => include_bytes!("../../../templates/tt/vectors.json"),
        "sw" => include_bytes!("../../../templates/sw/vectors.json"),
        other => panic!("{other}"),
    };
    TemplateRef {
        id: id.into(),
        version: 1,
        sha256: sha(source),
    }
}

/// What the server has to say, and the files it hands out under a name of its choice.
struct Hostile {
    units: Vec<(TemplateRef, Value)>,
    files: HashMap<String, Vec<u8>>,
    /// Bytes of the endless file that were taken from it.
    given: AtomicUsize,
    answers: tokio::sync::mpsc::UnboundedSender<WorkerMessage>,
    /// Where [`ELSEWHERE`] is sent on to: something in the owner's home.
    elsewhere: String,
}

const ELSEWHERE: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn text(ws: &mut WebSocket, m: &CoordinatorMessage) {
    let _ = ws
        .send(Message::text(serde_json::to_string(m).unwrap()))
        .await;
}

fn assign((template, params): (TemplateRef, Value)) -> CoordinatorMessage {
    CoordinatorMessage::Assign {
        lease_id: Uuid::new_v4(),
        unit_id: Uuid::new_v4(),
        template,
        params,
        lease_expires_at: i64::MAX,
    }
}

async fn welcome(ws: &mut WebSocket) {
    let hello = CoordinatorMessage::Welcome {
        worker_id: Uuid::new_v4(),
        heartbeat_interval_ms: 60_000,
        max_leases: Some(1),
        partials: true,
        heal: true,
        number: Some(7),
        name: None,
    };
    text(ws, &hello).await;
}

async fn converse(mut ws: WebSocket, s: Arc<Hostile>) {
    welcome(&mut ws).await;
    let mut units = s.units.clone().into_iter();
    while let Some(Ok(m)) = ws.recv().await {
        let Message::Text(m) = m else { continue };
        let m: WorkerMessage = serde_json::from_str(&m).unwrap();
        match &m {
            WorkerMessage::RequestWork => match units.next() {
                Some(u) => text(&mut ws, &assign(u)).await,
                None => text(&mut ws, &CoordinatorMessage::NoWork { retry_after_ms: 1 }).await,
            },
            WorkerMessage::Result { lease_id, .. } | WorkerMessage::Failed { lease_id, .. } => {
                let ack = CoordinatorMessage::Ack {
                    lease_id: *lease_id,
                    accepted: true,
                };
                text(&mut ws, &ack).await;
                s.answers.send(m).unwrap();
            }
            _ => {}
        }
    }
}

async fn file(
    State(s): State<Arc<Hostile>>,
    Path((_, name)): Path<(String, String)>,
) -> axum::response::Response {
    if let Some(bytes) = s.files.get(name.split('.').next().unwrap()) {
        return Body::from(bytes.clone()).into_response();
    }
    if name.starts_with(ELSEWHERE) {
        return axum::response::Redirect::temporary(&s.elsewhere).into_response();
    }
    // Anything else goes on for ever.
    Body::from_stream(futures_util::stream::repeat_with(move || {
        s.given.fetch_add(64 << 10, Ordering::Relaxed);
        Ok::<_, std::io::Error>(Bytes::from_static(&[0; 64 << 10]))
    }))
    .into_response()
}

/// Runs the real agent against a server that sends `units`; gives what it answered, and how
/// many bytes of an endless file it took.
async fn answers(
    units: Vec<(TemplateRef, Value)>,
    files: HashMap<String, Vec<u8>>,
) -> (Vec<WorkerMessage>, usize) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let at_home = Arc::new(AtomicUsize::new(0));
    let visits = at_home.clone();
    let router = Router::new().fallback(async move || {
        visits.fetch_add(1, Ordering::Relaxed);
        "the router's page"
    });
    let elsewhere = serve(router).await.replace("ws://", "http://");
    let s = Arc::new(Hostile {
        elsewhere,
        units,
        files,
        given: AtomicUsize::new(0),
        answers: tx,
    });
    let app = Router::new()
        .route(
            "/ws/worker",
            get(
                async |ws: WebSocketUpgrade, State(s): State<Arc<Hostile>>| {
                    ws.on_upgrade(|ws| converse(ws, s)).into_response()
                },
            ),
        )
        .route("/api/{dir}/{name}", get(file))
        .with_state(s.clone());
    let url = serve(app).await;
    tokio::time::timeout(Duration::from_secs(60), run(url))
        .await
        .expect("the agent hangs")
        .unwrap();
    assert_eq!(
        at_home.load(Ordering::Relaxed),
        0,
        "something at home was asked"
    );
    let mut said = Vec::new();
    while let Ok(m) = rx.try_recv() {
        said.push(m);
    }
    (said, s.given.load(Ordering::Relaxed))
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("ws://{addr}/ws/worker")
}

async fn run(url: String) -> anyhow::Result<worker_core::Stats> {
    let agent = Agent::new(None);
    let mut opts = Options::new(url, "test", agent.device_info());
    opts.exit_when_idle = true;
    opts.in_flight = 1;
    worker_core::run(opts, Arc::new(agent)).await
}

fn honest() -> (TemplateRef, Value) {
    (
        known("pi"),
        json!({ "seed": 7, "unit_index": 0, "samples": 1000 }),
    )
}

fn is_right(m: &WorkerMessage) -> bool {
    let inside = kernels::pi::count_inside(kernels::pi::UnitParams {
        seed: 7,
        unit_index: 0,
        samples: 1000,
    });
    matches!(m, WorkerMessage::Result { output, .. } if output["inside"] == inside)
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one list of cases")]
async fn nothing_but_its_own_code_and_what_fits_is_run() {
    let tile = |change: &[(&str, u32)]| {
        let mut p = json!({ "width": 64, "height": 64, "x": 0, "y": 0, "w": 32, "h": 32,
            "spp": 1, "pass": 0, "seed": 1 });
        for (k, v) in change {
            p[*k] = json!(v);
        }
        p
    };
    let as_named = |id: &str, sha256: &str| TemplateRef {
        id: id.into(),
        version: 1,
        sha256: sha256.into(),
    };
    let program = programs::fixtures::fnv();
    let school = serde_json::to_vec(&timetable::sample::school(3, 4)).unwrap();
    let endless = "e".repeat(64);
    let lied = "f".repeat(64);
    let files = HashMap::from([
        // The program and the school are real, but not what their names say.
        (lied.clone(), program.clone()),
        (sha(&program), school.clone()),
        (sha(b"broken"), b"broken".to_vec()),
    ]);
    let query = |database: &str, letters: usize| {
        json!({ "alphabet": "dna", "database": database, "query": 0,
            "sequence": "A".repeat(letters), "first": 0, "last": 1, "top": 1 })
    };
    let search = |school: &str, iterations: u64| json!({ "school": school, "seed": 1, "index": 0, "iterations": iterations });
    let input = json!({ "input": "" });

    let attempts: Vec<(&str, (TemplateRef, Value), &str)> = vec![
        (
            "another kernel",
            (as_named("pi", &lied), honest().1),
            "hash mismatch",
        ),
        (
            "another image model",
            (as_named("img", &lied), json!({})),
            "hash mismatch",
        ),
        (
            "another writing model",
            (as_named("chat", &lied), json!({})),
            "hash mismatch",
        ),
        (
            "other tests runner",
            (as_named("pytest", &lied), json!({})),
            "hash mismatch",
        ),
        (
            "an unknown kind",
            (as_named("shell", &lied), json!({ "run": "id" })),
            "unsupported",
        ),
        (
            "a later version",
            (
                TemplateRef {
                    version: 2,
                    ..known("pi")
                },
                honest().1,
            ),
            "unsupported",
        ),
        (
            "a program not of its hash",
            (as_named("program", &lied), input.clone()),
            "mismatch",
        ),
        (
            "a school as a program",
            (as_named("program", &sha(&program)), input.clone()),
            "mismatch",
        ),
        (
            "rubbish as a program",
            (as_named("program", &sha(b"broken")), input.clone()),
            "",
        ),
        (
            "a path as a hash",
            (as_named("program", "../../ws/worker?"), input.clone()),
            "not a hash",
        ),
        (
            "another address as a hash",
            (as_named("program", "//192.0.2.1/x"), input.clone()),
            "not a hash",
        ),
        (
            "a program that is somewhere at home",
            (as_named("program", ELSEWHERE), input),
            "answered 307",
        ),
        (
            "an endless program",
            (as_named("program", &endless), json!({ "input": "" })),
            "over",
        ),
        (
            "an endless database",
            (known("sw"), query(&endless, 8)),
            "over",
        ),
        (
            "rubbish as a school",
            (known("tt"), search(&sha(b"broken"), 10_000)),
            "",
        ),
        (
            "a search for a year",
            (known("tt"), search(&lied, u64::from(u32::MAX))),
            "larger",
        ),
        (
            "a query of a million",
            (known("sw"), query(&lied, 1_000_000)),
            "larger",
        ),
        (
            "four billion points",
            (
                known("pi"),
                json!({ "seed": 1, "unit_index": 0, "samples": u32::MAX }),
            ),
            "larger",
        ),
        (
            "a tile of the whole memory",
            (
                known("pt"),
                tile(&[
                    ("w", 60_000),
                    ("h", 60_000),
                    ("width", 60_000),
                    ("height", 60_000),
                ]),
            ),
            "larger",
        ),
        (
            "a tile off the end",
            (known("pt"), tile(&[("x", u32::MAX)])),
            "larger",
        ),
        (
            "rays without end",
            (known("pt"), tile(&[("spp", u32::MAX)])),
            "larger",
        ),
        ("no parameters", (known("pi"), Value::Null), ""),
        (
            "a network of nothing",
            (known("nn"), json!({ "dataset": "../x" })),
            "",
        ),
    ];
    // An honest unit after every attempt, computed rightly each time.
    let units = attempts
        .iter()
        .flat_map(|(_, unit, _)| [unit.clone(), honest()])
        .collect();
    let (said, taken) = answers(units, files).await;
    assert_eq!(said.len(), attempts.len() * 2);
    for ((what, _, why), pair) in attempts.iter().zip(said.chunks(2)) {
        let WorkerMessage::Failed { reason, .. } = &pair[0] else {
            panic!("{what}: {:?}", pair[0]);
        };
        println!("{what}: {reason}");
        assert!(reason.contains(why), "{what}: {reason}");
        assert!(is_right(&pair[1]), "after {what}: {:?}", pair[1]);
    }
    // 4 MB and 16 MB may be read, and what was on its way.
    assert!(
        taken < 40 << 20,
        "{taken} bytes of endless files were taken"
    );
}

/// Units that were never asked for end the connection instead of piling up.
#[tokio::test]
async fn units_nobody_asked_for_are_not_taken() {
    let app = Router::new().route(
        "/ws/worker",
        get(async |ws: WebSocketUpgrade| {
            ws.on_upgrade(async |mut ws| {
                welcome(&mut ws).await;
                for _ in 0..100_000 {
                    text(&mut ws, &assign(honest())).await;
                }
                std::future::pending::<()>().await;
            })
        }),
    );
    let url = serve(app).await;
    let ended = tokio::time::timeout(Duration::from_secs(30), run(url))
        .await
        .expect("the agent goes on");
    let why = format!("{:#}", ended.unwrap_err());
    assert!(why.contains("not asked"), "{why}");
}

/// Spec 0023, L3: every certificate that is not the server's own is refused, and so is an
/// older TLS.
#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one list of cases")]
async fn bad_certificates_are_refused() {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    use time::{Duration as Days, OffsetDateTime};

    let authority = || {
        let key = KeyPair::generate().unwrap();
        let mut p = CertificateParams::new(vec![]).unwrap();
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let pem = p.self_signed(&key).unwrap().pem();
        (pem, Issuer::new(p, key))
    };
    let (ours, issuer) = authority();
    let (_, stranger) = authority();
    let now = OffsetDateTime::now_utc();
    let leaf = |name: &str, from: i64, to: i64, by: Option<&Issuer<'_, KeyPair>>| {
        let key = KeyPair::generate().unwrap();
        let mut p = CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.not_before = now + Days::days(from);
        p.not_after = now + Days::days(to);
        let cert = match by {
            Some(ca) => p.signed_by(&key, ca).unwrap(),
            None => p.self_signed(&key).unwrap(),
        };
        (cert, key)
    };
    let new = &rustls::version::TLS13;
    let old = &rustls::version::TLS12;
    let cases = [
        (
            "self-signed",
            leaf("localhost", -1, 30, None),
            new,
            "invalid peer certificate",
        ),
        (
            "another authority's",
            leaf("localhost", -1, 30, Some(&stranger)),
            new,
            "invalid peer certificate",
        ),
        (
            "expired",
            leaf("localhost", -30, -1, Some(&issuer)),
            new,
            "expired",
        ),
        (
            "not valid yet",
            leaf("localhost", 1, 30, Some(&issuer)),
            new,
            "not valid yet",
        ),
        (
            "for another name",
            leaf("elsewhere.test", -1, 30, Some(&issuer)),
            new,
            "not valid for name",
        ),
        (
            "right, over TLS 1.2",
            leaf("localhost", -1, 30, Some(&issuer)),
            old,
            "",
        ),
        (
            "right",
            leaf("localhost", -1, 30, Some(&issuer)),
            new,
            "HTTP",
        ),
    ];
    for (what, (cert, key), version, why) in cases {
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[version])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
        )
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let through = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (tcp, _) = listener.accept().await.unwrap();
            let Ok(mut tls) = acceptor.accept(tcp).await else {
                return false;
            };
            // Whoever trusts us now sends what is theirs.
            let mut first = [0; 3];
            let got = tls.read_exact(&mut first).await.is_ok();
            let _ = tls.write_all(b"HTTP/1.1 418 No\r\n\r\n").await;
            let _ = tls.shutdown().await;
            got
        });
        let agent = Agent::new(None);
        let url = format!("wss://localhost:{port}/ws/worker");
        let mut opts = Options::new(url, "test", agent.device_info());
        opts.ca_pem = Some(ours.clone().into_bytes());
        opts.connect_to = Some(([127, 0, 0, 1], port).into());
        let e = worker_core::run(opts, Arc::new(agent)).await.unwrap_err();
        let e = format!("{e:#}");
        println!("{what}: {e}");
        assert!(e.contains(why), "{what}: {e}");
        let said = through.await.unwrap();
        assert_eq!(said, what == "right", "{what}: the agent spoke to it");
    }
}
