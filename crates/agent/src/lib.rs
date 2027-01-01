//! Swarm's native agent (spec 0022): the same coordinator, templates and verification
//! as the browser, as a program that stays. This is phase A, steps 1–2 of the spec's
//! build order: headless, every core, π, the path tracer and the neural sweep on the
//! GPU; the service, the status page, idle telemetry and packaging follow.

pub mod activity;
pub mod check;
pub mod child;
pub mod gpu;
pub mod heal;
pub mod llama;
pub mod model;
pub mod painter;
pub mod probe;
pub mod python;
pub mod rules;
pub mod service;
pub mod sessions;
pub mod status;
pub mod telemetry;
pub mod tray_start;
pub mod update;
pub mod writer;

use anyhow::bail;
use protocol::{
    Backend, DeviceInfo,
    templates::{ai, chat, code, img, nn, pi, pt, pytest, sw, tt},
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use worker_core::{Engine, Outcome, Unit};

/// The public network's worker endpoint.
pub const PUBLIC_URL: &str = "wss://swarmrelay.duckdns.org/ws/worker";

/// The connection rule of spec 0023 (L3): `wss://` only, except to this machine itself.
/// Certificates are always checked; no option turns that off.
pub fn check_url(url: &str) -> anyhow::Result<()> {
    let parsed = url::Url::parse(url).map_err(|e| anyhow::anyhow!("{url:?}: {e}"))?;
    let loopback = match parsed.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    match parsed.scheme() {
        "wss" => Ok(()),
        "ws" if loopback => Ok(()),
        "ws" => bail!(
            "{url}: the agent connects only over wss:// (TLS); plain ws:// is for this \
             machine only"
        ),
        other => bail!("{url}: expected a wss:// address, not {other}://"),
    }
}

/// SHA-256 (hex) of the kernel source each template is pinned to, as the coordinator
/// computes it from the same files (crates/coordinator/src/templates).
pub struct Pins {
    pi: String,
    pt: String,
    nn: String,
    tt: String,
    sw: String,
    pytest: String,
    code: String,
    img: String,
}

impl Default for Pins {
    fn default() -> Self {
        let hash = |s: &str| hex::encode(Sha256::digest(s.as_bytes()));
        Self {
            pi: hash(gpu::PI_WGSL),
            pt: hash(gpu::PT_WGSL),
            nn: hash(gpu::NN_WGSL),
            tt: hash(include_str!("../../../templates/tt/vectors.json")),
            sw: hash(include_str!("../../../templates/sw/vectors.json")),
            pytest: hash(sandbox::RUNTIME_JSON),
            code: hash(model::CATALOG_JSON),
            img: hash(protocol::templates::img::CATALOG),
        }
    }
}

impl Pins {
    /// The version of `template` this agent has, and its hash.
    fn get(&self, template: &str) -> Option<(u32, &str)> {
        Some(match template {
            pi::ID => (pi::VERSION, &self.pi),
            pt::ID => (pt::VERSION, &self.pt),
            nn::ID => (nn::VERSION, &self.nn),
            tt::ID => (tt::VERSION, &self.tt),
            sw::ID => (sw::VERSION, &self.sw),
            pytest::ID => (pytest::VERSION, &self.pytest),
            code::ID => (code::VERSION, &self.code),
            chat::ID => (chat::VERSION, &self.code),
            img::ID => (img::VERSION, &self.img),
            _ => return None,
        })
    }
}

/// Computes units on this machine: π, the path tracer and the neural sweep on the GPU
/// when its kernel passed its check and the GPU is free; everything else, and those
/// while the GPU is busy, with the reference kernels on the CPU. π and the sweep give
/// the same bits either way; path-tracer tiles agree within the coordinator's tolerance.
pub struct Agent {
    pins: Pins,
    gpu: Option<Mutex<gpu::Gpu>>,
    fuel: u64,
    /// The Python sandbox (spec 0025), once it is ready on this computer.
    pub python: python::Ready,
    /// The owner's model for writing code (spec 0025), once its files are checked.
    pub writer: std::sync::OnceLock<std::sync::Arc<writer::Writer>>,
    /// The owner's image model (spec 0028), once its files are checked and sd-server is
    /// here.
    pub painter: std::sync::OnceLock<std::sync::Arc<painter::Painter>>,
    /// The GPU's recent failures, for self-healing (spec 0034).
    pub gpu_faults: heal::GpuFaults,
}

impl Agent {
    pub fn new(gpu: Option<gpu::Gpu>) -> Self {
        Self {
            pins: Pins::default(),
            gpu: gpu.map(Mutex::new),
            fuel: worker_core::DEFAULT_FUEL,
            python: python::Ready::default(),
            writer: std::sync::OnceLock::new(),
            painter: std::sync::OnceLock::new(),
            gpu_faults: heal::GpuFaults::default(),
        }
    }

    /// Stops what the agent started besides itself: llama-server.
    pub fn shutdown(&self) {
        if let Some(w) = self.writer.get() {
            w.shutdown();
        }
        if let Some(p) = self.painter.get() {
            p.shutdown();
        }
    }

    /// What `Hello` says about this machine: its GPU's vendor when π runs there.
    pub fn device_info(&self) -> DeviceInfo {
        let vendor = match &self.gpu {
            Some(gpu) => gpu
                .lock()
                .map(|g| g.info.vendor.clone())
                .unwrap_or_else(|_| "cpu".into()),
            None => "cpu".into(),
        };
        DeviceInfo {
            backend: Backend::Native,
            vendor,
            architecture: std::env::consts::ARCH.into(),
            // No language models yet: reporting a GPU buffer would bring their units.
            max_buffer_size: None,
            // Writing needs the sandbox too: the visible tests run there.
            capabilities: {
                let mut c = match (self.python.get(), self.writer.get()) {
                    (Some(_), Some(w)) => {
                        vec![pytest::NEEDS.to_owned(), code::needs(&w.model.model.id)]
                    }
                    (Some(_), None) => vec![pytest::NEEDS.to_owned()],
                    _ => Vec::new(),
                };
                if let Some(p) = self.painter.get() {
                    c.push(protocol::templates::img::needs(&p.model.id));
                }
                c.push(tt::SHIFTS.to_owned());
                c
            },
        }
    }
}

impl Engine for Agent {
    fn compute(&self, unit: Unit) -> Outcome {
        let id = unit.template.id.as_str();
        if id == ai::ID {
            return Outcome::Failed {
                reason: "this agent runs no language models yet".into(),
                unfit: true,
            };
        }
        let version = unit.template.version;
        if let Some((has, _)) = self.pins.get(id)
            && has != version
        {
            return Outcome::failed(format!(
                "unsupported template {id} v{version}: this agent has v{has} and may be out of date"
            ));
        }
        if let Some((_, pin)) = self.pins.get(id)
            && pin != unit.template.sha256
        {
            return Outcome::failed(format!(
                "template {id} hash mismatch; refusing to run (this agent may be out of date)"
            ));
        }
        if id == chat::ID {
            let Some(writer) = self.writer.get() else {
                return Outcome::failed("no model on this computer");
            };
            if let Err(e) = writer.start(&|| unit.is_stopped()) {
                return Outcome::Failed {
                    reason: format!("{e:#}"),
                    unfit: true,
                };
            }
            return writer
                .answer(&unit.params, unit.partials.as_ref(), &|| unit.is_stopped())
                .into();
        }
        if id == img::ID {
            let Some(painter) = self.painter.get() else {
                return Outcome::failed("no image model on this computer");
            };
            // Its graphics memory taken, or its driver hanging: another device draws it.
            if let Err(e) = painter.start(&|| unit.is_stopped()) {
                return Outcome::Failed {
                    reason: format!("{e:#}"),
                    unfit: true,
                };
            }
            return painter.paint(&unit.params, &|| unit.is_stopped()).into();
        }
        if id == code::ID {
            let (Some(python), Some(writer)) = (self.python.get(), self.writer.get()) else {
                return Outcome::failed("no model or no Python sandbox on this computer");
            };
            // A model that does not load here (its graphics memory taken by a game, say)
            // makes this device unfit for the job: its units go to other writers rather
            // than coming back here until the job fails.
            if let Err(e) = writer.start(&|| unit.is_stopped()) {
                return Outcome::Failed {
                    reason: format!("{e:#}"),
                    unfit: true,
                };
            }
            let write = || -> anyhow::Result<serde_json::Value> {
                let p: code::UnitParams = serde_json::from_value(unit.params.clone())?;
                Ok(serde_json::to_value(
                    writer.write(python, &p, &|| unit.is_stopped())?,
                )?)
            };
            return write().into();
        }
        if id == pytest::ID {
            return match self.python.get() {
                Some(python) => python::check(python, &unit.params).into(),
                None => Outcome::failed("the Python sandbox is not ready on this computer"),
            };
        }
        if let Some(gpu) = &self.gpu
            && !self.gpu_faults.is_off()
            && let Ok(gpu) = gpu.try_lock()
            && let Some(on_gpu) = on_gpu(&gpu, &unit)
        {
            let on_gpu = if self.gpu_faults.chaos() {
                Err(anyhow::anyhow!("chaos: this GPU unit was made to fail"))
            } else {
                on_gpu
            };
            match on_gpu {
                Ok(output) => return Outcome::Done(output),
                // Not the unit's fault but the card's (spec 0034): noted for the healer,
                // and the unit is computed again on the CPU at once.
                Err(e) if !unit.is_stopped() => {
                    tracing::warn!(
                        template = id,
                        "the GPU failed a unit; computing it on the CPU: {e:#}"
                    );
                    self.gpu_faults.note(format!("{e:#}"));
                }
                Err(e) => return Outcome::failed(format!("{e:#}")),
            }
        }
        match id {
            pi::ID | pt::ID => on_cpu_in_pieces(&unit).into(),
            _ => worker_core::compute_unit(&unit, self.fuel).into(),
        }
    }
}

/// π and the path tracer on the CPU in pieces, so a unit stops soon after its session
/// ends (the user came back). The pieces add up to the reference's exact answer.
fn on_cpu_in_pieces(unit: &Unit) -> anyhow::Result<serde_json::Value> {
    let stopped = || -> anyhow::Result<()> {
        anyhow::ensure!(!unit.is_stopped(), "stopped");
        Ok(())
    };
    if unit.template.id == pi::ID {
        let p: pi::UnitParams = serde_json::from_value(unit.params.clone())?;
        let mut inside = 0u32;
        let mut start = 0u32;
        while start < p.samples {
            stopped()?;
            let end = start.saturating_add(1 << 22).min(p.samples);
            inside += kernels::pi::count_inside_range(p.seed, p.unit_index, start, end);
            start = end;
        }
        return Ok(serde_json::to_value(pi::UnitOutput { inside })?);
    }
    let p: pt::UnitParams = serde_json::from_value(unit.params.clone())?;
    let tile = kernels::pt::TileParams {
        width: p.width,
        height: p.height,
        x: p.x,
        y: p.y,
        w: p.w,
        h: p.h,
        spp: p.spp,
        pass: p.pass,
        seed: p.seed,
    };
    let row = p.w as usize * 3;
    let mut rgb = vec![0.0; row * p.h as usize];
    for (y, out) in rgb.chunks_exact_mut(row).enumerate() {
        stopped()?;
        kernels::pt::render_rows(&tile, y as u32, y as u32 + 1, out);
    }
    Ok(serde_json::to_value(pt::UnitOutput {
        rgb: pt::encode_rgb(&rgb),
    })?)
}

/// The unit computed on `gpu`, or None when its template does not run there.
fn on_gpu(gpu: &gpu::Gpu, unit: &Unit) -> Option<anyhow::Result<serde_json::Value>> {
    fn params<T: serde::de::DeserializeOwned>(v: &serde_json::Value) -> anyhow::Result<T> {
        Ok(serde_json::from_value(v.clone())?)
    }
    fn output<T: serde::Serialize>(v: anyhow::Result<T>) -> anyhow::Result<serde_json::Value> {
        v.and_then(|o| Ok(serde_json::to_value(o)?))
    }
    match unit.template.id.as_str() {
        pi::ID => {
            let p: pi::UnitParams = match params(&unit.params) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let inside = gpu.count_inside(p.seed, p.unit_index, p.samples, &unit.stopped)?;
            Some(output(inside.map(|inside| pi::UnitOutput { inside })))
        }
        pt::ID => {
            let p: pt::UnitParams = match params(&unit.params) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let rgb = gpu.render_tile(&p, &unit.stopped)?;
            Some(output(rgb.map(|rgb| pt::UnitOutput {
                rgb: pt::encode_rgb(&rgb),
            })))
        }
        nn::ID => {
            let p: nn::UnitParams = match params(&unit.params) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            Some(output(gpu.train(&p, &unit.stopped)?))
        }
        sw::ID => {
            let database = unit.input.as_deref()?;
            let u = match worker_core::alignment_unit(database, &unit.params) {
                Ok(u) => u,
                Err(e) => return Some(Err(e)),
            };
            let hits = gpu.search_alignment(
                u.alphabet,
                &u.query,
                u.first,
                &u.targets(),
                u.top,
                &unit.stopped,
            )?;
            Some(hits.and_then(worker_core::alignment_output))
        }
        _ => None,
    }
}

/// Where the agent keeps its state (`SWARM_AGENT_STATE`, or the system's place for
/// application data).
pub fn state_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("SWARM_AGENT_STATE").filter(|d| !d.is_empty()) {
        return Ok(dir.into());
    }
    let var = |name| std::env::var_os(name).filter(|v: &std::ffi::OsString| !v.is_empty());
    let base = if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/state")))
    };
    match base {
        Some(base) => Ok(base.join("swarm-agent")),
        None => bail!("no place for the agent's state: set SWARM_AGENT_STATE"),
    }
}

