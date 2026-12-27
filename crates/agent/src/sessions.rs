//! Whether anybody uses a computer that many people share (spec 0051). Installed for the
//! whole computer, the agent runs in no one's session, and the system tells about the
//! keyboard and the mouse only inside one. So the tray icon, which runs in every session,
//! says here how long ago its person did something.
//!
//! A report can make the computer busier, never freer: a session that is signed in and
//! does not report counts as in use, a report never takes back an earlier one, and the
//! computer is in use while any session is.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// A session silent for this long counts as in use: its tray icon was ended, or never
/// started.
pub const SILENT_AFTER: Duration = Duration::from_secs(30);
/// How long a program that kept the screen on is taken to do so still. Reports come every
/// two seconds.
const SCREEN_FOR: Duration = Duration::from_secs(6);
/// Idle this long: nobody is signed in.
pub const NOBODY: Duration = Duration::from_secs(u32::MAX as u64);

/// What a session says of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Report {
    /// The system's number of the session.
    pub session: u32,
    /// Since the last keyboard or mouse input there; none where it cannot be read.
    pub idle_ms: Option<u64>,
    /// A program keeps the screen on, or runs full screen.
    pub screen_busy: bool,
}

/// What the sessions add up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    /// Since anybody did anything; [`NOBODY`] when nobody is signed in.
    pub idle: Duration,
    pub screen_busy: bool,
}

impl Use {
    /// When it cannot be told: somebody may be there.
    pub const UNKNOWN: Use = Use {
        idle: Duration::ZERO,
        screen_busy: false,
    };
}

#[derive(Debug, Clone, Copy)]
struct Seen {
    reported: Instant,
    input: Instant,
    screen: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Sessions {
    seen: Mutex<HashMap<u32, Seen>>,
}

impl Sessions {
    pub fn report(&self, report: Report, now: Instant) {
        let Ok(mut seen) = self.seen.lock() else {
            return;
        };
        // An input before the clock's beginning cannot be: taken for one now.
        let input = report
            .idle_ms
            .and_then(|ms| now.checked_sub(Duration::from_millis(ms)))
            .unwrap_or(now);
        let screen = report.screen_busy.then_some(now);
        let s = seen.entry(report.session).or_insert(Seen {
            reported: now,
            input,
            screen,
        });
        s.reported = now;
        s.input = s.input.max(input);
        s.screen = s.screen.max(screen);
    }

    /// The use of the computer, given the sessions with a person at the screen now (as
    /// the system lists them, never as a report claims).
    pub fn in_use(&self, signed_in: &[u32], now: Instant) -> Use {
        let Ok(mut seen) = self.seen.lock() else {
            return Use::UNKNOWN;
        };
        // Numbers are given again after a sign-out: what was said of an earlier person
        // must not speak for the next.
        seen.retain(|session, _| signed_in.contains(session));
        let mut all = Use {
            idle: NOBODY,
            screen_busy: false,
        };
        for session in signed_in {
            let one = match seen.get(session) {
                Some(s) if now.saturating_duration_since(s.reported) < SILENT_AFTER => Use {
                    idle: now.saturating_duration_since(s.input),
                    screen_busy: s
                        .screen
                        .is_some_and(|at| now.saturating_duration_since(at) < SCREEN_FOR),
                },
                _ => Use::UNKNOWN,
            };
            all.idle = all.idle.min(one.idle);
            all.screen_busy |= one.screen_busy;
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);
    const MIN: u64 = 60_000;

    fn says(session: u32, idle_ms: u64) -> Report {
        Report {
            session,
            idle_ms: Some(idle_ms),
            screen_busy: false,
        }
    }

    /// An instant with room before it, on a computer that just started too.
    fn noon() -> Instant {
        Instant::now() + Duration::from_secs(24 * 3600)
    }

    #[test]
    fn nobody_signed_in_is_nobody_at_the_computer() {
        let s = Sessions::default();
        assert_eq!(s.in_use(&[], noon()).idle, NOBODY);
        // A report from a session the system does not list is not a person either.
        s.report(says(7, 0), noon());
        assert_eq!(s.in_use(&[], noon()).idle, NOBODY);
    }

    #[test]
    fn the_last_person_to_move_counts() {
        let (s, now) = (Sessions::default(), noon());
        s.report(says(1, 20 * MIN), now);
        s.report(says(2, 3_000), now);
        assert_eq!(s.in_use(&[1, 2], now).idle, 3 * SEC);
        // Time passes between two reports.
        assert_eq!(s.in_use(&[1, 2], now + 2 * SEC).idle, 5 * SEC);
        assert_eq!(s.in_use(&[1], now + 2 * SEC).idle, (20 * 60 + 2) * SEC);
    }

    #[test]
    fn silence_is_never_taken_for_an_empty_chair() {
        let (s, now) = (Sessions::default(), noon());
        // Signed in, and nothing said yet.
        assert_eq!(s.in_use(&[1], now), Use::UNKNOWN);
        s.report(says(1, 20 * MIN), now);
        assert!(s.in_use(&[1], now).idle > 60 * SEC);
        // The icon was ended: in use from then on.
        assert_eq!(s.in_use(&[1], now + SILENT_AFTER), Use::UNKNOWN);
        // It runs, but cannot read the input.
        let blind = Report {
            idle_ms: None,
            ..says(1, 0)
        };
        s.report(blind, now + SILENT_AFTER);
        assert_eq!(s.in_use(&[1], now + SILENT_AFTER).idle, Duration::ZERO);
    }

    #[test]
    fn a_false_report_frees_nothing() {
        let (s, now) = (Sessions::default(), noon());
        s.report(says(1, 1_000), now);
        // Another program says that nobody has been there for an hour.
        s.report(says(1, 60 * MIN), now);
        assert_eq!(s.in_use(&[1], now).idle, SEC);
        // Nor does one session speak for another.
        assert_eq!(s.in_use(&[1, 2], now), Use::UNKNOWN);
    }

    #[test]
    fn a_film_in_any_session_counts_until_it_ends() {
        let (s, now) = (Sessions::default(), noon());
        s.report(says(1, 60 * MIN), now);
        s.report(
            Report {
                screen_busy: true,
                ..says(2, 60 * MIN)
            },
            now,
        );
        assert!(s.in_use(&[1, 2], now).screen_busy);
        let after = now + SCREEN_FOR;
        s.report(says(2, 61 * MIN), after);
        assert!(!s.in_use(&[1, 2], after).screen_busy);
    }

    #[test]
    fn a_new_person_does_not_inherit_the_last_ones_report() {
        let (s, now) = (Sessions::default(), noon());
        s.report(says(1, 60 * MIN), now);
        // Signed out; soon after, somebody signs in and gets the same number.
        s.in_use(&[], now);
        assert_eq!(s.in_use(&[1], now), Use::UNKNOWN);
    }
}
