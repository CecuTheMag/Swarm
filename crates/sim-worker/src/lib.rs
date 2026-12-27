//! Headless simulated worker: speaks the real worker protocol (`worker-core`) and
//! computes units with the CPU reference kernels. Used for tests, load generation and
//! fault injection.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use protocol::{
    Backend, DeviceInfo,
    templates::{ai, asr, chat, code, img, nn, pi, program, pt, pytest, sw, tt},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use worker_core::{Engine, Outcome, Unit};

pub use worker_core::{
    DEFAULT_FUEL, Stats, compute, compute_program, compute_timetable, network, percentile,
    tls_config,
};

#[derive(Debug, Clone)]
pub struct Options {
    /// Coordinator worker endpoint, e.g. `ws://localhost:7700/ws/worker`.
    pub url: String,
    /// Disconnect after this many completed units.
    pub max_units: Option<u32>,
    /// Disconnect once the queue is empty instead of polling.
    pub exit_when_idle: bool,
    /// The client id to report; `None` makes a new one per run.
    pub client_id: Option<Uuid>,
    /// Join this network (its join code) instead of the public one (spec 0010).
    pub join_code: Option<String>,
    /// Fault injection: return wrong results.
    pub cheat: Cheat,
    /// Units kept requested at once; the browser keeps 2–8 in flight.
    pub in_flight: u32,
    /// Units computed at once, as a native agent does on several cores.
    pub parallel: u32,
    /// Prove the device's identity with this key (spec 0023, L4).
    pub device_key: Option<std::sync::Arc<worker_core::DeviceKey>>,
    /// Open the TCP connection here instead of resolving the URL's host. TLS still
    /// uses the host name.
    pub connect_to: Option<SocketAddr>,
    /// Disconnect at this instant.
    pub deadline: Option<Instant>,
    /// Extra time each unit takes, as if on a slower device. Load tests use it to act as
    /// many devices without needing their processors.
    pub delay: Duration,
    /// Whether to run reviewed community programs on the public network (spec 0012).
    pub community: bool,
    /// Work budget of one program unit, roughly in instructions: the browser's time
    /// limit in the interpreter's terms.
    pub fuel: u64,
    /// The GPU buffer to report, as a browser with WebGPU does, so units of language models
    /// that need one come to this worker (spec 0017). None reports no GPU.
    pub gpu_buffer: Option<u64>,
    /// Fault injection: refuse language-model units as a device whose answer to the
    /// model's known question was wrong (spec 0017).
    pub ai_unfit: bool,
    /// PEM certificates of a private CA to trust instead of the public roots, for a
    /// coordinator whose certificate `coordinator tls-init` issued (spec 0023).
    pub ca_pem: Option<Vec<u8>>,
    /// Runs `pytest` units (spec 0025) and says so in `hello`.
    #[cfg(feature = "sandbox")]
    pub python: Option<Arc<sandbox::Python>>,
    /// Writes `code` units for this model, as a device holding it would, without one
    /// (spec 0025): for tests of the coordinator.
    pub writer: Option<(String, Writer)>,
    /// With `writer`: what the device's model says to a chat request, instead of the
    /// stand-in's echo (for tests of a planner, spec 0035). None falls back to the echo.
    pub chat: Option<Chat>,
    /// Holds this image model (spec 0028): draws a sketch of each prompt from its seed,
    /// with this device's own noise in the last bits, as a graphics card would differ.
    pub image_model: Option<String>,
    /// Self-healing's messages (spec 0034): reports to diagnose and incidents to send.
    pub heal: Option<Arc<worker_core::heal::HealDesk>>,
}

#[cfg(feature = "sandbox")]
pub use sandbox::Python;

/// What a simulated device answers for a write unit.
#[derive(Clone)]
pub struct Writer(pub Arc<dyn Fn(&code::UnitParams) -> code::UnitOutput + Send + Sync>);

/// What a simulated device's model says to a chat request: its message's content, or
/// None for the stand-in's own answer.
#[derive(Clone)]
pub struct Chat(pub Arc<ChatFn>);