/// Where an agent installed for the whole computer keeps its state (spec 0051): a folder
/// `install --machine` leaves to administrators and the agent alone. Windows only.
pub fn machine_state_dir() -> anyhow::Result<PathBuf> {
    if !cfg!(windows) {
        bail!("installing for the whole computer is for Windows");
    }
    match std::env::var_os("ProgramData").filter(|v| !v.is_empty()) {
        Some(base) => Ok(PathBuf::from(base).join("swarm-agent")),
        None => bail!("Windows does not say where ProgramData is"),
    }
}

/// This device's identity (spec 0023, L4): its key, made once and kept in `device.key`
/// (readable by this user only), and the id it had before keys (`client-id`), if any,
/// which the coordinator binds to the key on the first proof so its reputation carries
/// over. A new installation has no such id: the coordinator derives one from the key.
pub struct Identity {
    pub key: std::sync::Arc<worker_core::DeviceKey>,
    pub earlier_id: Option<uuid::Uuid>,
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let key = worker_core::DeviceKey::load_or_create(&dir.join("device.key"))?;
        let earlier_id = std::fs::read_to_string(dir.join("client-id"))
            .ok()
            .and_then(|t| t.trim().parse().ok());
        Ok(Self {
            key: std::sync::Arc::new(key),
            earlier_id,
        })
    }

    /// The id the coordinator knows this device by.
    pub fn id(&self) -> uuid::Uuid {
        self.earlier_id.unwrap_or_else(|| self.key.device_id())
    }
}

