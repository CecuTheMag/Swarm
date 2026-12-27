//! Reads what the rules need from the operating system: the time since the last input,
//! the battery, whether a program keeps the screen on, and whether the connection is
//! metered. Nothing else: no process names, no window titles, no input itself.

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

/// The sessions with a person at a screen, for an agent that runs in none (spec 0051).
#[cfg(windows)]
pub fn people() -> Option<Vec<u32>> {
    os_probe::people()
}

#[cfg(not(windows))]
pub fn people() -> Option<Vec<u32>> {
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

/// Whether a program keeps the screen on or runs full screen (a film, a game, a
/// presentation, a call); None where it cannot be told.
///
/// macOS: a display-sleep assertion (`pmset -g assertions`), which video players,
/// browsers playing video, games, presentations and calls take. Windows: the shell's
/// notification state (a full-screen program, Direct3D full screen, presentation mode).
/// Linux: the desktop's idle inhibitor (GNOME's session manager, KDE's power
/// management), which the same programs take.
#[cfg(target_os = "macos")]
pub fn screen_in_use() -> Option<bool> {
    let out = std::process::Command::new("pmset")
        .args(["-g", "assertions"])
        .output()
        .ok()?;
    out.status.success().then_some(())?;
    display_kept_on(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(windows)]
pub fn screen_in_use() -> Option<bool> {
    os_probe::screen_busy()
}

#[cfg(target_os = "linux")]
pub fn screen_in_use() -> Option<bool> {
    let ask = |args: &[&str]| {
        std::process::Command::new("busctl")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| busctl_bool(&String::from_utf8_lossy(&o.stdout)))
    };
    // 8: the "idle" inhibit flag.
    let gnome = ask(&[
        "--user",
        "call",
        "org.gnome.SessionManager",
        "/org/gnome/SessionManager",
        "org.gnome.SessionManager",
        "IsInhibited",
        "u",
        "8",
    ]);
    let kde = ask(&[
        "--user",
        "call",
        "org.freedesktop.PowerManagement.Inhibit",
        "/org/freedesktop/PowerManagement/Inhibit",
        "org.freedesktop.PowerManagement.Inhibit",
        "HasInhibit",
    ]);
    match (gnome, kde) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (None, None) => None,
        _ => Some(false),
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn screen_in_use() -> Option<bool> {
    None
}

/// From `pmset -g assertions`: whether the system-wide count of
/// `PreventUserIdleDisplaySleep` is above zero.
pub fn display_kept_on(text: &str) -> Option<bool> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("PreventUserIdleDisplaySleep"), Some(n), None) => {
                n.parse::<u32>().ok().map(|n| n > 0)
            }
            _ => None,
        }
    })
}

/// From `busctl call` / `busctl get-property` output: `b true` or `b false`.
pub fn busctl_bool(text: &str) -> Option<bool> {
    match text.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["b", "true"] => Some(true),
        ["b", "false"] => Some(false),
        _ => None,
    }
}

/// From NetworkManager's `Metered` property (`busctl get-property`: `u N`): 1 metered,
/// 3 guessed metered (a phone's hotspot, mobile broadband); 2 and 4 not; 0 unknown.
pub fn nm_metered(text: &str) -> Option<bool> {
    match text.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["u", "1" | "3"] => Some(true),
        ["u", "2" | "4"] => Some(false),
        _ => None,
    }
}

/// Whether the connection to the internet is metered; None where it cannot be told.
///
/// macOS: the network path is "expensive" (a phone's hotspot, cellular) or
/// "constrained" (Low Data Mode). Windows: the connection's cost is not unrestricted, or
/// it roams or is over its limit. Linux: NetworkManager's `Metered`.
#[cfg(target_os = "macos")]
pub fn metered() -> Option<bool> {
    os_probe::network_costly()
}

#[cfg(windows)]
pub fn metered() -> Option<bool> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let cost = profile.GetConnectionCost().ok()?;
    let kind = cost.NetworkCostType().ok()?;
    Some(
        matches!(kind, NetworkCostType::Fixed | NetworkCostType::Variable)
            || cost.Roaming().unwrap_or(false)
            || cost.OverDataLimit().unwrap_or(false),
    )
}

#[cfg(target_os = "linux")]
pub fn metered() -> Option<bool> {
    let out = std::process::Command::new("busctl")
        .args([
            "--system",
            "get-property",
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
            "Metered",
        ])
        .output()
        .ok()?;
    out.status.success().then_some(())?;
    nm_metered(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn metered() -> Option<bool> {
    None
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

    #[test]
    fn reads_the_screen_and_the_connection() {
        let pmset = "Assertion status system-wide:\n   BackgroundTask                 0\n   PreventUserIdleDisplaySleep    1\n   PreventUserIdleSystemSleep     1\nListed by owning process:\n   pid 547(coreaudiod): [0x0] 00:00:15 PreventUserIdleDisplaySleep named: \"x\"\n";
        assert_eq!(display_kept_on(pmset), Some(true));
        assert_eq!(
            display_kept_on(&pmset.replace("DisplaySleep    1", "DisplaySleep    0")),
            Some(false)
        );
        assert_eq!(display_kept_on("nothing here"), None);
        assert_eq!(busctl_bool("b true\n"), Some(true));
        assert_eq!(busctl_bool("b false"), Some(false));
        assert_eq!(busctl_bool("u 1"), None);
        assert_eq!(nm_metered("u 1\n"), Some(true));
        assert_eq!(nm_metered("u 3"), Some(true));
        assert_eq!(nm_metered("u 4"), Some(false));
        assert_eq!(nm_metered("u 0"), None);
        assert_eq!(nm_metered(""), None);
    }

    /// The probes answer on this machine without failing; what they answer depends on it.
    #[test]
    fn the_probes_run() {
        let screen = screen_in_use();
        let metered = metered();
        eprintln!("screen in use: {screen:?}, metered: {metered:?}");
        if cfg!(any(target_os = "macos", windows)) {
            assert!(screen.is_some(), "the screen state cannot be read");
        }
        if cfg!(target_os = "macos") {
            assert!(metered.is_some(), "the path monitor did not answer");
        }
    }
}
