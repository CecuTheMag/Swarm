//! The owner's tool for signed updates (spec 0022, step 7), in minisign's formats:
//!
//!     cargo run -p agent --example update-key -- generate DIR
//!     cargo run -p agent --example update-key -- sign SECRET_KEY_FILE FILE
//!
//! `generate` writes `update.key` (secret, encrypted with SWARM_UPDATE_PASSWORD) and
//! `update.pub` (the public key; its second line is what SWARM_UPDATE_KEY takes). `sign`
//! writes `FILE.minisig`. The password comes from SWARM_UPDATE_PASSWORD; empty means an
//! unencrypted key, for throwaway test keys only. `minisign -G` and `minisign -S` make
//! the same files.

use std::io::Cursor;
use std::path::Path;

/// The one every installed agent can check; the library's own default is newer.
const ALGORITHM: minisign::KeyAlgorithm = minisign::KeyAlgorithm::Ed25519;

fn password() -> Option<String> {
    std::env::var("SWARM_UPDATE_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["generate", dir] => {
            let dir = Path::new(dir);
            std::fs::create_dir_all(dir)?;
            let (secret, public) = (dir.join("update.key"), dir.join("update.pub"));
            if secret.exists() {
                return Err(format!("{} exists: not overwriting a key", secret.display()).into());
            }
            let pair = match password() {
                Some(p) => minisign::KeyPair::generate_encrypted_keypair(ALGORITHM, Some(p))?,
                None => {
                    eprintln!("SWARM_UPDATE_PASSWORD is empty: an unencrypted key, for tests only");
                    minisign::KeyPair::generate_unencrypted_keypair(ALGORITHM)?
                }
            };
            std::fs::write(&secret, pair.sk.to_box(None)?.to_string())?;
            std::fs::write(&public, pair.pk.to_box()?.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600))?;
            }
            println!("{}", pair.pk.to_base64());
            Ok(())
        }
        ["sign", key, file] => {
            let sk_box = minisign::SecretKeyBox::from_string(&std::fs::read_to_string(key)?)?;
            let sk = match password() {
                Some(p) => sk_box.into_secret_key(Some(p))?,
                None => sk_box.into_unencrypted_secret_key()?,
            };
            let data = std::fs::read(file)?;
            let sig = minisign::sign(None, &sk, Cursor::new(data), None, None)?;
            let out = format!("{file}.minisig");
            std::fs::write(&out, sig.into_string())?;
            println!("{out}");
            Ok(())
        }
        _ => Err("usage: update-key generate DIR | update-key sign SECRET_KEY_FILE FILE".into()),
    }
}
