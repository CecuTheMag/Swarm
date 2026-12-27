//! Starts `swarm-tray` (crates/tray) when the user logs in, next to the agent's service
//! (spec 0022, step 6). The tray is a program of the user's desktop session, so it is not
//! the service itself: a launchd agent limited to the graphical session (macOS), a
//! scheduled task at log-on (Windows), an XDG autostart entry (Linux desktops).
//! Closing it from its menu leaves it closed until the next log-in.

#[cfg(any(target_os = "macos", windows))]
use crate::service::run;
use crate::service::xml;
use std::path::{Path, PathBuf};

pub const TRAY_EXE: &str = if cfg!(windows) {
    "swarm-tray.exe"
} else {
    "swarm-tray"
};
pub const TRAY_LABEL: &str = "swarm-tray";

/// The launchd agent of the tray: started at log-in in the graphical session only,
/// started again after a crash, left closed after "Затвори иконата" (a clean exit).
pub fn tray_plist(bin: &Path, port: u16) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `swarm-agent install`; `swarm-agent uninstall` removes it. -->
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{TRAY_LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{}</string>
		<string>--port</string>
		<string>{port}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#,
        xml(&bin.display().to_string())
    )
}

/// The XDG autostart entry (freedesktop.org's Desktop Entry format).
pub fn tray_desktop(bin: &Path, port: u16) -> String {
    // Exec quoting: the path in double quotes, with `"`, `` ` ``, `$` and `\` escaped.
    let path = bin
        .display()
        .to_string()
        .replace('\\', "\\\\\\\\")
        .replace('"', "\\\\\"")
        .replace('`', "\\\\`")
        .replace('$', "\\\\$");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Swarm agent\n\
         Comment=Shows what the Swarm agent on this computer does, and pauses it\n\
         Exec=\"{path}\" --port {port}\n\
         Terminal=false\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// The Task Scheduler task of the tray: at log-on, in the user's session.
pub fn windows_tray_task(bin: &Path, port: u16) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Swarm agent's tray icon. Written by swarm-agent install; swarm-agent uninstall removes it.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <!-- After a crash; "Затвори иконата" ends it cleanly, which is not a failure. -->
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      <Arguments>--port {port}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        xml(&bin.display().to_string())
    )
}

/// The tray's task on a shared computer (spec 0051): in the session of everyone who signs
/// in, one in each, with that person's rights.
pub fn windows_shared_tray_task(bin: &Path, port: u16) -> String {
    windows_tray_task(bin, port)
        .replacen(
            "<LogonType>InteractiveToken</LogonType>",
            "<GroupId>S-1-5-32-545</GroupId>",
            1,
        )
        .replacen("IgnoreNew", "Parallel", 1)
        .replacen(
            &format!("--port {port}<"),
            &format!("--port {port} --shared<"),
            1,
        )
        .replacen("<Count>3</Count>", "<Count>999</Count>", 1)
}

#[cfg(target_os = "macos")]
fn plist_path() -> anyhow::Result<PathBuf> {
    Ok(crate::service::home()?
        .join("Library/LaunchAgents")
        .join(format!("{TRAY_LABEL}.plist")))
}

#[cfg(target_os = "linux")]
fn desktop_path() -> anyhow::Result<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map(PathBuf::from)
        .map_or_else(|| crate::service::home().map(|h| h.join(".config")), Ok)?;
    Ok(config
        .join("autostart")
        .join(format!("{TRAY_LABEL}.desktop")))
}

#[cfg(windows)]
const TRAY_TASK: &str = "Swarm agent tray";

/// Registers the tray for log-in and starts it now.
#[cfg(target_os = "macos")]
pub fn install(bin: &Path, port: u16, _state: &Path) -> anyhow::Result<()> {
    let _ = stop();
    let path = plist_path()?;
    std::fs::create_dir_all(path.parent().expect("LaunchAgents"))?;
    std::fs::write(&path, tray_plist(bin, port))?;
    run(
        "launchctl",
        &[
            "bootstrap",
            &crate::service::launchd_domain()?,
            &path.display().to_string(),
        ],
    )?;
    println!("The tray icon starts when you log in.");
    Ok(())
}

