//! The Python and JavaScript clients and the `swarm` command (spec 0065), as people run them:
//! by `python3` and `node`, against a real coordinator with a device in its network.

use axum::{Router, http::HeaderMap, response::IntoResponse, routing::any};
use coordinator::{Config, State, accounts};
use programs::fixtures::{fnv, fnv_of};
use protocol::api::{CreatedApiKey, NetworkView};
use reqwest::{Client, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    path::{Path, PathBuf},
    process::{Output, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command};

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

async fn listen(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

struct Site {
    url: String,
    key: String,
    network: NetworkView,
    /// The user's own folder for settings, and for files of the test.
    home: PathBuf,
}

impl Drop for Site {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.home).ok();
    }
}

impl Site {
    /// A coordinator, a network with a key, and one honest device in it.
    async fn start(db: PgPool) -> Self {
        accounts::ensure_admin(&db, ADMIN.0, ADMIN.1).await.unwrap();
        let state = State::new(
            db,
            Config {
                honeypot_rate: 0.0,
                new_client_honeypot_rate: 0.0,
                redundancy: 1,
                no_work_retry: Duration::from_millis(100),
                admins_need_second_step: false,
                ..Config::default()
            },
        );
        coordinator::spawn_reaper(state.clone());
        coordinator::spawn_progress(state.clone());
        let url = listen(coordinator::router(state)).await;
        let http = Client::builder().cookie_store(true).build().unwrap();
        let post = async |path: &str, body: Value| {
            let sent = http
                .post(format!("{url}{path}"))
                .header(header::ORIGIN, &url)
                .json(&body);
            let answer = sent.send().await.unwrap();
            assert!(answer.status().is_success(), "{path}: {}", answer.status());
            answer
        };
        post(
            "/api/auth/login",
            json!({ "email": ADMIN.0, "password": ADMIN.1 }),
        )
        .await;
        let network: NetworkView = post("/api/networks", json!({ "name": "Лаборатория" }))
            .await
            .json()
            .await
            .unwrap();
        let key: CreatedApiKey = post(
            &format!("/api/networks/{}/keys", network.id),
            json!({ "label": "script" }),
        )
        .await
        .json()
        .await
        .unwrap();
        tokio::spawn(sim_worker::run(sim_worker::Options {
            url: format!("{}/ws/worker", url.replace("http", "ws")),
            join_code: Some(network.join_code.clone()),
            ..sim_worker::Options::default()
        }));
        let home = std::env::temp_dir().join(format!("swarm-clients-{}", network.id));
        std::fs::create_dir_all(&home).unwrap();
        Self {
            url,
            key: key.key,
            network,
            home,
        }
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env("SWARM_URL", &self.url)
            .env("SWARM_KEY", &self.key)
            .env("PYTHONPATH", root().join("web/static/clients"))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("XDG_CONFIG_HOME", &self.home)
            .env("APPDATA", &self.home)
            .kill_on_drop(true);
        command
    }

