//! Writing code with the owner's model (spec 0025): llama-server on this computer's
//! loopback, started for the first write unit and stopped after two idle minutes; each
//! round asks for the whole `solution.py`, runs the visible tests in the sandbox and
//! sends back the failures, until they pass or the rounds run out.

use crate::child::{self, LOAD_TIMEOUT, Stuck};
use crate::model::Verified;
use anyhow::{Context, bail};
use protocol::templates::code::{Catalog, UnitOutput, UnitParams};
use protocol::templates::pytest::Outcome;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A write unit's own deadline: leases last at most ten minutes.
const UNIT_BUDGET: Duration = Duration::from_secs(8 * 60);
/// llama-server stops after this long without a request.
const IDLE: Duration = Duration::from_secs(120);
/// Context per slot, unless `--context` sets another.
pub const CONTEXT_PER_SLOT: i64 = 8192;
/// The failures sent back in a round, at most: long expected values in asserts would
/// fill the context.
const FAILURES_MAX: usize = 3000;

/// The memory llama-server may keep earlier prompts in, in MiB, so that an agent's next
/// request does not read its whole conversation again: a sixteenth of the computer's.
/// llama-server's own limit is 8 GiB whatever the computer has, on top of the model; on a
/// laptop of 38 GiB that left nothing for the browser beside it (docs/measurements.md).
fn prompt_cache_mib(total_bytes: u64) -> u64 {
    (total_bytes / 16 / (1 << 20)).clamp(512, 8192)
}

fn total_memory() -> u64 {
    sysinfo::System::new().map_or(0, |mut system| {
        system.refresh_memory();
        system.total_memory()
    })
}

pub struct Writer {
    pub model: Verified,
    catalog: Catalog,
    program: PathBuf,
    extra: Vec<String>,
    log: PathBuf,
    /// Tokens of context per slot; self-healing may lower it (spec 0034).
    context: AtomicI64,
    /// No layers on the GPU: self-healing's last resort for a model that does not fit.
    cpu_only: AtomicBool,
    /// Why llama-server last failed to start, until it starts again (spec 0034).
    last_error: Mutex<Option<String>>,
    server: Arc<Mutex<Option<Server>>>,
    busy: Arc<AtomicUsize>,
    last_used: Arc<Mutex<Instant>>,
    /// A llama-server that could not be stopped.
    stuck: Stuck,
    /// How many times the server was told to stop: a load in progress then ends.
    stops: AtomicU64,
}

struct Server {
    process: child::Server,
    port: u16,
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
            context: AtomicI64::new(CONTEXT_PER_SLOT),
            cpu_only: AtomicBool::new(false),
            last_error: Mutex::new(None),
            server: Arc::default(),
            busy: Arc::default(),
            last_used: Arc::new(Mutex::new(Instant::now())),
            stuck: Stuck::default(),
            stops: AtomicU64::new(0),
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
    pub fn with_context(self, tokens: i64) -> Self {
        self.context.store(tokens, Ordering::SeqCst);
        self
    }

    /// Why llama-server last failed to start, if it has not started since.
    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// llama-server's log.
    pub fn log(&self) -> &std::path::Path {
        &self.log
    }

    /// Each slot's context now, in tokens.
    pub fn context(&self) -> i64 {
        self.context.load(Ordering::SeqCst)
    }

    /// Self-healing's `model_less_memory` (spec 0034): half the context, down to 2048
    /// tokens a slot; below that, no layers on the GPU. The next start uses it. Says what
    /// changed, or None when there is nothing left to lower.
    pub fn less_memory(&self) -> Option<String> {
        self.shutdown();
        let now = self.context();
        if now > 2048 {
            let half = (now / 2).max(2048);
            self.context.store(half, Ordering::SeqCst);
            return Some(format!("context {now} → {half} tokens a slot"));
        }
        if !self.cpu_only.swap(true, Ordering::SeqCst) {
            return Some("no layers on the GPU".into());
        }
        None
    }

