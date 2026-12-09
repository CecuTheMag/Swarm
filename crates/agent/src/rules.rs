//! When the agent holds back (spec 0022, "Resource rules"): the machine's owner paused
//! it here, someone is using the computer, or it runs on a low battery. The network's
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
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            when: When::Idle(Duration::from_secs(5 * 60)),
            battery_min: 0.30,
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
}