#[cfg(test)]
mod tests {
    /// Every file the agent pins is embedded with LF line endings, whatever the checkout
    /// did: the pins are hashes of the bytes, and the coordinator's are of LF files, so a
    /// CRLF checkout (git on Windows) would build an agent that refuses every unit.
    #[test]
    fn pinned_files_have_unix_line_endings() {
        for (name, text) in [
            ("pi.wgsl", gpu::PI_WGSL),
            ("pt.wgsl", gpu::PT_WGSL),
            ("nn.wgsl", gpu::NN_WGSL),
            ("sw.wgsl", gpu::SW_WGSL),
            (
                "tt/vectors.json",
                include_str!("../../../templates/tt/vectors.json"),
            ),
            (
                "sw/vectors.json",
                include_str!("../../../templates/sw/vectors.json"),
            ),
            ("pytest/runtime.json", sandbox::RUNTIME_JSON),
            ("code/catalog.json", model::CATALOG_JSON),
        ] {
            assert!(!text.contains('\r'), "{name} has CR line endings");
        }
    }

    use super::*;
    use protocol::TemplateRef;
    use serde_json::json;

    #[test]
    fn connects_over_tls_except_to_this_machine() {
        assert!(check_url("wss://swarm.example/ws/worker").is_ok());
        assert!(check_url(PUBLIC_URL).is_ok());
        assert!(check_url("ws://localhost:7700/ws/worker").is_ok());
        assert!(check_url("ws://127.0.0.1:7700/ws/worker").is_ok());
        assert!(check_url("ws://[::1]:7700/ws/worker").is_ok());
        assert!(check_url("ws://swarm.example/ws/worker").is_err());
        assert!(check_url("ws://192.168.1.5:7780/ws/worker").is_err());
        assert!(check_url("ws://localhost.evil.example/ws/worker").is_err());
        assert!(check_url("https://swarm.example/ws/worker").is_err());
        assert!(check_url("not a url").is_err());
    }