    /// Self-healing's `model_restart`: stops llama-server; the next request starts it.
    pub fn restart(&self) {
        self.shutdown();
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// One chat request of an agent harness (spec 0027), sent to llama-server as it came;
    /// its answer, as llama-server gives it without streaming. With `partials` (the
    /// coordinator takes them, spec 0033) llama-server streams, each piece goes on as it
    /// comes, and the answer is put together from the pieces in the same shape. Once
    /// `stopped` (the unit was called off, spec 0029), the request is dropped, which
    /// ends the generation in llama-server.
    pub fn answer(
        &self,
        request: &Value,
        partials: Option<&worker_core::Partials>,
        stopped: &dyn Fn() -> bool,
    ) -> anyhow::Result<Value> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(self.busy.clone(), self.last_used.clone());
        let port = self.port(stopped)?;
        let mut body = request.clone();
        if let Some(object) = body.as_object_mut() {
            object.remove("stream");
            object.remove("stream_options");
            if partials.is_some() {
                object.insert("stream".into(), json!(true));
            }
        }
        let handle = tokio::runtime::Handle::current();
        let work = async {
            let mut res = reqwest::Client::new()
                .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&body)?)
                .timeout(UNIT_BUDGET)
                .send()
                .await?;
            let status = res.status();
            // The request itself is wrong for this model (an unsupported setting, a prompt
            // longer than the context): an answer for the harness, not a failure here.
            if status.is_client_error() {
                let bytes = res.bytes().await?;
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
            if !status.is_success() {
                let bytes = res.bytes().await?;
                bail!(
                    "llama-server answered {status}: {}",
                    String::from_utf8_lossy(&bytes)
                        .chars()
                        .take(300)
                        .collect::<String>()
                );
            }
            let Some(partials) = partials else {
                return Ok(serde_json::from_slice(&res.bytes().await?)?);
            };
            let mut lines = SseLines::default();
            let mut answer = Assembler::default();
            while let Some(bytes) = res.chunk().await? {
                for data in lines.push(&bytes) {
                    if data == "[DONE]" {
                        return answer.finish();
                    }
                    let chunk: Value = serde_json::from_str(&data)
                        .with_context(|| format!("llama-server sent {data}"))?;
                    if let Some(error) = chunk.get("error") {
                        bail!("llama-server: {error}");
                    }
                    for delta in answer.add(&chunk) {
                        partials.send(delta);
                    }
                }
            }
            answer.finish()
        };
        handle.block_on(async {
            tokio::select! {
                answer = work => answer,
                () = until(stopped) => bail!("stopped before the model answered"),
            }
        })
    }

    /// Stops llama-server now (the agent is leaving).
    pub fn shutdown(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        let mut s = self.server.lock().unwrap_or_else(|e| e.into_inner());
        s.take();
    }

    /// Starts llama-server if it is not running, and waits until the model is loaded, or
    /// until `stopped`.
    pub fn start(&self, stopped: &dyn Fn() -> bool) -> anyhow::Result<()> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(self.busy.clone(), self.last_used.clone());
        self.port(stopped).map(|_| ())
    }

    /// The port of a running llama-server, started if need be; a failure to start is
    /// kept for self-healing, one that was called off is none.
    fn port(&self, stopped: &dyn Fn() -> bool) -> anyhow::Result<u16> {
        let stops = self.stops.load(Ordering::SeqCst);
        let called_off = || stopped() || self.stops.load(Ordering::SeqCst) != stops;
        let mut started = self.start_server(&called_off);
        if started.is_err() && called_off() {
            return started;
        }
        // Worse than not loading: what did not load cannot be stopped either.
        if started.is_err()
            && let Err(stuck) = self.stuck.check()
        {
            started = Err(stuck);
        }
        let mut last = self.last_error.lock().unwrap_or_else(|e| e.into_inner());
        match &started {
            Ok(_) => *last = None,
            Err(e) => *last = Some(format!("{e:#}")),
        }
        started
    }

    fn start_server(&self, called_off: &dyn Fn() -> bool) -> anyhow::Result<u16> {
        let mut s = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(server) = s.as_mut() {
            match server.process.ended()? {
                None => return Ok(server.port),
                Some(status) => {
                    tracing::warn!(%status, "llama-server had stopped; starting it again");
                    *s = None;
                }
            }
        }
        self.stuck.check()?;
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
            .args(["-c", &(slots * self.context()).to_string()])
            .args(["--cache-ram", &prompt_cache_mib(total_memory()).to_string()])
            .args([
                "-ngl",
                if self.cpu_only.load(Ordering::SeqCst) {
                    "0"
                } else {
                    "99"
                },
                "--jinja",
            ])
            .args(&self.extra)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .with_context(|| format!("starting {}", self.program.display()))?;
        let mut server = Server {
            process: child::Server::new(child, self.stuck.clone()),
            port,
        };
        let started = Instant::now();
        let http = reqwest::Client::new();
        let handle = tokio::runtime::Handle::current();
        loop {
            if let Some(status) = server.process.ended()? {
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
            if called_off() {
                bail!("stopped before the model was loaded");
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
        let port = self.port(stopped)?;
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

/// The `data:` lines of server-sent events, from bytes as they arrive.
#[derive(Debug, Default)]
pub struct SseLines {
    buffer: Vec<u8>,
}

impl SseLines {
    /// The complete `data:` payloads in what came so far.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut out = vec![];
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if let Some(data) = line.strip_prefix("data:") {
                out.push(data.trim_start().to_owned());
            }
        }
        out
    }
}

/// A streamed chat answer put back together: the message llama-server would have given
/// without streaming (spec 0033).
#[derive(Debug, Default)]
pub struct Assembler {
    id: Option<Value>,
    created: Option<Value>,
    model: Option<Value>,
    content: String,
    reasoning: String,
    /// By index: id, name, arguments.
    calls: Vec<(String, String, String)>,
    finish: Option<Value>,
    usage: Option<Value>,
    timings: Option<Value>,
}

impl Assembler {
    /// Takes one chunk; answers its text pieces (`content`, `reasoning_content`), for the
    /// coordinator.
    pub fn add(&mut self, chunk: &Value) -> Vec<Value> {
        for (key, slot) in [
            ("id", &mut self.id),
            ("created", &mut self.created),
            ("model", &mut self.model),
        ] {
            if slot.is_none() {
                *slot = chunk.get(key).cloned();
            }
        }
        if let Some(u) = chunk.get("usage").filter(|u| !u.is_null()) {
            self.usage = Some(u.clone());
        }
        if let Some(t) = chunk.get("timings") {
            self.timings = Some(t.clone());
        }
        let mut pieces = vec![];
        let Some(choice) = chunk.pointer("/choices/0") else {
            return pieces;
        };
        if let Some(f) = choice.get("finish_reason").filter(|f| !f.is_null()) {
            self.finish = Some(f.clone());
        }
        let Some(delta) = choice.get("delta") else {
            return pieces;
        };
        for (key, text) in [
            ("content", &mut self.content),
            ("reasoning_content", &mut self.reasoning),
        ] {
            if let Some(t) = delta
                .get(key)
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                text.push_str(t);
                pieces.push(json!({ key: t }));
            }
        }
        for call in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            while self.calls.len() <= index {
                self.calls.push(Default::default());
            }
            let slot = &mut self.calls[index];
            if let Some(id) = call.get("id").and_then(Value::as_str) {
                slot.0 = id.to_owned();
            }
            if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                slot.1.push_str(name);
            }
            if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                slot.2.push_str(args);
            }
        }
        pieces
    }

    /// The whole answer, as a non-streamed `chat.completion`.
    pub fn finish(self) -> anyhow::Result<Value> {
        let mut message = json!({ "role": "assistant" });
        message["content"] = if self.content.is_empty() && !self.calls.is_empty() {
            Value::Null
        } else {
            json!(self.content)
        };
        if !self.reasoning.is_empty() {
            message["reasoning_content"] = json!(self.reasoning);
        }
        if !self.calls.is_empty() {
            message["tool_calls"] = self
                .calls
                .into_iter()
                .map(|(id, name, arguments)| {
                    json!({"id": id, "type": "function",
                           "function": {"name": name, "arguments": arguments}})
                })
                .collect();
        }
        let mut answer = json!({
            "id": self.id.unwrap_or(json!("chatcmpl-swarm")),
            "object": "chat.completion",
            "created": self.created.unwrap_or(json!(0)),
            "model": self.model.unwrap_or(json!("")),
            "choices": [{"index": 0, "message": message,
                         "finish_reason": self.finish.unwrap_or(json!("stop"))}],
        });
        if let Some(u) = self.usage {
            answer["usage"] = u;
        }
        if let Some(t) = self.timings {
            answer["timings"] = t;
        }
        Ok(answer)
    }
}