/// A simulated model's answer to a chat request (see [`Chat`]).
pub type ChatFn = dyn Fn(&serde_json::Value) -> Option<String> + Send + Sync;

impl std::fmt::Debug for Chat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Chat")
    }
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Writer")
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            url: "ws://localhost:7700/ws/worker".into(),
            max_units: None,
            exit_when_idle: false,
            client_id: None,
            cheat: Cheat::Honest,
            join_code: None,
            in_flight: 1,
            parallel: 1,
            device_key: None,
            connect_to: None,
            deadline: None,
            delay: Duration::ZERO,
            community: true,
            fuel: DEFAULT_FUEL,
            gpu_buffer: None,
            ai_unfit: false,
            ca_pem: None,
            #[cfg(feature = "sandbox")]
            python: None,
            writer: None,
            chat: None,
            image_model: None,
            heal: None,
        }
    }
}

/// How a simulated worker cheats (spec 0004 fault injection).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Cheat {
    #[default]
    Honest,
    /// With probability `rate`, a made-up result (different every time).
    Random { rate: f64 },
    /// With probability `rate`, the same wrong result every cheater returns, so
    /// colluding cheaters agree with each other.
    Constant { rate: f64 },
}

impl Cheat {
    /// The result to return in place of the real one, if cheating this time.
    pub fn falsify(self, template_id: &str, params: &Value) -> Option<Value> {
        let constant = match self {
            Self::Honest => return None,
            Self::Random { rate } | Self::Constant { rate } if fastrand::f64() >= rate => {
                return None;
            }
            Self::Random { .. } => false,
            Self::Constant { .. } => true,
        };
        match template_id {
            pi::ID => {
                let samples = params.get("samples")?.as_u64()? as u32;
                let inside = if constant {
                    samples / 2
                } else {
                    fastrand::u32(0..=samples)
                };
                Some(json!({ "inside": inside }))
            }
            // A timetable no school has, with the best cost there is: refused on arrival.
            tt::ID => Some(json!({ "slots": "", "cost": 0 })),
            // No hits at all: passes the form checks, disagrees with honest devices
            // wherever the query aligns with something.
            sw::ID => Some(json!({ "hits": [] })),
            // Every test passed: what a lazy or dishonest checker would claim.
            pytest::ID => Some(json!({
                "results": [{ "name": "test_all", "outcome": "pass", "message": "" }],
                "ended": "exited",
            })),
            program::ID => {
                let output: Vec<u8> = if constant {
                    b"swarm".to_vec()
                } else {
                    (0..16).map(|_| fastrand::u8(..)).collect()
                };
                Some(json!({ "output": STANDARD.encode(output) }))
            }
            pt::ID => {
                let p: pt::UnitParams = serde_json::from_value(params.clone()).ok()?;
                let n = p.w as usize * p.h as usize * 3;
                let rgb: Vec<f32> = (0..n)
                    .map(|_| {
                        if constant {
                            0.25 * p.spp as f32
                        } else {
                            fastrand::f32() * p.spp as f32
                        }
                    })
                    .collect();
                Some(json!({ "rgb": pt::encode_rgb(&rgb) }))
            }
            // A picture of another seed: a plausible image, not this unit's.
            img::ID => {
                let mut p: img::UnitParams = serde_json::from_value(params.clone()).ok()?;
                p.seed = if constant {
                    0
                } else {
                    p.seed + 1 + u64::from(fastrand::u16(..))
                };
                Some(json!({ "png": STANDARD.encode(sketch(&p, 0)) }))
            }
            // Plausible text a liar made up instead of running the model.
            ai::ID | asr::ID => {
                let tokens: Vec<u32> = if constant {
                    vec![42; 3]
                } else {
                    (0..3).map(|_| fastrand::u32(..1000)).collect()
                };
                Some(json!({ "text": "made up", "tokens": tokens, "margins": [1.0, 1.0, 1.0] }))
            }
            nn::ID => {
                // A plausible score and a made-up network: a liar cannot know the
                // digest without training.
                let digest = if constant {
                    "c".repeat(64)
                } else {
                    format!("{:064x}", fastrand::u128(..))
                };
                let correct = if constant {
                    900
                } else {
                    fastrand::u32(0..=1024)
                };
                Some(json!({ "correct": correct, "curve": vec![20_000u32; 16], "digest": digest }))
            }
            _ => None,
        }
    }
}

