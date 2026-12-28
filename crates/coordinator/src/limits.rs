//! What the system lets this process have.

use rustix::process::{Resource, getrlimit, setrlimit};

/// Far more than one coordinator serves; macOS refuses "unlimited".
const OPEN_FILES: u64 = 200_000;

/// Every device's connection is an open file, and systems (Docker's containers among them)
/// start a program with 1,024 allowed: with a thousand devices the site stops answering. The
/// program may raise that itself, up to the hard limit. Returns the limit it now has.
pub fn raise_open_files() -> rustix::io::Result<u64> {
    let mut limit = getrlimit(Resource::Nofile);
    let wanted = limit.maximum.unwrap_or(OPEN_FILES).min(OPEN_FILES);
    match limit.current {
        Some(current) if current < wanted => {
            limit.current = Some(wanted);
            setrlimit(Resource::Nofile, limit)?;
            Ok(wanted)
        }
        Some(current) => Ok(current),
        None => Ok(u64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_files_reach_what_the_system_allows() {
        let before = getrlimit(Resource::Nofile);
        let limit = raise_open_files().unwrap();
        assert!(limit >= before.maximum.unwrap_or(OPEN_FILES).min(OPEN_FILES));
        assert_eq!(
            getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX),
            limit
        );
    }
}