/// Returns once `stopped` turns true, checking ten times a second.
async fn until(stopped: &dyn Fn() -> bool) {
    while !stopped() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What llama-server streams for a turn that thinks, says a little and calls a tool.
    const STREAM: &str = concat!(
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":null}}],\"created\":7,\"id\":\"chatcmpl-1\",\"model\":\"q\",\"object\":\"chat.completion.chunk\"}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\"Look \"}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\"first.\"}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"content\":\"Let me \"}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"content\":\"look.\"}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"a.py\\\"}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"finish_reason\":\"tool_calls\",\"index\":0,\"delta\":{}}],\"usage\":{\"completion_tokens\":9},\"timings\":{\"predicted_per_second\":31.5}}\n\n",
        "data: [DONE]\n\n",
    );

    #[test]
    fn a_stream_comes_back_as_the_whole_answer_and_its_pieces() {
        let mut lines = SseLines::default();
        let mut answer = Assembler::default();
        let mut pieces = vec![];
        let mut done = false;
        // As the network might cut it: 7 bytes at a time.
        for part in STREAM.as_bytes().chunks(7) {
            for data in lines.push(part) {
                if data == "[DONE]" {
                    done = true;
                    continue;
                }
                pieces.extend(answer.add(&serde_json::from_str(&data).unwrap()));
            }
        }
        assert!(done);
        assert_eq!(
            pieces,
            vec![
                json!({"reasoning_content": "Look "}),
                json!({"reasoning_content": "first."}),
                json!({"content": "Let me "}),
                json!({"content": "look."}),
            ]
        );
        let whole = answer.finish().unwrap();
        assert_eq!(whole["object"], "chat.completion");
        assert_eq!(whole["id"], "chatcmpl-1");
        let message = &whole["choices"][0]["message"];
        assert_eq!(message["content"], "Let me look.");
        assert_eq!(message["reasoning_content"], "Look first.");
        assert_eq!(message["tool_calls"][0]["id"], "call_a");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read_file");
        assert_eq!(
            message["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"a.py\"}"
        );
        assert_eq!(whole["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(whole["timings"]["predicted_per_second"], 31.5);
        assert_eq!(whole["usage"]["completion_tokens"], 9);
    }

    #[test]
    fn only_tool_calls_have_no_text() {
        let mut a = Assembler::default();
        a.add(&json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "id": "c", "function": {"name": "list_files", "arguments": "{}"}}]}}]}));
        let whole = a.finish().unwrap();
        assert!(whole["choices"][0]["message"]["content"].is_null());
        assert_eq!(whole["choices"][0]["finish_reason"], "stop");
    }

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
        let err = tokio::task::spawn_blocking(move || w.start(&|| false))
            .await
            .unwrap()
            .unwrap_err();
        assert!(err.to_string().contains("ended"), "{err:#}");
        let _ = std::fs::remove_file(log);
    }

    /// A llama-server that neither loads nor ends, as one that hangs in the graphics
    /// driver.
    #[cfg(unix)]
    fn hanging(dir: &std::path::Path) -> Writer {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let program = dir.join("llama-server");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let model = Verified {
            model: crate::model::catalog().models[0].clone(),
            path: PathBuf::from("/nonexistent.gguf"),
        };
        Writer::new(model, program, Vec::new(), dir.join("log"))
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_unit_called_off_ends_the_load_and_is_no_fault() {
        let dir = std::env::temp_dir().join(format!("swarm-hang-{}", uuid::Uuid::new_v4()));
        let w = Arc::new(hanging(&dir));
        let started = Instant::now();
        let (error, w) = tokio::task::spawn_blocking(move || {
            let error = w.start(&|| started.elapsed() > Duration::from_millis(300));
            (error.unwrap_err().to_string(), w)
        })
        .await
        .unwrap();
        assert!(error.contains("stopped before"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(w.last_error(), None);

        // The agent leaves while the model loads: it does not wait for the load.
        let loading = tokio::task::spawn_blocking({
            let w = w.clone();
            move || w.start(&|| false)
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        let leaving = Instant::now();
        tokio::task::spawn_blocking(move || w.shutdown())
            .await
            .unwrap();
        assert!(loading.await.unwrap().is_err());
        assert!(leaving.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn earlier_prompts_take_a_sixteenth_of_the_memory() {
        let gib = 1 << 30;
        assert_eq!(prompt_cache_mib(16 * gib), 1024);
        assert_eq!(prompt_cache_mib(4 * gib), 512);
        assert_eq!(prompt_cache_mib(512 * gib), 8192);
        // Unknown.
        assert_eq!(prompt_cache_mib(0), 512);
        assert!(total_memory() > 0);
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
