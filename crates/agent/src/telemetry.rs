//! Idle telemetry (spec 0022): once a minute the agent notes four facts about the
//! computer and adds them into the hour; the coordinator gets the hourly counts. It is
//! off unless the network's administrator turns it on at install (`--telemetry`).
//!
//! The four facts, and nothing else: whether someone used the keyboard or mouse within
//! the idle threshold, how much of the processor the *other* programs used, whether
//! the agent was computing, and whether the computer ran on battery. A minute is idle
//! when nobody had used it and the other programs used under 10 % (see
//! `protocol::HourTelemetry`). Machines off, or the agent not running, add no minutes.

use protocol::{HourTelemetry, MAX_TELEMETRY_HOURS};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use worker_core::TelemetrySource;

/// Other programs' share of the processor under which a minute with nobody at the
/// computer counts as idle.
pub const BUSY_CPU: f32 = 0.10;

/// One minute's facts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Minute {
    /// When it was taken, Unix seconds.
    pub at: i64,
    /// Someone used the keyboard or mouse within the threshold; None when the system
    /// does not say.
    pub in_use: Option<bool>,
    /// The processor share (0–1) of every program but the agent; None when unknown.
    pub others_cpu: Option<f32>,
    pub computing: bool,
    pub on_battery: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Hours {
    /// Finished hours the coordinator has not confirmed, oldest first.
    finished: Vec<HourTelemetry>,
    /// The hour in progress.
    current: Option<HourTelemetry>,
}

/// The hours kept for the coordinator, saved in the state directory after every minute
/// so neither a restart nor days offline lose any (at most two weeks are kept).
#[derive(Debug)]
pub struct Telemetry {
    idle_after_minutes: u16,
    file: PathBuf,
    hours: Mutex<Hours>,
}

impl Telemetry {
    /// Picks up the hours saved in `state` by an earlier run.
    pub fn open(state: &Path, idle_after_minutes: u16) -> Self {
        let file = state.join("telemetry.json");
        let hours = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            idle_after_minutes,
            file,
            hours: Mutex::new(hours),
        }
    }

    /// Adds a minute to its hour, closing the hour before when a new one began.
    pub fn record(&self, m: Minute) {
        let hour = m.at - m.at.rem_euclid(3600);
        let Ok(mut h) = self.hours.lock() else {
            return;
        };
        if let Some(current) = h.current.take() {
            if current.hour == hour {
                h.current = Some(current);
            } else {
                h.finished.push(current);
            }
        }
        let idle_after_minutes = self.idle_after_minutes;
        let current = h.current.get_or_insert(HourTelemetry {
            hour,
            on: 0,
            idle: 0,
            in_use: 0,
            computing: 0,
            on_battery: 0,
            idle_after_minutes,
        });
        // A clock set back could bring more than 60 samples into one hour: keep the
        // counts possible.
        if current.on < 60 {
            current.on += 1;
            current.in_use += u16::from(m.in_use == Some(true));
            current.idle +=
                u16::from(m.in_use == Some(false) && m.others_cpu.is_some_and(|c| c < BUSY_CPU));
            current.computing += u16::from(m.computing);
            current.on_battery += u16::from(m.on_battery);
        }
        let excess = h.finished.len().saturating_sub(MAX_TELEMETRY_HOURS - 1);
        h.finished.drain(..excess);
        self.save(&h);
    }

    fn save(&self, h: &Hours) {
        let tmp = self.file.with_extension("tmp");
        let written = serde_json::to_vec(h)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&tmp, bytes))
            .and_then(|()| std::fs::rename(&tmp, &self.file));
        if let Err(e) = written {
            tracing::warn!("saving telemetry: {e}");
        }
    }
}

impl TelemetrySource for Telemetry {
    fn pending(&self) -> Vec<HourTelemetry> {
        let Ok(h) = self.hours.lock() else {
            return vec![];
        };
        h.finished.iter().chain(&h.current).copied().collect()
    }

    fn stored(&self, through: i64) {
        let Ok(mut h) = self.hours.lock() else {
            return;
        };
        h.finished.retain(|hour| hour.hour > through);
        self.save(&h);
    }
}

