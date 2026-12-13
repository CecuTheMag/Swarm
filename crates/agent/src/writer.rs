//! Writing code with the owner's model (spec 0025): llama-server on this computer's
//! loopback, started for the first write unit and stopped after two idle minutes; each
//! round asks for the whole `solution.py`, runs the visible tests in the sandbox and
//! sends back the failures, until they pass or the rounds run out.

use crate::model::Verified;
use anyhow::{Context, bail};
use protocol::templates::code::{Catalog, UnitOutput, UnitParams};
use protocol::templates::pytest::Outcome;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long llama-server may take to load the model.
const LOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// A write unit's own deadline: leases last at most ten minutes.
const UNIT_BUDGET: Duration = Duration::from_secs(8 * 60);
/// llama-server stops after this long without a request.
const IDLE: Duration = Duration::from_secs(120);
/// Context per slot, unless `--context` sets another.
pub const CONTEXT_PER_SLOT: i64 = 8192;
/// The failures sent back in a round, at most: long expected values in asserts would
/// fill the context.
const FAILURES_MAX: usize = 3000;

pub struct Writer {
    pub model: Verified,
    catalog: Catalog,
    program: PathBuf,
    extra: Vec<String>,
    log: PathBuf,
    /// Tokens of context per slot.
    context: i64,
    server: Arc<Mutex<Option<Server>>>,
    busy: Arc<AtomicUsize>,
    last_used: Arc<Mutex<Instant>>,
}

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Writer {
    /// A writer with `program` (llama-server) for `model`; `extra` goes on its command
    /// line (e.g. `--n-cpu-moe 30` for a GPU with little memory). Its output goes to `log`.
    pub fn new(model: Verified, program: PathBuf, extra: Vec<String>, log: PathBuf) -> Self {
        let w = Self {
            model,
            catalog: crate::model::catalog(),
            program,
            extra,
            log,
            context: CONTEXT_PER_SLOT,
            server: Arc::default(),
            busy: Arc::default(),
            last_used: Arc::new(Mutex::new(Instant::now())),
        };
        // Stops the server once nobody has written for a while: the model's memory is
        // the owner's again.
        let (server, busy, last) = (
            Arc::downgrade(&w.server),
            w.busy.clone(),
            w.last_used.clone(),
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
                        tracing::info!("the model is idle: llama-server stopped");
                    }
                }
            }
        });
        w
    }

    /// Each slot's context in tokens (agent harnesses want 64k: spec 0027).
    pub fn with_context(mut self, tokens: i64) -> Self {
        self.context = tokens;
        self
    }

    /// One chat request of an agent harness (spec 0027), sent to llama-server as it came
    /// (without streaming); its answer, as llama-server gives it.
    pub fn answer(&self, request: &Value) -> anyhow::Result<Value> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(self.busy.clone(), self.last_used.clone());
        let port = self.port()?;
        let mut body = request.clone();
        if let Some(object) = body.as_object_mut() {
            object.remove("stream");
            object.remove("stream_options");
        }
        let handle = tokio::runtime::Handle::current();
        handle.block_on(async {
            let res = reqwest::Client::new()
                .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&body)?)
                .timeout(UNIT_BUDGET)
                .send()
                .await?;
            let status = res.status();
            let bytes = res.bytes().await?;
            // The request itself is wrong for this model (an unsupported setting, a prompt
            // longer than the context): an answer for the harness, not a failure here.
            if status.is_client_error() {
                let mut refusal: Value = serde_json::from_slice(&bytes)
                    .ok()
                    .filter(|v: &Value| v.get("error").is_some_and(Value::is_object))
                    .unwrap_or_else(|| {
                        serde_json::json!({"error": {
                            "message": String::from_utf8_lossy(&bytes).chars().take(500).collect::<String>(),
                            "type": "invalid_request_error"}})
                    });
                refusal["status"] = status.as_u16().into();
                return Ok(refusal);
            }
            anyhow::ensure!(
                status.is_success(),
                "llama-server answered {status}: {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(300)
                    .collect::<String>()
            );
            Ok(serde_json::from_slice(&bytes)?)
        })
    }

    /// Stops llama-server now (the agent is leaving).
    pub fn shutdown(&self) {
        let mut s = self.server.lock().unwrap_or_else(|e| e.into_inner());
        s.take();
    }

    /// Starts llama-server if it is not running, and waits until the model is loaded.
    pub fn start(&self) -> anyhow::Result<()> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(self.busy.clone(), self.last_used.clone());
        self.port().map(|_| ())
    }

    /// The port of a running llama-server, started if need be.
    fn port(&self) -> anyhow::Result<u16> {
        let mut s = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(server) = s.as_mut() {
            match server.child.try_wait()? {
                None => return Ok(server.port),
                Some(status) => {
                    tracing::warn!(%status, "llama-server had stopped; starting it again");
                    *s = None;
                }
            }
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let log =
            std::fs::File::create(&self.log).with_context(|| format!("{}", self.log.display()))?;
        let slots = protocol::templates::code::SLOTS;
        tracing::info!(model = %self.model.model.id, port, "starting llama-server");
        let child = Command::new(&self.program)
            .arg("-m")
            .arg(&self.model.path)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["-np", &slots.to_string()])
            .args(["-c", &(slots * self.context).to_string()])
            .args(["-ngl", "99", "--jinja"])
            .args(&self.extra)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .with_context(|| format!("starting {}", self.program.display()))?;
        let mut server = Server { child, port };
        let started = Instant::now();
        let http = reqwest::Client::new();
        let handle = tokio::runtime::Handle::current();
        loop {
            if let Some(status) = server.child.try_wait()? {
                bail!(
                    "llama-server ended ({status}) while loading the model; see {}",
                    self.log.display()
                );
            }
            let ok = handle.block_on(async {
                http.get(format!("http://127.0.0.1:{port}/health"))
                    .timeout(Duration::from_secs(2))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success())
            });
            if ok {
                break;
            }
            if started.elapsed() > LOAD_TIMEOUT {
                bail!("llama-server did not load the model in {LOAD_TIMEOUT:?}");
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        tracing::info!(seconds = started.elapsed().as_secs(), "the model is loaded");
        *s = Some(server);
        Ok(port)
    }

    /// One answer of the model: its text and the tokens it generated; None when
    /// llama-server refuses the request (too long for the context): asking again would
    /// not help.
    fn chat(
        &self,
        port: u16,
        messages: &[Value],
        seed: u32,
    ) -> anyhow::Result<Option<(String, u32)>> {
        let mut body = json!({
            "messages": messages,
            "temperature": self.catalog.temperature,
            "max_tokens": self.catalog.max_tokens,
            "seed": seed,
        });
        if !self.catalog.thinking {
            body["chat_template_kwargs"] = json!({ "enable_thinking": false });
        }
        let handle = tokio::runtime::Handle::current();
        let reply: Option<Value> = handle.block_on(async {
            let res = reqwest::Client::new()
                .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&body)?)
                .timeout(UNIT_BUDGET)
                .send()
                .await?;
            if res.status().is_client_error() {
                let status = res.status();
                let text = res.text().await.unwrap_or_default();
                tracing::warn!(%status, "llama-server refused a request: {}", text.chars().take(300).collect::<String>());
                return anyhow::Ok(None);
            }
            let res = res.error_for_status()?;
            anyhow::Ok(Some(serde_json::from_slice(&res.bytes().await?)?))
        })?;
        let Some(reply) = reply else {
            return Ok(None);
        };
        let text = reply["choices"][0]["message"]["content"]
            .as_str()
            .context("no answer in the model's reply")?
            .to_owned();
        let tokens = reply["usage"]["completion_tokens"].as_u64().unwrap_or(0) as u32;
        Ok(Some((text, tokens)))
    }

    /// Writes one task: rounds of answer, visible tests and the failures sent back. The
    /// best solution so far (most visible tests passed) is the output.
    pub fn write(
        &self,
        python: &sandbox::Python,
        p: &UnitParams,
        stopped: &dyn Fn() -> bool,
    ) -> anyhow::Result<UnitOutput> {
        anyhow::ensure!(p.model == self.model.model.id, "not this device's model");
        self.busy.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(self.busy.clone(), self.last_used.clone());
        let started = Instant::now();
        let port = self.port()?;
        // Each round sends the task, the last solution and its failures: never the whole
        // conversation, which would outgrow the context.
        let task_messages = vec![
            json!({"role": "system", "content": self.catalog.system}),
            json!({"role": "user", "content": format!(
                "{}\n\nThe visible tests:\n```python\n{}\n```",
                p.statement.trim(),
                p.visible.trim_end()
            )}),
        ];
        let mut messages = task_messages.clone();
        let mut best: Option<(String, Vec<Outcome>, usize)> = None;
        let mut tokens = 0u32;
        let mut rounds = 0;
        for round in 1..=p.rounds {
            if stopped() || started.elapsed() > UNIT_BUDGET {
                break;
            }
            let Some((answer, used)) = self.chat(port, &messages, round)? else {
                break;
            };
            tokens = tokens.saturating_add(used);
            rounds = round;
            let solution = solution_of(&answer);
            let task = protocol::templates::pytest::Task {
                id: p.id.clone(),
                solution: solution.clone(),
                tests: p.visible.clone(),
            };
            let out = sandbox::check_task(python, &task)?;
            let passed = out.results.iter().filter(|r| r.outcome == "pass").count();
            let all = passed == out.results.len() && out.ended == "exited";
            if best.as_ref().is_none_or(|(_, _, b)| passed > *b) {
                best = Some((solution, out.results.clone(), passed));
            }
            if all {
                break;
            }
            let failures = out
                .results
                .iter()
                .filter(|r| r.outcome != "pass")
                .map(|r| format!("{}: {} {}", r.name, r.outcome, r.message))
                .collect::<Vec<_>>()
                .join("\n");
            let mut failures = if out.ended == "exited" {
                failures
            } else {
                format!("{failures}\n(the run was stopped: {})", out.ended)
            };
            if failures.len() > FAILURES_MAX {
                let cut = failures.floor_char_boundary(FAILURES_MAX);
                failures.truncate(cut);
                failures.push_str("\n…");
            }
            messages = task_messages.clone();
            messages.push(json!({"role": "assistant", "content": format!("```python\n{}```", solution_of(&answer))}));
            messages.push(json!({"role": "user", "content": self.catalog.retry.replace("{failures}", &failures)}));
        }
        let Some((solution, visible, _)) = best else {
            if rounds == 0 && !stopped() && started.elapsed() <= UNIT_BUDGET {
                // The model refused the task itself (too long): an empty solution, which
                // the checks find unsolved, rather than a unit no device can finish.
                return Ok(UnitOutput {
                    solution: String::new(),
                    rounds: 1,
                    visible: Vec::new(),
                    tokens: 0,
                });
            }
            bail!("stopped before the model answered");
        };
        Ok(UnitOutput {
            solution,
            rounds,
            visible,
            tokens,
        })
    }
}