    /// `swarm …`, signed in only by what `login` saved.
    async fn swarm(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.command("python3");
        command
            .env_remove("SWARM_URL")
            .env_remove("SWARM_KEY")
            .arg(root().join("web/static/clients/swarm.py"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("python3 is needed for this test");
        let mut stdin = child.stdin.take().unwrap();
        // One that needs no input may have ended already.
        stdin.write_all(input.as_bytes()).await.ok();
        drop(stdin);
        child.wait_with_output().await.unwrap()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

fn good(output: &Output) -> String {
    assert!(output.status.success(), "{}", text(&output.stderr));
    text(&output.stdout)
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_first_result_in_ten_lines_in_both_languages(db: PgPool) {
    let site = Site::start(db).await;
    let mut answers = Vec::new();
    for (program, file) in [("python3", "first.py"), ("node", "first.mjs")] {
        let path = root().join("examples/clients").join(file);
        let lines = std::fs::read_to_string(&path).unwrap().lines().count();
        assert!(lines <= 10, "{file} has {lines} lines");
        let output = site.command(program).arg(path).output().await;
        answers.push(good(&output.expect("python3 and node are needed")));
    }
    assert!(answers[0].starts_with("3.14"), "{answers:?}");
    assert_eq!(answers[0], answers[1]);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_key_says_its_network(db: PgPool) {
    let site = Site::start(db).await;
    let ask = async |key: Option<&str>| {
        let mut request = Client::new().get(format!("{}/api/key", site.url));
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        request.send().await.unwrap()
    };
    let answer = ask(Some(&site.key)).await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(
        answer.json::<NetworkView>().await.unwrap().id,
        site.network.id
    );
    assert_eq!(ask(None).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        ask(Some("swk_nonsense")).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn the_command_from_the_key_to_the_result(db: PgPool) {
    let site = Site::start(db).await;
    let swarm = async |args: &[&str], input: &str| site.swarm(args, input).await;

    let early = swarm(&["status"], "").await;
    assert_eq!(early.status.code(), Some(1));
    assert!(text(&early.stderr).contains("swarm login"));
    let wrong = swarm(&["login", &site.url], "swk_nonsense\n").await;
    assert_eq!(wrong.status.code(), Some(1));
    let saved = site.home.join("swarm/client.json");
    assert!(!saved.exists());
    assert_eq!(
        good(&swarm(&["login", &site.url], &format!("{}\n", site.key)).await),
        "Signed in to Лаборатория."
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&saved).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(good(&swarm(&["status"], "").await).starts_with("Лаборатория: "));

    // A program over the lines of a text, its outputs in files.
    let module = site.home.join("fnv.wasm");
    std::fs::write(&module, fnv()).unwrap();
    let out = site.home.join("out");
    let (module, out) = (module.to_str().unwrap(), out.to_str().unwrap());
    let ran = swarm(
        &["program", module, "--inputs", "-", "--out", out],
        "едно\nдве\n",
    )
    .await;
    assert!(good(&ran).starts_with("2 files"));
    for (i, line) in ["едно", "две"].into_iter().enumerate() {
        let file = std::fs::read(format!("{out}/{i:05}.bin")).unwrap();
        assert_eq!(file, fnv_of(line.as_bytes()));
    }

    // Any job, from its parameters; started now, read later.
    let params = r#"{"units": 2, "samples_per_unit": 1000, "seed": 1}"#;
    let id = good(&swarm(&["run", "pi", "-", "--detach"], params).await);
    let result: Value = serde_json::from_str(&good(&swarm(&["result", &id], "").await)).unwrap();
    assert_eq!(result["total"], 2000);
    assert!(good(&swarm(&["jobs"], "").await).contains(&id));

    // What the server refuses is said in its words.
    let refused = swarm(&["run", "pi", "-"], r#"{"units": 0}"#).await;
    assert_eq!(refused.status.code(), Some(1));
    assert!(text(&refused.stderr).starts_with("swarm: "));
    assert!(!text(&refused.stderr).contains("Traceback"));

    good(&swarm(&["logout"], "").await);
    assert!(!saved.exists());
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn javascript_runs_a_program_and_hears_what_is_wrong(db: PgPool) {
    let site = Site::start(db).await;
    let module = site.home.join("fnv.wasm");
    std::fs::write(&module, fnv()).unwrap();
    let output = site
        .command("node")
        .env("PROGRAM", &module)
        .arg(root().join("crates/coordinator/tests/clients/check.mjs"))
        .output()
        .await
        .expect("node is needed for this test");
    let said: Value = serde_json::from_str(&good(&output)).unwrap();
    assert_eq!(
        said["outputs"],
        json!([fnv_of(b"one"), fnv_of("два".as_bytes())])
    );
    assert_eq!(said["last"], json!([2, 2]));
    assert_eq!(said["programs"], 1);
    assert_eq!(said["badJob"][0], "SwarmError");
    assert_eq!(said["badJob"][1], 400);
    assert!(said["plain"][2].as_str().unwrap().contains("https://"));
    assert_eq!(said["shown"], false);
}

/// Reading is tried again, starting a job is not, and the key follows no redirect.
#[tokio::test]
async fn nothing_starts_twice_and_the_key_stays_with_its_address() {
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let elsewhere = {
        let heard = heard.clone();
        listen(Router::new().fallback(any(move |_: HeaderMap| async move {
            heard.lock().unwrap().push("elsewhere".into());
            "{}"
        })))
        .await
    };
    let busy = {
        let heard = heard.clone();
        listen(
            Router::new().fallback(any(move |request: axum::extract::Request| async move {
                let said = format!("{} {}", request.method(), request.uri().path());
                let mut heard = heard.lock().unwrap();
                heard.push(said.clone());
                let again = heard.iter().filter(|h| **h == said).count();
                match request.uri().path() {
                    "/moved" => {
                        (StatusCode::FOUND, [(header::LOCATION, elsewhere)], "").into_response()
                    }
                    _ if again < 3 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    _ => axum::Json(json!({ "id": "1" })).into_response(),
                }
            })),
        )
        .await
    };
    let python = "
import sys
from swarm import Swarm, SwarmError
swarm = Swarm(sys.argv[1], 'swk_test')
assert swarm._call('GET', '/read') == {'id': '1'}
for method, path in [('POST', '/start'), ('GET', '/moved')]:
    try:
        swarm._call(method, path, body={} if method == 'POST' else None)
        sys.exit('not refused: ' + path)
    except SwarmError as e:
        print(e.status)
";
    let javascript = "
const { Swarm } = await import(process.argv[2]);
const swarm = new Swarm(process.argv[1], 'swk_test');
if ((await swarm._call('GET', '/read')).id !== '1') throw new Error('read');
for (const [method, path] of [['POST', '/start'], ['GET', '/moved']]) {
	await swarm._call(method, path, method === 'POST' ? { body: {} } : {}).then(
		() => { throw new Error('not refused: ' + path); },
		(e) => console.log(e.status)
	);
}
";
    let client = root().join("web/static/clients");
    for (program, flags, script) in [
        ("python3", vec!["-c"], python),
        ("node", vec!["--input-type=module", "-e"], javascript),
    ] {
        heard.lock().unwrap().clear();
        let output = Command::new(program)
            .args(flags)
            .arg(script)
            .arg(&busy)
            .arg(client.join("swarm-client.js").canonicalize().unwrap())
            .env("PYTHONPATH", &client)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .await
            .unwrap();
        assert_eq!(good(&output), "503\n302", "{program}");
        assert_eq!(
            *heard.lock().unwrap(),
            [
                "GET /read",
                "GET /read",
                "GET /read",
                "POST /start",
                "GET /moved"
            ],
            "{program}"
        );
    }
}
