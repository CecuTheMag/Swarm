//! Images made by the swarm (spec 0028) on this computer: an image model of
//! `templates/img/catalog.json`, its files checked by hash, drawn by the pinned
//! stable-diffusion.cpp server (`sd-server`), fetched as llama-server is. The server
//! starts at the first unit and stops after a while without work, so the graphics
//! card's memory is the owner's again.

use crate::child::{self, LOAD_TIMEOUT, Stuck};
use anyhow::{Context, bail, ensure};
use protocol::templates::img::{self, Model};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long one picture may take.
const PICTURE_BUDGET: Duration = Duration::from_secs(600);
/// sd-server stops after this long without a picture.
const IDLE: Duration = Duration::from_secs(300);

/// A catalog model whose files are all in `dir` and check out, by name, size and SHA-256.
pub fn verify(
    state: &Path,
    dir: &Path,
) -> anyhow::Result<(&'static Model, Vec<(String, PathBuf)>)> {
    let models: Vec<&Model> = img::catalog()
        .models
        .iter()
        .filter(|m| !m.files.is_empty())
        .filter(|m| m.files.iter().all(|f| dir.join(&f.name).is_file()))
        .collect();
    let Some(model) = models.first() else {
        bail!(
            "{} holds no image model of the catalog ({})",
            dir.display(),
            img::catalog()
                .models
                .iter()
                .filter(|m| !m.test)
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    };
    let mut files = Vec::new();
    for f in &model.files {
        let p = dir.join(&f.name);
        crate::model::check_file(state, &p, f.size, &f.sha256)?;
        files.push((f.role.clone(), p));
    }
    Ok((model, files))
}

/// sd-server's option for a model file of `role`.
fn option(role: &str) -> anyhow::Result<&'static str> {
    Ok(match role {
        "diffusion_model" => "--diffusion-model",
        "vae" => "--vae",
        "llm" => "--llm",
        "clip_l" => "--clip_l",
        "t5xxl" => "--t5xxl",
        other => bail!("the catalog names a model file of an unknown role {other:?}"),
    })
}

/// The pinned sd-server for this computer, fetched if need be; None where
/// stable-diffusion.cpp makes no build (spec 0028 pins three).
pub async fn prepare_runtime(
    state: &Path,
    ws_url: &str,
    ca_pem: Option<&[u8]>,
) -> anyhow::Result<Option<PathBuf>> {
    let build = &img::catalog().sd_server;
    let Some(platform) = build.for_platform(std::env::consts::OS, std::env::consts::ARCH) else {
        return Ok(None);
    };
    let mut sources = Vec::new();
    if let Some(url) = crate::llama::coordinator_url(ws_url, &platform.archive) {
        sources.push(url);
    }
    sources.push(build.release_url(platform));
    let http = crate::llama::client(ca_pem)?;
    let target = state.join("runtimes").join(format!("sd-{}", build.build));
    crate::llama::install_program(&target, platform, &sources, &http, "sd-server")
        .await
        .map(Some)
}

enum Where {
    /// sd-server, started by the painter with these model files.
    Spawned {
        program: PathBuf,
        files: Vec<(String, PathBuf)>,
        log: PathBuf,
    },
    /// A server that is already running (tests).
    At(String),
}

struct Server {
    process: child::Server,
    base: String,
}

/// Counts a use of the server; when it ends, the idle clock starts again.
struct Busy<'a>(&'a AtomicUsize, &'a Mutex<Instant>);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Ok(mut t) = self.1.lock() {
            *t = Instant::now();
        }
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Draws pictures with an image model on this computer.
pub struct Painter {
    pub model: &'static Model,
    place: Where,
    server: Arc<Mutex<Option<Server>>>,
    busy: Arc<AtomicUsize>,
    last_used: Arc<Mutex<Instant>>,
    /// An sd-server that could not be stopped.
    stuck: Stuck,
    /// The agent is leaving: a load in progress ends.
    leaving: AtomicBool,
}