/// Counts a write in progress; when it ends, the idle clock starts again.
struct Busy(Arc<AtomicUsize>, Arc<Mutex<Instant>>);
impl Drop for Busy {
    fn drop(&mut self) {
        if let Ok(mut t) = self.1.lock() {
            *t = Instant::now();
        }
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The code in a model's answer: the longest fenced Python block, else the longest
/// fenced block, else the whole answer.
pub fn solution_of(answer: &str) -> String {
    let mut blocks: Vec<(bool, String)> = Vec::new();
    let mut lines = answer.lines();
    while let Some(line) = lines.next() {
        let Some(info) = line.trim_start().strip_prefix("```") else {
            continue;
        };
        let python = matches!(info.trim(), "python" | "py" | "python3");
        let mut body = Vec::new();
        for l in lines.by_ref() {
            if l.trim_start().starts_with("```") {
                break;
            }
            body.push(l);
        }
        blocks.push((python, body.join("\n") + "\n"));
    }
    let longest = |python_only: bool| {
        blocks
            .iter()
            .filter(|(p, _)| *p || !python_only)
            .map(|(_, b)| b)
            .max_by_key(|b| b.len())
            .cloned()
    };
    longest(true)
        .or_else(|| longest(false))
        .unwrap_or_else(|| answer.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A llama-server that ends while loading (its GPU memory taken, say) makes `start`
    /// fail at once, which the agent reports as unfit for the job.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_ends_while_loading_fails_start() {
        let model = Verified {
            model: crate::model::catalog().models[0].clone(),
            path: PathBuf::from("/nonexistent.gguf"),
        };
        let log = std::env::temp_dir().join(format!("swarm-llama-{}.log", uuid::Uuid::new_v4()));
        let w = Writer::new(model, PathBuf::from("false"), Vec::new(), log.clone());
        let err = tokio::task::spawn_blocking(move || w.start())
            .await
            .unwrap()
            .unwrap_err();
        assert!(err.to_string().contains("ended"), "{err:#}");
        let _ = std::fs::remove_file(log);
    }

    #[test]
    fn finds_the_code_in_an_answer() {
        let answer = "Here is how:\n\n```python\ndef f():\n    return 1\n```\n\nCheck:\n```\n>>> f()\n1\n```\n";
        assert_eq!(solution_of(answer), "def f():\n    return 1\n");
        let two = "```python\nx = 1\n```\nand the whole file:\n```python\nimport math\n\ndef g():\n    return math.pi\n```";
        assert_eq!(
            solution_of(two),
            "import math\n\ndef g():\n    return math.pi\n"
        );
        assert_eq!(solution_of("```\ndef h(): pass\n```"), "def h(): pass\n");
        assert_eq!(solution_of("def k(): pass"), "def k(): pass");
    }
}
