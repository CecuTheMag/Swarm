//! The owner's language model for writing code (spec 0025): a model of
//! `templates/code/catalog.json`, its GGUF files checked against the catalog's hashes.
//! Hashing 20 GB takes a minute or two, so each file's hash is remembered in the state
//! folder with its size and time, and taken again only when either changes.

use anyhow::{Context, bail};
use protocol::templates::code::{Catalog, Model};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const CATALOG_JSON: &str = include_str!("../../../templates/code/catalog.json");

pub fn catalog() -> Catalog {
    serde_json::from_str(CATALOG_JSON).expect("templates/code/catalog.json is valid")
}

/// A model of the catalog on this computer, its files checked.
#[derive(Debug, Clone)]
pub struct Verified {
    pub model: Model,
    /// The first file: the one llama-server loads (it finds the others beside it).
    pub path: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Remembered {
    files: BTreeMap<String, Hashed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Hashed {
    size: u64,
    modified_ns: u128,
    sha256: String,
}

/// Checks `path`, the first file of a catalog model, and the rest beside it.
pub fn verify(state: &Path, path: &Path) -> anyhow::Result<Verified> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("the model's path names a file")?;
    let catalog = catalog();
    let Some(model) = catalog.models.iter().find(|m| m.files[0].name == name) else {
        bail!(
            "{name} is not the first file of a model in the catalog ({})",
            catalog
                .models
                .iter()
                .map(|m| m.files[0].name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    };
    let folder = path.parent().unwrap_or(Path::new("."));
    for file in &model.files {
        check_file(state, &folder.join(&file.name), file.size, &file.sha256)?;
    }
    Ok(Verified {
        model: model.clone(),
        path: folder.join(&model.files[0].name),
    })
}

/// Checks that `p` has `size` bytes and the SHA-256 `sha256`. The hash of a file is
/// remembered in the state folder by its size and time, so a big file is read once.
pub fn check_file(state: &Path, p: &Path, size: u64, sha256: &str) -> anyhow::Result<()> {
    let memo_path = state.join("models.json");
    let mut memo: Remembered = std::fs::read(&memo_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let meta = std::fs::metadata(p).with_context(|| format!("{}", p.display()))?;
    if meta.len() != size {
        bail!(
            "{}: {} bytes, the catalog says {size}",
            p.display(),
            meta.len()
        );
    }
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key = std::path::absolute(p)?.display().to_string();
    let known = memo
        .files
        .get(&key)
        .filter(|h| h.size == meta.len() && h.modified_ns == modified_ns)
        .map(|h| h.sha256.clone());
    let got = match known {
        Some(sha) => sha,
        None => {
            tracing::info!(file = %p.display(), "checking the model's file (once)");
            let sha = sha256_of(p)?;
            memo.files.insert(
                key,
                Hashed {
                    size: meta.len(),
                    modified_ns,
                    sha256: sha.clone(),
                },
            );
            std::fs::create_dir_all(state)?;
            std::fs::write(&memo_path, serde_json::to_vec_pretty(&memo)?)?;
            sha
        }
    };
    if got != sha256 {
        bail!("{}: SHA-256 {got}, not the catalog's", p.display());
    }
    Ok(())
}

fn sha256_of(path: &Path) -> anyhow::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_reads() {
        let c = catalog();
        assert!(!c.models.is_empty());
        assert!(c.retry.contains("{failures}"));
        for m in &c.models {
            assert!(m.files.iter().all(|f| f.sha256.len() == 64));
        }
    }

    #[test]
    fn refuses_files_not_in_the_catalog_or_of_the_wrong_size() {
        let dir = std::env::temp_dir().join(format!("swarm-model-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let other = dir.join("other.gguf");
        std::fs::write(&other, b"GGUF").unwrap();
        assert!(verify(&dir, &other).is_err());
        let first = dir.join(&catalog().models[0].files[0].name);
        std::fs::write(&first, b"GGUF").unwrap();
        let err = verify(&dir, &first).unwrap_err().to_string();
        assert!(err.contains("the catalog says"), "{err}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
