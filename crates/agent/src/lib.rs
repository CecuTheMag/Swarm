//! Swarm's native agent (spec 0022): the same coordinator, templates and verification
//! as the browser, as a program that stays. This is phase A, step 1–2 of the spec's
//! build order: headless, every core, π on the GPU; the service, the status page,
//! idle telemetry and packaging follow.

pub mod gpu;

use anyhow::bail;
use protocol::{
    Backend, DeviceInfo,
    templates::{ai, nn, pi, pt, tt},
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
}

impl Default for Pins {
    fn default() -> Self {
        let hash = |s: &str| hex::encode(Sha256::digest(s.as_bytes()));
        Self {
            pi: hash(gpu::PI_WGSL),
            pt: hash(include_str!("../../../templates/pt/pt.wgsl")),
            nn: hash(include_str!("../../../templates/nn/nn.wgsl")),
            tt: hash(include_str!("../../../templates/tt/vectors.json")),
        }
    }
}

impl Pins {
    fn get(&self, template: &str) -> Option<&str> {
        match template {
            pi::ID => Some(&self.pi),
            pt::ID => Some(&self.pt),
            nn::ID => Some(&self.nn),
            tt::ID => Some(&self.tt),
            _ => None,
        }
    }
}

/// Computes units on this machine: π on the GPU when it passed its self-check and is
/// free, everything else (and π while the GPU is busy) with the reference kernels on
/// the CPU. Both give the same bits.
pub struct Agent {
    pins: Pins,
    gpu: Option<Mutex<gpu::GpuPi>>,
    fuel: u64,
}

impl Agent {
    pub fn new(gpu: Option<gpu::GpuPi>) -> Self {
        Self {
            pins: Pins::default(),
            gpu: gpu.map(Mutex::new),
            fuel: worker_core::DEFAULT_FUEL,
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
        if let Some(pin) = self.pins.get(id)
            && pin != unit.template.sha256
        {
            return Outcome::failed(format!(
                "template {id} hash mismatch; refusing to run (this agent may be out of date)"
            ));
        }
        if id == pi::ID
            && let Some(gpu) = &self.gpu
            && let Ok(gpu) = gpu.try_lock()
        {
            let on_gpu = serde_json::from_value::<pi::UnitParams>(unit.params.clone())
                .map_err(anyhow::Error::from)
                .and_then(|p| gpu.count_inside(p.seed, p.unit_index, p.samples));
            return match on_gpu {
                Ok(inside) => Outcome::Done(serde_json::json!(pi::UnitOutput { inside })),
                Err(e) => Outcome::failed(format!("{e:#}")),
            };
        }
        worker_core::compute_unit(&unit, self.fuel).into()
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

/// This machine's client id, made once and kept, so its reputation survives restarts.
/// (Spec 0023 L4 replaces it with a key pair.)
pub fn client_id(dir: &Path) -> anyhow::Result<uuid::Uuid> {
    let path = dir.join("client-id");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(id) = text.trim().parse()
    {
        return Ok(id);
    }
    std::fs::create_dir_all(dir)?;
    let id = uuid::Uuid::new_v4();
    std::fs::write(&path, format!("{id}\n"))?;
    Ok(id)
}

#[cfg(test)]
mod tests {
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
        Unit {
            template: TemplateRef {
                id: id.into(),
                version: 1,
                sha256: sha256.into(),
            },
            params,
            input: None,
        }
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
    fn the_client_id_is_kept() {
        let dir = std::env::temp_dir().join(format!("swarm-agent-{}", uuid::Uuid::new_v4()));
        let first = client_id(&dir).unwrap();
        assert_eq!(client_id(&dir).unwrap(), first);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The GPU, where there is one, gives the reference kernel's bits on every vector
    /// and on units across a chunk boundary. Skipped without a GPU, unless
    /// `SWARM_REQUIRE_GPU=1`: CI sets it and runs it on a software Vulkan driver.
    #[test]
    fn gpu_pi_matches_the_reference() {
        let gpu = match gpu::GpuPi::new() {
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
            assert_eq!(gpu.count_inside(seed, unit_index, samples).unwrap(), want);
        }
    }
}
