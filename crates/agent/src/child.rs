//! A model's server as a child process, stopped without ever waiting for it forever: one
//! that hangs inside the graphics driver cannot be killed, only left behind (spec 0034).

use anyhow::bail;
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a server may take to load its model: enough for 24 GB at 100 MB/s, and a unit
/// given back after this still has time on another computer.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(240);
/// How long a killed server may take to end.
const END_WITHIN: Duration = Duration::from_secs(5);
/// What the error of a stuck server asks of the person; self-healing knows it by this.
pub const RESTART: &str = "restart the computer";

/// The killed server that has not ended, if there is one.
#[derive(Clone, Default)]
pub struct Stuck(Arc<Mutex<Option<Child>>>);

impl Stuck {
    /// An error while a killed server still holds the graphics driver: another one would
    /// hang the same way.
    pub fn check(&self) -> anyhow::Result<()> {
        let mut stuck = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(child) = stuck.as_mut()
            && child.try_wait()?.is_none()
        {
            bail!(
                "the last model server (process {}) cannot be stopped: the graphics driver does not answer; {RESTART}",
                child.id()
            );
        }
        *stuck = None;
        Ok(())
    }
}

/// A running model server; dropping it stops it.
pub struct Server {
    /// None only while it is dropped.
    child: Option<Child>,
    stuck: Stuck,
}

impl Server {
    pub fn new(child: Child, stuck: Stuck) -> Self {
        Self {
            child: Some(child),
            stuck,
        }
    }

    /// How it ended, if it has.
    pub fn ended(&mut self) -> std::io::Result<Option<ExitStatus>> {
        match self.child.as_mut() {
            Some(child) => child.try_wait(),
            None => Ok(None),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = child.kill();
        let killed = Instant::now();
        while killed.elapsed() < END_WITHIN {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        tracing::error!(
            pid = child.id(),
            "the model server cannot be stopped: the graphics driver does not answer"
        );
        *self.stuck.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    fn sleeper() -> Child {
        Command::new("sleep").arg("60").spawn().unwrap()
    }

    #[test]
    fn a_dropped_server_ends_and_leaves_nothing_stuck() {
        let stuck = Stuck::default();
        let child = sleeper();
        let pid = child.id();
        drop(Server::new(child, stuck.clone()));
        stuck.check().unwrap();
        assert!(!std::path::Path::new(&format!("/proc/{pid}/stat")).exists());
    }

    #[test]
    fn a_server_that_does_not_end_stops_new_ones_until_it_has() {
        // Nothing here can hang in a driver: a living process stands for it.
        let stuck = Stuck::default();
        *stuck.0.lock().unwrap() = Some(sleeper());
        let error = stuck.check().unwrap_err().to_string();
        assert!(error.contains(RESTART), "{error}");
        let mut child = stuck.0.lock().unwrap().take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        *stuck.0.lock().unwrap() = Some(child);
        stuck.check().unwrap();
        assert!(stuck.0.lock().unwrap().is_none());
    }
}
