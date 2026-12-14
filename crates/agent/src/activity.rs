//! What this computer did, hour by hour (spec 0030): units the coordinator acknowledged,
//! of those accepted, and the time spent computing them. Kept in `activity.json` in the
//! state directory for [`KEEP_DAYS`] days, with totals since the agent was installed, so
//! the app can draw the last day and the last month across restarts.
//!
//! The ledger adds up the worker's cumulative counters (`worker_core::Progress`), so no
//! unit is missed however many finish between two looks.

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
};
use worker_core::Progress;

/// How long hours are kept.
pub const KEEP_DAYS: i64 = 30;

/// One hour's counts, or a total.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub units: u64,
    pub accepted: u64,
    pub compute_ms: u64,
}

impl Counts {
    fn add(&mut self, other: Counts) {
        self.units += other.units;
        self.accepted += other.accepted;
        self.compute_ms += other.compute_ms;
    }

    fn is_empty(&self) -> bool {
        self.units == 0 && self.compute_ms == 0
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    /// Hour start (Unix seconds) → that hour's counts; hours with nothing are left out.
    hours: BTreeMap<i64, Counts>,
    total: Counts,
    /// When the first unit was counted, Unix seconds.
    since: Option<i64>,
}

/// The ledger as the app reads it (`GET /activity`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// Hours with something in them, oldest first.
    pub hours: Vec<Hour>,
    pub total: Counts,
    pub since: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Hour {
    /// The hour's start, Unix seconds.
    pub hour: i64,
    #[serde(flatten)]
    pub counts: Counts,
}

#[derive(Debug)]
pub struct Activity {
    file: PathBuf,
    saved: Mutex<Saved>,
    /// The progress counters already added, as last read.
    seen: Mutex<Counts>,
}

impl Activity {
    /// Picks up the ledger an earlier run saved in `state`.
    pub fn open(state: &Path) -> Self {
        let file = state.join("activity.json");
        let saved = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            file,
            saved: Mutex::new(saved),
            seen: Mutex::new(Counts::default()),
        }
    }

    /// Adds what the worker finished since the last call into the hour of `now` (Unix
    /// seconds) and saves the ledger when anything changed.
    pub fn absorb(&self, progress: &Progress, now: i64) -> std::io::Result<()> {
        let current = Counts {
            units: progress.completed.load(Ordering::Relaxed),
            accepted: progress.accepted.load(Ordering::Relaxed),
            compute_ms: progress.compute_ms.load(Ordering::Relaxed),
        };
        let delta = {
            let Ok(mut seen) = self.seen.lock() else {
                return Ok(());
            };
            let d = Counts {
                units: current.units.saturating_sub(seen.units),
                accepted: current.accepted.saturating_sub(seen.accepted),
                compute_ms: current.compute_ms.saturating_sub(seen.compute_ms),
            };
            *seen = current;
            d
        };
        if delta.is_empty() {
            return Ok(());
        }
        self.add(delta, now)
    }

    /// Adds `counts` to the hour of `now`, forgets hours older than [`KEEP_DAYS`] and
    /// saves.
    pub fn add(&self, counts: Counts, now: i64) -> std::io::Result<()> {
        let bytes = {
            let Ok(mut s) = self.saved.lock() else {
                return Ok(());
            };
            let hour = now - now.rem_euclid(3600);
            s.hours.entry(hour).or_default().add(counts);
            s.total.add(counts);
            s.since.get_or_insert(now);
            let oldest = hour - KEEP_DAYS * 24 * 3600;
            s.hours.retain(|h, _| *h > oldest);
            serde_json::to_vec(&*s).map_err(std::io::Error::other)?
        };
        // Written beside and renamed, so a crash never leaves half a file.
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &self.file)
    }

    pub fn report(&self) -> Report {
        let Ok(s) = self.saved.lock() else {
            return Report {
                hours: vec![],
                total: Counts::default(),
                since: None,
            };
        };
        Report {
            hours: s
                .hours
                .iter()
                .map(|(&hour, &counts)| Hour { hour, counts })
                .collect(),
            total: s.total,
            since: s.since,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use worker_core::Finished;

    fn unit(p: &Progress, accepted: bool, ms: u64) {
        p.finished(Finished {
            template: "pi".into(),
            at_ms: 0,
            compute_ms: ms,
            accepted,
        });
    }

    fn tempdir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swarm-activity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const T: i64 = 1_765_000_000 - 1_765_000_000 % 3600;

    #[test]
    fn adds_up_the_workers_counters_by_hour() {
        let dir = tempdir();
        let a = Activity::open(&dir);
        let p = Progress::default();
        unit(&p, true, 100);
        unit(&p, false, 50);
        a.absorb(&p, T + 10).unwrap();
        // Nothing new: nothing added.
        a.absorb(&p, T + 20).unwrap();
        unit(&p, true, 30);
        a.absorb(&p, T + 3600 + 5).unwrap();
        let r = a.report();
        assert_eq!(r.hours.len(), 2);
        assert_eq!(r.hours[0].hour, T);
        assert_eq!(
            r.hours[0].counts,
            Counts {
                units: 2,
                accepted: 1,
                compute_ms: 150
            }
        );
        assert_eq!(r.hours[1].hour, T + 3600);
        assert_eq!(r.hours[1].counts.units, 1);
        assert_eq!(r.total.units, 3);
        assert_eq!(r.total.accepted, 2);
        assert_eq!(r.since, Some(T + 10));
    }

    #[test]
    fn survives_a_restart_and_forgets_old_hours_but_not_totals() {
        let dir = tempdir();
        {
            let a = Activity::open(&dir);
            a.add(
                Counts {
                    units: 4,
                    accepted: 4,
                    compute_ms: 1000,
                },
                T,
            )
            .unwrap();
        }
        // A new process: its counters start at zero again.
        let a = Activity::open(&dir);
        assert_eq!(a.report().total.units, 4);
        let p = Progress::default();
        unit(&p, true, 10);
        let later = T + KEEP_DAYS * 24 * 3600 + 7200;
        a.absorb(&p, later).unwrap();
        let r = a.report();
        assert_eq!(r.hours.len(), 1, "the old hour is forgotten");
        assert_eq!(r.hours[0].counts.units, 1);
        assert_eq!(r.total.units, 5, "totals keep it");
        assert_eq!(r.since, Some(T));
    }
}