/// The reference kernels, with this worker's faults on top.
struct Simulated {
    cheat: Cheat,
    ai_unfit: bool,
    fuel: u64,
    #[cfg(feature = "sandbox")]
    python: Option<Arc<sandbox::Python>>,
    writer: Option<Writer>,
    chat: Option<Chat>,
    image_model: Option<String>,
    /// This device's noise, as its graphics card's rounding.
    jitter: u64,
}

/// A picture of `p` as a simulated image model draws it: shapes and colours from the
/// prompt and the seed, so another seed or prompt gives another picture, and `jitter`
/// (a device's own noise, 0 for none) in the last bits of each pixel.
pub fn sketch(p: &img::UnitParams, jitter: u64) -> Vec<u8> {
    let h = Sha256::digest(format!("{}\n{}", p.prompt, p.seed).as_bytes());
    let (w, hh) = (p.width, p.height);
    let circles: Vec<(i64, i64, i64, [u8; 3])> = (0..4)
        .map(|i| {
            let b = &h[i * 6..i * 6 + 6];
            (
                i64::from(b[0]) * i64::from(w) / 256,
                i64::from(b[1]) * i64::from(hh) / 256,
                i64::from(w / 8) + i64::from(b[2]) * i64::from(w) / 1024,
                [b[3], b[4], b[5]],
            )
        })
        .collect();
    let mut noise = jitter.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut data = Vec::with_capacity((w * hh * 3) as usize);
    for y in 0..hh {
        for x in 0..w {
            let mut px = [
                (u32::from(h[24]) * x / w) as u8,
                (u32::from(h[25]) * y / hh) as u8,
                h[26] / 2,
            ];
            for (cx, cy, r, c) in &circles {
                let (dx, dy) = (i64::from(x) - cx, i64::from(y) - cy);
                if dx * dx + dy * dy < r * r {
                    px = *c;
                }
            }
            if jitter != 0 {
                for v in &mut px {
                    noise ^= noise << 13;
                    noise ^= noise >> 7;
                    noise ^= noise << 17;
                    *v = v.saturating_add((noise % 3) as u8);
                }
            }
            data.extend_from_slice(&px);
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, hh);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let mut writer = e.write_header().expect("a PNG header");
        writer.write_image_data(&data).expect("PNG data");
    }
    out
}

