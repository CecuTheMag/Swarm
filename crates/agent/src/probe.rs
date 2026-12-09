//! Reads what the rules need from the operating system: the time since the last input,
//! and the battery. Nothing else: no process names, no window titles, no input itself.

use crate::rules::Power;
use std::time::Duration;

/// Time since the last keyboard or mouse input; None where it cannot be read.
#[cfg(any(target_os = "macos", windows))]
pub fn idle_time() -> Option<Duration> {
    user_idle::UserIdle::get_time()
        .ok()
        .map(|t| Duration::from_millis(t.as_milliseconds() as u64))
}

/// Time since the last keyboard or mouse input, from logind's idle hint for this user,
/// which desktops (GNOME, KDE) set once the session goes idle; None without logind.
#[cfg(target_os = "linux")]
pub fn idle_time() -> Option<Duration> {
    let out = std::process::Command::new("loginctl")
        .args([
            "show-user",
            "--property=IdleHint",
            "--property=IdleSinceHint",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let now_us = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_micros() as u64;
    logind_idle(&String::from_utf8_lossy(&out.stdout), now_us)
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn idle_time() -> Option<Duration> {
    None
}

/// Parses `loginctl show-user` output: idle since `IdleSinceHint` (µs since the epoch)
/// when `IdleHint=yes`, otherwise in use right now.
pub fn logind_idle(text: &str, now_us: u64) -> Option<Duration> {
    let mut hint = None;
    let mut since = None;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("IdleHint", v)) => hint = Some(v.trim() == "yes"),
            Some(("IdleSinceHint", v)) => since = v.trim().parse::<u64>().ok(),
            _ => {}
        }
    }
    match (hint?, since) {
        (false, _) => Some(Duration::ZERO),
        (true, Some(since)) if since > 0 => {
            Some(Duration::from_micros(now_us.saturating_sub(since)))
        }
        // Idle, but since when is not known: as idle as can be.
        (true, _) => Some(Duration::MAX),
    }
}

/// The battery, if there is one: on battery when any battery discharges; the mean
/// charge of all.
pub fn power() -> Option<Power> {
    let manager = starship_battery::Manager::new().ok()?;
    let batteries: Vec<_> = manager.batteries().ok()?.filter_map(Result::ok).collect();
    if batteries.is_empty() {
        return None;
    }
    let on_battery = batteries
        .iter()
        .any(|b| b.state() == starship_battery::State::Discharging);
    let charge = batteries
        .iter()
        .map(|b| b.state_of_charge().value)
        .sum::<f32>()
        / batteries.len() as f32;
    Some(Power { on_battery, charge })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logind_idle_hints() {
        let now = 1_000_000_000_000;
        assert_eq!(
            logind_idle("IdleHint=no\nIdleSinceHint=0\n", now),
            Some(Duration::ZERO)
        );
        assert_eq!(
            logind_idle(
                &format!("IdleHint=yes\nIdleSinceHint={}\n", now - 90_000_000),
                now
            ),
            Some(Duration::from_secs(90))
        );
        assert_eq!(
            logind_idle("IdleHint=yes\nIdleSinceHint=0\n", now),
            Some(Duration::MAX)
        );
        assert_eq!(logind_idle("", now), None);
    }
}
