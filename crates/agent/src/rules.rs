//! When the agent holds back (spec 0022, "Resource rules"): the machine's owner paused
//! it here, it runs on a low battery, a program keeps the screen on (a film, a game, a
//! presentation, a call), the connection is metered, or someone is using the computer. The network's
//! own rules (pause, working hours, power cap) come from the coordinator.
//!
//! Pure functions of what [`crate::probe`] reads, so they are tested without a machine.

use std::time::Duration;

/// When the agent may compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Only once nobody has touched the keyboard or mouse for this long (the default,
    /// for lab PCs in use).
    Idle(Duration),
    /// Whenever the computer is on.
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    pub when: When,
    /// On battery, hold below this charge (0–1), as the worker page does below 30 %.
    pub battery_min: f32,
    /// Compute on a metered connection too (for a network the system flags wrongly).
    pub ignore_metered: bool,
    /// Compute while a program keeps the screen on, too: for a computer whose screen is
    /// kept awake all the time on purpose (GNOME's Caffeine, macOS's Amphetamine).
    pub ignore_screen: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            when: When::Idle(Duration::from_secs(5 * 60)),
            battery_min: 0.30,
            ignore_metered: false,
            ignore_screen: false,
        }
    }
}

/// The machine's power, as read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Power {
    pub on_battery: bool,
    /// 0–1.
    pub charge: f32,
}

/// What the probes read, None where they cannot tell.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Readings {
    /// Time since the last keyboard or mouse input.
    pub idle: Option<Duration>,
    /// None on a computer without a battery, or where it cannot be read.
    pub power: Option<Power>,
    /// The owner pressed pause on the status page.
    pub paused_here: bool,
    /// The connection is metered (a phone's hotspot, mobile data, a capped plan).
    pub metered: Option<bool>,
    /// A program keeps the screen on, or runs full screen: a film, a game, a
    /// presentation, a call. Its GPU time and smoothness come first.
    pub screen_in_use: Option<bool>,
}

/// Why the agent holds back.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Hold {
    PausedHere,
    /// Someone used the computer `idle_s` seconds ago; it computes after `needed_s`.
    UserActive {
        idle_s: u64,
        needed_s: u64,
    },
    LowBattery {
        charge: f32,
    },
    ScreenInUse,
    Metered,
}

/// Whether to hold back, and why; None means compute. When the idle time cannot be
/// read, the agent computes (at low priority) rather than never.
pub fn hold(rules: &Rules, now: &Readings) -> Option<Hold> {
    if now.paused_here {
        return Some(Hold::PausedHere);
    }
    if let Some(power) = now.power
        && power.on_battery
        && power.charge < rules.battery_min
    {
        return Some(Hold::LowBattery {
            charge: power.charge,
        });
    }
    // Even with `--when always`: nobody touches the keyboard during a film, and a unit on
    // the GPU would make it stutter.
    if now.screen_in_use == Some(true) && !rules.ignore_screen {
        return Some(Hold::ScreenInUse);
    }
    if now.metered == Some(true) && !rules.ignore_metered {
        return Some(Hold::Metered);
    }
    if let (When::Idle(needed), Some(idle)) = (rules.when, now.idle)
        && idle < needed
    {
        return Some(Hold::UserActive {
            idle_s: idle.as_secs(),
            needed_s: needed.as_secs(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn rules() -> Rules {
        Rules {
            when: When::Idle(5 * MIN),
            battery_min: 0.3,
            ignore_metered: false,
            ignore_screen: false,
        }
    }

    #[test]
    fn computes_once_nobody_used_the_computer_for_a_while() {
        let idle = |d| Readings {
            idle: Some(d),
            ..Default::default()
        };
        assert_eq!(hold(&rules(), &idle(5 * MIN)), None);
        assert_eq!(hold(&rules(), &idle(60 * MIN)), None);
        assert_eq!(
            hold(&rules(), &idle(Duration::from_secs(3))),
            Some(Hold::UserActive {
                idle_s: 3,
                needed_s: 300
            })
        );
        // "always" ignores the user; an unknown idle time does not hold either.
        let always = Rules {
            when: When::Always,
            ..rules()
        };
        assert_eq!(hold(&always, &idle(Duration::ZERO)), None);
        assert_eq!(hold(&rules(), &Readings::default()), None);
    }

    #[test]
    fn a_low_battery_holds_only_when_discharging() {
        let power = |on_battery, charge| Readings {
            power: Some(Power { on_battery, charge }),
            idle: Some(60 * MIN),
            ..Default::default()
        };
        assert_eq!(
            hold(&rules(), &power(true, 0.2)),
            Some(Hold::LowBattery { charge: 0.2 })
        );
        assert_eq!(hold(&rules(), &power(true, 0.3)), None);
        assert_eq!(hold(&rules(), &power(false, 0.05)), None);
    }

    #[test]
    fn a_pause_here_wins() {
        let r = Readings {
            paused_here: true,
            idle: Some(60 * MIN),
            ..Default::default()
        };
        assert_eq!(hold(&rules(), &r), Some(Hold::PausedHere));
    }

    #[test]
    fn holds_for_the_screen_and_a_metered_connection() {
        let always = Rules {
            when: When::Always,
            ..rules()
        };
        let busy = Readings {
            idle: Some(60 * MIN),
            screen_in_use: Some(true),
            metered: Some(true),
            ..Readings::default()
        };
        // The screen first: it concerns the person in front of the computer.
        assert_eq!(hold(&always, &busy), Some(Hold::ScreenInUse));
        assert_eq!(hold(&rules(), &busy), Some(Hold::ScreenInUse));
        let metered = Readings {
            screen_in_use: Some(false),
            ..busy
        };
        assert_eq!(hold(&always, &metered), Some(Hold::Metered));
        let ignoring = Rules {
            ignore_metered: true,
            ..always
        };
        assert_eq!(hold(&ignoring, &metered), None);
        // A screen kept awake on purpose, with the owner's leave.
        let screen_ignored = Rules {
            ignore_screen: true,
            ..ignoring
        };
        assert_eq!(hold(&screen_ignored, &busy), None);
        // Unknown is not a reason to hold.
        let unknown = Readings {
            idle: Some(60 * MIN),
            ..Readings::default()
        };
        assert_eq!(hold(&always, &unknown), None);
        // The owner's pause and a low battery still come first.
        let paused = Readings {
            paused_here: true,
            ..busy
        };
        assert_eq!(hold(&always, &paused), Some(Hold::PausedHere));
    }
}