impl Engine for Simulated {
    fn compute(&self, unit: Unit) -> Outcome {
        if unit.template.id == ai::ID && self.ai_unfit {
            return Outcome::Failed {
                reason: "the model's check came out wrong on this device".into(),
                unfit: true,
            };
        }
        if let Some(fake) = self.cheat.falsify(&unit.template.id, &unit.params) {
            return Outcome::Done(fake);
        }
        if unit.template.id == img::ID {
            let Ok(p) = serde_json::from_value::<img::UnitParams>(unit.params.clone()) else {
                return Outcome::failed("invalid image params");
            };
            if self.image_model.as_deref() != Some(p.model.as_str()) {
                return Outcome::failed("no such image model on this device");
            }
            return Outcome::Done(json!({ "png": STANDARD.encode(sketch(&p, self.jitter)) }));
        }
        if unit.template.id == chat::ID {
            if self.writer.is_none() {
                return Outcome::failed("no model on this device");
            }
            let answer = match self.chat.as_ref().and_then(|c| (c.0)(&unit.params)) {
                Some(content) => json!({"id": "chatcmpl-sim", "object": "chat.completion",
                    "created": 0, "model": unit.params["model"], "choices": [{"index": 0,
                    "message": {"role": "assistant", "content": content},
                    "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}}),
                None => chat_answer(&unit.params),
            };
            // As a streaming model writes (spec 0033): the text in pieces, a moment apart,
            // before the whole answer.
            if let Some(partials) = &unit.partials
                && let Some(text) = answer
                    .pointer("/choices/0/message/content")
                    .and_then(|c| c.as_str())
            {
                for word in text.split_inclusive(' ') {
                    partials.send(serde_json::json!({ "content": word }));
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
            }
            return Outcome::Done(answer);
        }
        if unit.template.id == code::ID {
            let Some(writer) = &self.writer else {
                return Outcome::failed("no model on this device");
            };
            return match serde_json::from_value::<code::UnitParams>(unit.params) {
                Ok(p) => {
                    Outcome::Done(serde_json::to_value((writer.0)(&p)).expect("outputs serialise"))
                }
                Err(e) => Outcome::failed(e),
            };
        }
        #[cfg(feature = "sandbox")]
        if unit.template.id == pytest::ID {
            let Some(python) = &self.python else {
                return Outcome::failed("no sandbox on this device");
            };
            return match serde_json::from_value::<pytest::Task>(unit.params) {
                Ok(task) => match sandbox::check_task(python, &task) {
                    Ok(out) => Outcome::Done(serde_json::to_value(out).expect("outputs serialise")),
                    Err(e) => Outcome::failed(format!("{e:#}")),
                },
                Err(e) => Outcome::failed(e),
            };
        }
        // A stand-in's transcript: a pure function of the piece, as its answers are.
        if unit.template.id == asr::ID {
            return match serde_json::from_value::<asr::UnitParams>(unit.params) {
                Ok(p) => Outcome::Done(json!(stand_in_answer(&ai::UnitParams {
                    model: p.model,
                    prompt: format!("{} {}", p.language, p.audio),
                    system: None,
                    max_new_tokens: 8,
                }))),
                Err(e) => Outcome::failed(format!("invalid unit params: {e}")),
            };
        }
        if unit.template.id == ai::ID {
            return match serde_json::from_value::<ai::UnitParams>(unit.params) {
                Ok(p) => Outcome::Done(
                    serde_json::to_value(stand_in_answer(&p)).expect("outputs serialise"),
                ),
                Err(e) => Outcome::failed(e),
            };
        }
        worker_core::compute_unit(&unit, self.fuel).into()
    }
}

/// CPython for WASI from `dir`, its compiled code cached beside it.
#[cfg(feature = "sandbox")]
pub fn load_python(dir: &std::path::Path) -> anyhow::Result<sandbox::Python> {
    sandbox::Python::load(dir, Some(&dir.join("compiled")))
}

/// What a simulated device with a model answers a chat request (spec 0027): it runs no
/// model, so it echoes the last message; given tools, it first calls the first of them
/// once, as a model that wants to look before it answers. In llama-server's shape.
pub fn chat_answer(request: &serde_json::Value) -> serde_json::Value {
    // As llama-server refuses a setting the model's chat template does not have.
    if let Some(effort) = request["reasoning_effort"].as_str()
        && !["low", "high", "xhigh"].contains(&effort)
    {
        return json!({"status": 400, "error": {"code": 400, "type": "invalid_request_error",
            "message": format!("reasoning_effort \"{effort}\" is not supported by the chat template, supported levels: low, high, xhigh")}});
    }
    let messages = request["messages"].as_array();
    // Asked to diagnose a fault (spec 0034): the first action the instructions allow, as
    // a model that follows them would.
    if let Some(system) = messages
        .and_then(|m| m.first())
        .and_then(|m| m["content"].as_str())
        .filter(|s| s.starts_with("You diagnose faults"))
    {
        let action = system
            .lines()
            .find_map(|l| l.strip_prefix("- ")?.split(':').next())
            .unwrap_or("none");
        let content = json!({"cause": "a stand-in's guess", "action": action,
            "explanation": "Устройството-заместител предлага първото позволено действие."})
        .to_string();
        return json!({"id": "chatcmpl-sim", "object": "chat.completion", "created": 0,
            "model": request["model"], "choices": [{"index": 0, "message":
            {"role": "assistant", "content": content}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}});
    }
    let last = messages
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str())
        .unwrap_or("");
    let looked = messages.is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
    let tool = request["tools"].as_array().and_then(|t| t.first());
    let message = match tool.filter(|_| !looked) {
        Some(tool) => json!({"role": "assistant", "content": null, "tool_calls": [{
            "id": "call_sim", "type": "function",
            "function": {"name": tool["function"]["name"], "arguments": "{}"}}]}),
        None => json!({"role": "assistant", "content": format!("echo: {last}")}),
    };
    let finish = if message.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    json!({"id": "chatcmpl-sim", "object": "chat.completion", "created": 0,
           "model": request["model"], "choices": [{"index": 0, "message": message,
           "finish_reason": finish}], "usage": {"prompt_tokens": 1, "completion_tokens": 1,
           "total_tokens": 2}})
}

/// Runs one simulated worker until it is done (see [`Options`]).
pub async fn run(opts: Options) -> anyhow::Result<Stats> {
    #[cfg(feature = "sandbox")]
    let mut capabilities = match opts.python {
        Some(_) => vec![pytest::NEEDS.to_owned()],
        None => Vec::new(),
    };
    #[cfg(not(feature = "sandbox"))]
    let mut capabilities = Vec::new();
    if let Some((model, _)) = &opts.writer {
        capabilities.push(code::needs(model));
    }
    if let Some(model) = &opts.image_model {
        capabilities.push(img::needs(model));
    }
    capabilities.push(protocol::templates::tt::SHIFTS.to_owned());
    let engine = Arc::new(Simulated {
        cheat: opts.cheat,
        ai_unfit: opts.ai_unfit,
        fuel: opts.fuel,
        #[cfg(feature = "sandbox")]
        python: opts.python,
        writer: opts.writer.map(|(_, w)| w),
        chat: opts.chat,
        image_model: opts.image_model,
        jitter: fastrand::u64(1..),
    });
    let mut core = worker_core::Options::new(
        opts.url,
        concat!("sim-worker-", env!("CARGO_PKG_VERSION")),
        DeviceInfo {
            backend: Backend::Native,
            vendor: "cpu".into(),
            architecture: std::env::consts::ARCH.into(),
            max_buffer_size: opts.gpu_buffer,
            capabilities,
        },
    );
    core.max_units = opts.max_units;
    core.exit_when_idle = opts.exit_when_idle;
    core.client_id = opts.client_id;
    core.join_code = opts.join_code;
    core.in_flight = opts.in_flight;
    core.parallel = opts.parallel;
    core.device_key = opts.device_key;
    core.connect_to = opts.connect_to;
    core.deadline = opts.deadline;
    core.delay = opts.delay;
    core.community = opts.community;
    core.ca_pem = opts.ca_pem;
    core.heal = opts.heal;
    worker_core::run(core, engine).await
}

/// What a simulated device answers for a language-model unit. It runs no model: the
/// answer is a pure function of the unit, so honest simulated devices agree with each other
/// as devices running the same model greedily do, and tests of verification, ordering and
/// scheduling need no weights. Browsers compute real answers (spec 0017).
pub fn stand_in_answer(p: &ai::UnitParams) -> ai::UnitOutput {
    let mut h = Sha256::new();
    for part in [
        p.model.as_str(),
        p.system.as_deref().unwrap_or(""),
        &p.prompt,
    ] {
        h.update(part.as_bytes());
        h.update([0]);
    }
    let digest = h.finalize();
    let n = (p.max_new_tokens as usize).min(8);
    let tokens: Vec<u32> = digest
        .chunks_exact(4)
        .take(n)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) % 50_000)
        .collect();
    ai::UnitOutput {
        text: format!("stand-in answer {}", hex_prefix(&digest)),
        margins: vec![1.0; tokens.len()],
        tokens,
    }
}

fn hex_prefix(bytes: &[u8]) -> String {
    bytes.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Convenience for building a path-tracer job body.
pub fn pt_job(width: u32, height: u32, tile: u32, spp: u32, passes: u32, seed: u32) -> Value {
    json!({ "template": pt::ID, "params": {
        "width": width, "height": height, "tile": tile, "spp": spp, "passes": passes, "seed": seed
    } })
}

/// Convenience for building a pi job body.
pub fn pi_job(units: u32, samples_per_unit: u32, seed: u32) -> Value {
    json!({ "template": pi::ID, "params": { "units": units, "samples_per_unit": samples_per_unit, "seed": seed } })
}