/// Reads the processor: the share of all of it used by programs other than this one.
pub struct CpuMeter {
    system: sysinfo::System,
    me: sysinfo::Pid,
}

impl CpuMeter {
    pub fn new() -> Option<Self> {
        let mut system = sysinfo::System::new().ok()?;
        let me = sysinfo::get_current_pid().ok()?;
        system.refresh_cpu_usage();
        Some(Self { system, me })
    }

    /// Since the last call (the first one measures since `new`).
    pub fn others(&mut self) -> Option<f32> {
        self.system.refresh_cpu_usage();
        self.system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[self.me]),
            false,
            sysinfo::ProcessRefreshKind::nothing().with_cpu(),
        );
        let cores = self.system.cpus().len().max(1) as f32;
        // Both in percent: all cores together (0–100), and this process (100 per core).
        let all = self.system.global_cpu_usage() / 100.0;
        let mine = self.system.process(self.me)?.cpu_usage() / 100.0 / cores;
        Some((all - mine).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swarm-telemetry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const H: i64 = 1_765_000_800; // a whole hour

    fn minute(at: i64, in_use: Option<bool>, cpu: Option<f32>, computing: bool) -> Minute {
        Minute {
            at,
            in_use,
            others_cpu: cpu,
            computing,
            on_battery: false,
        }
    }

    #[test]
    fn minutes_add_up_by_the_definition() {
        let dir = scratch();
        let t = Telemetry::open(&dir, 5);
        // Idle and computing; idle; someone at the keyboard; nobody, but busy;
        // nobody, load unknown; input unknown.
        t.record(minute(H + 10, Some(false), Some(0.02), true));
        t.record(minute(H + 70, Some(false), Some(0.09), false));
        t.record(minute(H + 130, Some(true), Some(0.01), false));
        t.record(minute(H + 190, Some(false), Some(0.40), true));
        t.record(minute(H + 250, Some(false), None, false));
        t.record(minute(H + 310, None, Some(0.0), false));
        let [hour] = t.pending()[..] else { panic!() };
        assert_eq!(
            (hour.hour, hour.on, hour.idle, hour.in_use, hour.computing),
            (H, 6, 2, 1, 2)
        );
        assert!(hour.is_consistent());
        assert_eq!(hour.idle_after_minutes, 5);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hours_close_survive_restarts_and_go_once_stored() {
        let dir = scratch();
        let t = Telemetry::open(&dir, 5);
        t.record(minute(H + 3599, Some(false), Some(0.0), false));
        t.record(minute(H + 3600, Some(true), Some(0.0), false));
        t.record(minute(H + 7300, Some(true), Some(0.0), false));
        drop(t);
        let t = Telemetry::open(&dir, 5);
        let hours: Vec<i64> = t.pending().iter().map(|h| h.hour).collect();
        assert_eq!(hours, [H, H + 3600, H + 7200]);
        // The coordinator stored up to the hour in progress: the finished ones go, the
        // one in progress stays to be sent again with more minutes.
        t.stored(H + 7200);
        let hours: Vec<i64> = t.pending().iter().map(|h| h.hour).collect();
        assert_eq!(hours, [H + 7200]);
        assert_eq!(Telemetry::open(&dir, 5).pending().len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn at_most_sixty_minutes_and_two_weeks() {
        let dir = scratch();
        let t = Telemetry::open(&dir, 5);
        for i in 0..90 {
            t.record(minute(H + i, Some(false), Some(0.0), false));
        }
        assert_eq!(t.pending()[0].on, 60);
        for i in 1..(MAX_TELEMETRY_HOURS as i64 + 50) {
            t.record(minute(H + i * 3600, Some(false), Some(0.0), false));
        }
        assert_eq!(t.pending().len(), MAX_TELEMETRY_HOURS);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_meter_reads_the_processor() {
        let mut meter = CpuMeter::new().expect("sysinfo works here");
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let share = meter.others().expect("a reading");
        assert!((0.0..=1.0).contains(&share));
    }
}
