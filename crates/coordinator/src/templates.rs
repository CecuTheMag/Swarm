//! Registry of compute templates.
//!
//! A template defines how a job is split into units, what a valid unit output
//! looks like, and how outputs are reduced into the job result. Workers run kernels
//! shipped with the site, or a network's checked program (spec 0012) pinned by its
//! hash; jobs of the other templates carry parameters, never code.

pub mod ai;
pub mod asr;
pub mod chat;
pub mod code;
pub mod img;
pub mod nn;
mod pi;
pub mod program;
pub mod pt;
pub mod pytest;
pub mod sw;
pub mod tt;

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

pub trait Template: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> u32;
    /// Kernel source the worker runs; its hash is pinned in every assignment. None for
    /// programs, whose module comes with the job.
    fn kernel_source(&self) -> Option<&'static str>;
    /// Validates job parameters and returns per-unit parameters in order.
    fn split(&self, params: &Value) -> Result<Vec<Value>, String>;
    /// Checks that `output` is well-formed and plausible for `unit_params`.
    fn validate_output(&self, unit_params: &Value, output: &Value) -> Result<(), String>;
    /// The check applied to every result, which may also read the job's params: a
    /// timetable is re-scored against the school (spec 0013).
    fn check_output(
        &self,
        _job_params: &Value,
        unit_params: &Value,
        output: &Value,
    ) -> Result<(), String> {
        self.validate_output(unit_params, output)
    }
    /// Bytes the units refer to by their SHA-256 instead of carrying them, stored once and
    /// served at `/api/blobs/{sha256}.json` (spec 0013). None for most templates.
    fn blob(&self, _params: &Value) -> Option<Vec<u8>> {
        None
    }
    /// What the job keeps of its parameters: by default all of them. A template whose
    /// parameters carry a large input (spec 0024's database) keeps its hash instead, so
    /// job summaries and every result's check stay small.
    fn stored_params(&self, params: &Value) -> Value {
        params.clone()
    }
    /// The blob (by its SHA-256) that checking a result of this job, or aggregating it,
    /// reads and the template does not hold in memory yet; the coordinator then loads it
    /// and gives it to [`Template::load_blob`]. None for most templates.
    fn needs_blob(&self, _job_params: &Value) -> Option<String> {
        None
    }
    fn load_blob(&self, _sha256: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }
    /// The field of a unit's parameters with the SHA-256 of [`Template::blob`].
    fn blob_field(&self) -> Option<&'static str> {
        None
    }
    /// The largest GPU buffer a device needs for this job's units, or none when any device
    /// can compute them: a language model's weights (spec 0017).
    fn min_gpu_buffer(&self, _params: &Value) -> Option<u64> {
        None
    }
    /// The capability a device needs for this job's units (spec 0025): only devices
    /// that declared it in `hello` get them. None for most templates.
    fn needs(&self, _params: &Value) -> Option<String> {
        None
    }
    /// The quorum of this template's units whatever the network asks, when its results
    /// cannot be compared between devices (a model's writing, spec 0025). The network's
    /// quorum then goes to the follow-up job.
    fn fixed_quorum(&self) -> Option<u32> {
        None
    }
    /// A job to create when one of this template finishes, in the same network: its
    /// template and params (spec 0025: the checks of written code).
    fn follow_up(&self, _job_params: &Value, _result: &Value) -> Option<(&'static str, Value)> {
        None
    }
    /// Whether the job uses something meant only for tests, accepted only where
    /// `SWARM_TEST_MODELS=1` (spec 0017).
    fn test_only(&self, _params: &Value) -> bool {
        false
    }
    /// Whether two valid outputs for the same unit count as the same answer (spec 0004).
    fn agree(&self, unit_params: &Value, a: &Value, b: &Value) -> bool;
    /// Reduces unit outputs (in unit order) into the job result.
    fn aggregate(&self, job_params: &Value, outputs: &[Value]) -> Result<Value, String>;
}

pub struct Registered {
    pub template: &'static dyn Template,
    /// Hash of the kernel source, for templates shipped with the site.
    pub sha256: Option<String>,
}

static REGISTRY: LazyLock<Vec<Registered>> = LazyLock::new(|| {
    let all: [&'static dyn Template; 12] = [
        &pi::Pi,
        &pt::Pt,
        &nn::Nn,
        &program::Program,
        &tt::Tt,
        &ai::Ai,
        &sw::Sw,
        &pytest::Pytest,
        &code::Code,
        &chat::Chat,
        &img::Img,
        &asr::Asr,
    ];
    all.into_iter()
        .map(|template| Registered {
            template,
            sha256: template
                .kernel_source()
                .map(|source| hex::encode(Sha256::digest(source.as_bytes()))),
        })
        .collect()
});

pub fn get(id: &str) -> Option<&'static Registered> {
    REGISTRY.iter().find(|r| r.template.id() == id)
}

/// The id of every kind of job.
pub fn ids() -> Vec<&'static str> {
    REGISTRY.iter().map(|r| r.template.id()).collect()
}

/// Hashes of the kernels shipped with the site today.
pub fn current_hashes() -> Vec<String> {
    REGISTRY.iter().filter_map(|r| r.sha256.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_hashes_are_hex_sha256() {
        for id in [
            "pi", "pt", "nn", "tt", "ai", "sw", "pytest", "code", "chat", "img", "asr",
        ] {
            let sha256 = get(id).unwrap().sha256.clone().unwrap();
            assert_eq!(sha256.len(), 64);
            assert!(sha256.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_eq!(get("program").unwrap().sha256, None);
        assert_eq!(current_hashes().len(), 11);
    }

    #[test]
    fn unknown_template() {
        assert!(get("miner").is_none());
    }
}