impl Painter {
    /// A painter that runs `program` with the model's `files`, writing its output to `log`.
    pub fn new(
        model: &'static Model,
        program: PathBuf,
        files: Vec<(String, PathBuf)>,
        log: PathBuf,
    ) -> anyhow::Result<Self> {
        for (role, _) in &files {
            option(role)?;
        }
        let p = Self {
            model,
            place: Where::Spawned {
                program,
                files,
                log,
            },
            server: Arc::default(),
            busy: Arc::default(),
            last_used: Arc::new(Mutex::new(Instant::now())),
            stuck: Stuck::default(),
            leaving: AtomicBool::new(false),
        };
        let (server, busy, last) = (
            Arc::downgrade(&p.server),
            p.busy.clone(),
            p.last_used.clone(),
        );
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(10));
                let Some(server) = server.upgrade() else {
                    return;
                };
                let idle = last.lock().map(|t| t.elapsed() >= IDLE).unwrap_or(false);
                if idle && busy.load(Ordering::SeqCst) == 0 {
                    let mut s = server.lock().unwrap_or_else(|e| e.into_inner());
                    if s.take().is_some() {
                        tracing::info!("the image model is idle: sd-server stopped");
                    }
                }
            }
        });
        Ok(p)
    }

    /// A painter that asks a server already running at `base` (tests).
    pub fn at(model: &'static Model, base: String) -> Self {
        Self {
            model,
            place: Where::At(base),
            server: Arc::default(),
            busy: Arc::default(),
            last_used: Arc::new(Mutex::new(Instant::now())),
            stuck: Stuck::default(),
            leaving: AtomicBool::new(false),
        }
    }

    fn busy(&self) -> Busy<'_> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        Busy(&self.busy, &self.last_used)
    }

    /// Stops sd-server now (the agent is leaving).
    pub fn shutdown(&self) {
        self.leaving.store(true, Ordering::SeqCst);
        self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// Starts sd-server if it is not running, and waits until the model is loaded, or
    /// until `stopped`.
    pub fn start(&self, stopped: &dyn Fn() -> bool) -> anyhow::Result<()> {
        let _busy = self.busy();
        self.base(stopped).map(|_| ())
    }

    /// The server's address, started if need be, waiting until the model is configured.
    fn base(&self, stopped: &dyn Fn() -> bool) -> anyhow::Result<String> {
        let (program, files, log) = match &self.place {
            Where::At(base) => return Ok(base.clone()),
            Where::Spawned {
                program,
                files,
                log,
            } => (program, files, log),
        };
        let mut s = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(server) = s.as_mut() {
            match server.process.ended()? {
                None => return Ok(server.base.clone()),
                Some(status) => {
                    tracing::warn!(%status, "sd-server had stopped; starting it again");
                    *s = None;
                }
            }
        }
        self.stuck.check()?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let out = std::fs::File::create(log).with_context(|| format!("{}", log.display()))?;
        let mut cmd = Command::new(program);
        cmd.args([
            "--listen-ip",
            "127.0.0.1",
            "--listen-port",
            &port.to_string(),
        ]);
        for (role, path) in files {
            cmd.arg(option(role)?).arg(path);
        }
        tracing::info!(model = %self.model.id, port, "starting sd-server");
        let child = cmd
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out)
            .spawn()
            .with_context(|| format!("starting {}", program.display()))?;
        let mut server = Server {
            process: child::Server::new(child, self.stuck.clone()),
            base: format!("http://127.0.0.1:{port}"),
        };
        let started = Instant::now();
        let handle = tokio::runtime::Handle::current();
        let http = reqwest::Client::new();
        loop {
            if let Some(status) = server.process.ended()? {
                bail!(
                    "sd-server ended ({status}) while loading the model; see {}",
                    log.display()
                );
            }
            let ready = handle.block_on(async {
                http.get(format!("{}/sdcpp/v1/models/status", server.base))
                    .timeout(Duration::from_secs(2))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success())
            });
            if ready {
                break;
            }
            ensure!(
                !stopped() && !self.leaving.load(Ordering::SeqCst),
                "stopped before the model was loaded"
            );
            ensure!(
                started.elapsed() < LOAD_TIMEOUT,
                "sd-server did not load the model in {LOAD_TIMEOUT:?}"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        tracing::info!(
            seconds = started.elapsed().as_secs(),
            "the image model is loaded"
        );
        let base = server.base.clone();
        *s = Some(server);
        Ok(base)
    }

    /// One unit's picture: `{"png": base64}`. Stops waiting once `stopped` (the unit was
    /// called off, spec 0029), which drops the request.
    pub fn paint(&self, params: &Value, stopped: &dyn Fn() -> bool) -> anyhow::Result<Value> {
        let _busy = self.busy();
        let p: img::UnitParams = serde_json::from_value(params.clone())?;
        ensure!(
            p.model == self.model.id,
            "this computer holds {}, not {}",
            self.model.id,
            p.model
        );
        let negative = p.negative.unwrap_or_default();
        // The server would take its own settings from under this tag, past the job's limits.
        ensure!(
            ![&p.prompt, &negative]
                .iter()
                .any(|t| t.contains("<sd_cpp_extra_args>")),
            "a prompt with the image server's own settings"
        );
        let base = self.base(stopped)?;
        let body = json!({
            "prompt": p.prompt,
            "negative_prompt": negative,
            "width": p.width,
            "height": p.height,
            "steps": p.steps,
            "cfg_scale": p.cfg_scale,
            "seed": p.seed,
            "batch_size": 1,
            "sampler_name": p.sampler,
        });
        let handle = tokio::runtime::Handle::current();
        let work = async {
            let res = reqwest::Client::new()
                .post(format!("{base}/sdapi/v1/txt2img"))
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&body)?)
                .timeout(PICTURE_BUDGET)
                .send()
                .await?
                .error_for_status()?;
            let reply: Value = serde_json::from_slice(&res.bytes().await?)?;
            let png = reply
                .pointer("/images/0")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .context("sd-server returned no picture")?;
            anyhow::Ok(json!({ "png": png }))
        };
        handle.block_on(async {
            tokio::select! {
                picture = work => picture,
                () = async {
                    while !stopped() {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                } => bail!("stopped before the picture was drawn"),
            }
        })
    }
}