/// Unloads the tray and waits until launchd has let go of it.
#[cfg(target_os = "macos")]
pub fn stop() -> anyhow::Result<()> {
    let target = format!("{}/{TRAY_LABEL}", crate::service::launchd_domain()?);
    let loaded = || {
        std::process::Command::new("launchctl")
            .args(["print", &target])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !loaded() {
        return Ok(());
    }
    run("launchctl", &["bootout", &target])?;
    for _ in 0..100 {
        if !loaded() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    anyhow::bail!("launchd still holds {target} after 10 s")
}

#[cfg(target_os = "macos")]
pub fn remove() -> anyhow::Result<()> {
    stop()?;
    let path = plist_path()?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn install(bin: &Path, port: u16, _state: &Path) -> anyhow::Result<()> {
    let path = desktop_path()?;
    std::fs::create_dir_all(path.parent().expect("autostart"))?;
    std::fs::write(&path, tray_desktop(bin, port))?;
    // Started now as well, when there is a desktop session to show it in.
    let desktop = ["WAYLAND_DISPLAY", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()));
    if desktop {
        let _ = stop();
        std::process::Command::new(bin)
            .args(["--port", &port.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
    }
    println!("The tray icon starts with your desktop session.");
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn stop() -> anyhow::Result<()> {
    // Exact name: never another program whose command line mentions it.
    let _ = std::process::Command::new("pkill")
        .args(["-x", TRAY_LABEL])
        .status();
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn remove() -> anyhow::Result<()> {
    stop()?;
    let path = desktop_path()?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn install(bin: &Path, port: u16, state: &Path) -> anyhow::Result<()> {
    let _ = stop();
    register(&windows_tray_task(bin, port), state)?;
    run("schtasks", &["/Run", "/TN", TRAY_TASK])?;
    println!("The tray icon starts when you log on.");
    Ok(())
}

/// The same for everyone who signs in, and for whoever is signed in now.
#[cfg(windows)]
pub fn install_everywhere(bin: &Path, port: u16, state: &Path) -> anyhow::Result<()> {
    register(&windows_shared_tray_task(bin, port), state)?;
    // Nobody may be signed in (a silent install over the network): then there is no
    // session to show it in yet.
    let _ = run("schtasks", &["/Run", "/TN", TRAY_TASK]);
    println!("The tray icon starts for everyone who signs in.");
    Ok(())
}

/// Ends the tray in every session, which only an administrator can.
#[cfg(windows)]
pub fn stop_everywhere() -> anyhow::Result<()> {
    let _ = stop();
    run("taskkill", &["/F", "/IM", TRAY_EXE])
}

#[cfg(windows)]
fn register(xml: &str, state: &Path) -> anyhow::Result<()> {
    // Task Scheduler reads the XML as UTF-16 with a byte-order mark.
    let task = state.join("tray-task.xml");
    let utf16: Vec<u8> = std::iter::once(0xfeffu16)
        .chain(xml.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&task, utf16)?;
    run(
        "schtasks",
        &[
            "/Create",
            "/TN",
            TRAY_TASK,
            "/XML",
            &task.display().to_string(),
            "/F",
        ],
    )
}

/// Ends the tray's task and waits until it no longer runs (its executable stays locked
/// until then).
#[cfg(windows)]
pub fn stop() -> anyhow::Result<()> {
    let running = || {
        std::process::Command::new("schtasks")
            .args(["/Query", "/TN", TRAY_TASK, "/FO", "CSV", "/NH"])
            .output()
            .is_ok_and(|o| {
                o.status.success() && String::from_utf8_lossy(&o.stdout).contains("\"Running\"")
            })
    };
    if !running() {
        return Ok(());
    }
    run("schtasks", &["/End", "/TN", TRAY_TASK])?;
    for _ in 0..100 {
        if !running() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    anyhow::bail!("the task \"{TRAY_TASK}\" still runs after 10 s")
}

#[cfg(windows)]
pub fn remove() -> anyhow::Result<()> {
    let _ = stop();
    let _ = run("schtasks", &["/Delete", "/TN", TRAY_TASK, "/F"]);
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn install(_: &Path, _: u16, _: &Path) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn stop() -> anyhow::Result<()> {
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn remove() -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_shared_computers_tray_runs_in_every_session() {
        let t = windows_shared_tray_task(Path::new(r"C:\x\swarm-tray.exe"), 7710);
        assert!(t.contains("<GroupId>S-1-5-32-545</GroupId>") && !t.contains("InteractiveToken"));
        assert!(t.contains("<MultipleInstancesPolicy>Parallel<"));
        assert!(t.contains("<Arguments>--port 7710 --shared</Arguments>"));
        // Ended by its person, it comes back: without it the computer counts as in use.
        assert!(t.contains("<Count>999</Count>"));
    }

    #[test]
    fn the_tray_starts_with_the_port_it_watches() {
        let plist = tray_plist(Path::new("/A&B/swarm-tray"), 7710);
        assert!(plist.contains("<string>/A&amp;B/swarm-tray</string>"));
        assert!(plist.contains("<string>--port</string>\n\t\t<string>7710</string>"));
        assert!(plist.contains("<string>Aqua</string>"));
        let desktop = tray_desktop(Path::new("/opt/my $dir/swarm-tray"), 7711);
        assert!(desktop.contains(r#"Exec="/opt/my \\$dir/swarm-tray" --port 7711"#));
        assert!(desktop.starts_with("[Desktop Entry]\nType=Application\n"));
        let task = windows_tray_task(Path::new(r"C:\Users\a\swarm-tray.exe"), 7710);
        assert!(task.contains(r"<Command>C:\Users\a\swarm-tray.exe</Command>"));
        assert!(task.contains("<Arguments>--port 7710</Arguments>"));
    }

    /// The system's own checkers accept the files, where they exist.
    #[test]
    fn plutil_and_desktop_file_validate_accept_them() {
        let dir = std::env::temp_dir().join(format!("swarm-tray-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let plist = dir.join("swarm-tray.plist");
        std::fs::write(
            &plist,
            tray_plist(Path::new("/usr/local/bin/swarm-tray"), 7710),
        )
        .unwrap();
        if let Ok(out) = Command::new("plutil").arg("-lint").arg(&plist).output() {
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
        let desktop = dir.join("swarm-tray.desktop");
        std::fs::write(
            &desktop,
            tray_desktop(Path::new("/usr/bin/swarm-tray"), 7710),
        )
        .unwrap();
        if let Ok(out) = Command::new("desktop-file-validate").arg(&desktop).output() {
            assert!(
                out.status.success() && out.stdout.is_empty(),
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