    fn unit(id: &str, sha256: &str, params: serde_json::Value) -> Unit {
        Unit::new(
            TemplateRef {
                id: id.into(),
                version: 1,
                sha256: sha256.into(),
            },
            params,
            None,
        )
    }

    #[test]
    fn pins_refuse_a_kernel_they_do_not_know() {
        let agent = Agent::new(None);
        let params = json!({ "seed": 42, "unit_index": 0, "samples": 65536 });
        let pin = agent.pins.pi.clone();
        assert_eq!(
            agent.compute(unit(pi::ID, &pin, params.clone())),
            Outcome::Done(json!({ "inside": 51425 }))
        );
        assert!(matches!(
            agent.compute(unit(pi::ID, "0000", params)),
            Outcome::Failed { unfit: false, .. }
        ));
        assert!(matches!(
            agent.compute(unit(ai::ID, "x", json!({}))),
            Outcome::Failed { unfit: true, .. }
        ));
    }

    /// The pins are the hashes the coordinator assigns with.
    #[test]
    fn pins_match_the_kernel_files() {
        let pins = Pins::default();
        let file = |p: &str| {
            let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(p)).unwrap();
            hex::encode(Sha256::digest(bytes))
        };
        assert_eq!(pins.pi, file("../../templates/pi/pi.wgsl"));
        assert_eq!(pins.pt, file("../../templates/pt/pt.wgsl"));
        assert_eq!(pins.nn, file("../../templates/nn/nn.wgsl"));
        assert_eq!(pins.tt, file("../../templates/tt/vectors.json"));
    }

    #[test]
    fn the_identity_is_kept_and_the_key_is_private() {
        let dir = std::env::temp_dir().join(format!("swarm-agent-{}", uuid::Uuid::new_v4()));
        // A new installation: the key's id.
        let first = Identity::load_or_create(&dir).unwrap();
        assert!(first.earlier_id.is_none());
        assert!(protocol::is_key_derived(first.id()));
        let again = Identity::load_or_create(&dir).unwrap();
        assert_eq!(again.id(), first.id());
        assert_eq!(again.key.public_key(), first.key.public_key());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("device.key"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // An installation from before keys keeps its id, now with a key.
        let earlier = uuid::Uuid::new_v4();
        std::fs::write(dir.join("client-id"), format!("{earlier}\n")).unwrap();
        let upgraded = Identity::load_or_create(&dir).unwrap();
        assert_eq!(upgraded.id(), earlier);
        assert_eq!(upgraded.key.public_key(), first.key.public_key());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The GPU, where there is one, passes every kernel's check, and gives the
    /// reference kernels' answers on units the vectors do not cover: π across a chunk
    /// boundary (to the bit), a path-tracer tile over several dispatches (within the
    /// coordinator's tolerance) and a network over several submissions (to the bit).
    /// Skipped without a GPU, unless `SWARM_REQUIRE_GPU=1`: CI sets it and runs it on a
    /// software Vulkan driver.
    #[test]
    fn gpu_kernels_match_the_reference() {
        let gpu = match gpu::Gpu::new() {
            Ok(gpu) => gpu,
            Err(e) if std::env::var("SWARM_REQUIRE_GPU").is_ok_and(|v| v == "1") => {
                panic!("SWARM_REQUIRE_GPU=1 but no GPU passed its check: {e:#}")
            }
            Err(e) => {
                eprintln!("no GPU here ({e:#}); skipping");
                return;
            }
        };
        eprintln!("GPU: {} ({})", gpu.info.name, gpu.info.backend);
        assert_eq!(
            gpu.templates(),
            [pi::ID, pt::ID, nn::ID, sw::ID],
            "every kernel passes"
        );
        for (seed, unit_index, samples) in [
            (1, 2, 1),
            (7, 3, (1 << 22) - 1),
            (7, 3, 1 << 22),
            (7, 3, (1 << 22) + 1),
            (u32::MAX, u32::MAX, 3 << 21),
        ] {
            let want = kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            });
            assert_eq!(
                gpu.count_inside(seed, unit_index, samples, &Default::default())
                    .unwrap()
                    .unwrap(),
                want
            );
        }

        // 32×24 pixels at 256 paths each: four dispatches.
        let tile = pt::UnitParams {
            width: 320,
            height: 240,
            x: 64,
            y: 96,
            w: 32,
            h: 24,
            spp: 256,
            pass: 3,
            seed: 11,
        };
        let mut want = vec![0.0; 32 * 24 * 3];
        kernels::pt::render_tile(
            &kernels::pt::TileParams {
                width: tile.width,
                height: tile.height,
                x: tile.x,
                y: tile.y,
                w: tile.w,
                h: tile.h,
                spp: tile.spp,
                pass: tile.pass,
                seed: tile.seed,
            },
            &mut want,
        );
        let got = gpu
            .render_tile(&tile, &Default::default())
            .unwrap()
            .unwrap();
        assert!(
            pt::tiles_agree(&got, &want),
            "the GPU tile is not the reference's"
        );

        // 45 steps: three submissions, the last one short.
        let net: nn::UnitParams = serde_json::from_value(json!({
            "dataset": "glyphs", "config": 0, "hidden": 12, "layers": 2, "lr_q16": 9000,
            "batch_log2": 5, "steps": 45, "seed": 77
        }))
        .unwrap();
        let (want, _) = worker_core::network::train_unit(&net).unwrap();
        assert_eq!(gpu.train(&net, &Default::default()).unwrap().unwrap(), want);
    }

    /// Sequence alignment on the GPU equals the CPU kernel on units the vectors do not
    /// cover: hundreds of random sequences of every length (some longer than one
    /// dispatch's slice), DNA and protein, related and not, many hits tied. Skipped
    /// without a GPU, as above. Prints the speed of both.
    #[test]
    fn gpu_alignment_matches_the_cpu() {
        let Ok(gpu) = gpu::Gpu::new() else {
            assert!(
                !std::env::var("SWARM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "SWARM_REQUIRE_GPU=1 but no GPU"
            );
            return;
        };
        use kernels::sw::{Alphabet, PROTEIN_LETTERS, search};
        let mut state = 0x9e37_79b9u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for (alphabet, letters) in [
            (Alphabet::Dna, &b"ACGTN"[..]),
            (Alphabet::Protein, &PROTEIN_LETTERS[..]),
        ] {
            for query_len in [1usize, 37, 400, 2500] {
                let mut rand_seq = |n: usize| -> Vec<u8> {
                    (0..n)
                        .map(|_| letters[next() as usize % letters.len()])
                        .collect()
                };
                let query = rand_seq(query_len);
                let mut targets: Vec<Vec<u8>> = (0..300)
                    .map(|k| {
                        let n = [1usize, 5, 80, 700, 3000][k % 5] + (k * 13) % 50;
                        rand_seq(n)
                    })
                    .collect();
                // Some contain the query, so the best hits tie exactly.
                for k in [3usize, 150, 151] {
                    targets[k] = [rand_seq(20), query.clone(), rand_seq(20)].concat();
                }
                let q = alphabet.encode(&query);
                let encoded: Vec<Vec<u8>> = targets.iter().map(|t| alphabet.encode(t)).collect();
                let refs: Vec<&[u8]> = encoded.iter().map(Vec::as_slice).collect();
                let cells: u64 = refs.iter().map(|t| (t.len() * q.len()) as u64).sum();
                let t0 = std::time::Instant::now();
                let cpu = search(alphabet, &q, 1000, &refs, 50);
                let cpu_s = t0.elapsed().as_secs_f64();
                let t0 = std::time::Instant::now();
                let on_gpu = gpu
                    .search_alignment(alphabet, &q, 1000, &refs, 50, &Default::default())
                    .unwrap()
                    .unwrap();
                let gpu_s = t0.elapsed().as_secs_f64();
                assert_eq!(on_gpu, cpu, "{alphabet:?}, query of {query_len}");
                eprintln!(
                    "{alphabet:?} query {query_len}: {cells} cells, CPU {:.0} M/s (one core), GPU {:.0} M/s",
                    cells as f64 / cpu_s / 1e6,
                    cells as f64 / gpu_s / 1e6
                );
            }
        }
    }
}
