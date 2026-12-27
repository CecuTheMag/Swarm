//! `swarm-agent install` and `uninstall` (spec 0022, phase A): the agent as a service of
//! the user who installs it, never of the administrator, that starts with the computer
//! (or the user's session) at the lowest priority the system offers:
//!
//! - Linux: a systemd user unit, `Nice=19`, idle CPU and I/O scheduling.
//! - macOS: a launchd agent, `ProcessType` Background (background QoS), `Nice` 19.
//! - Windows: a scheduled task at log-on, priority 7 (below normal).
//!
//! `install` copies this executable into the agent's state directory, so the service
//! does not depend on where it was downloaded; `uninstall` removes the service and that
//! directory, leaving nothing behind.

use anyhow::{Context, bail};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const SERVICE_NAME: &str = "swarm-agent";

/// Where `install` puts the executable the service runs.
pub fn installed_binary(state: &Path) -> PathBuf {
    state.join("bin").join(if cfg!(windows) {
        "swarm-agent.exe"
    } else {
        "swarm-agent"
    })
}

/// A systemd user unit that runs `bin run args…` with the state in `state`.
pub fn systemd_unit(bin: &Path, args: &[String], state: &Path) -> String {
    // systemd unquotes "…" with C escapes, expands %specifiers and $VARS: escape both.
    let quote = |s: &str| {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('%', "%%")
                .replace('$', "$$")
        )
    };
    let command: Vec<String> = std::iter::once(bin.display().to_string())
        .chain(std::iter::once("run".to_owned()))
        .chain(args.iter().cloned())
        .map(|a| quote(&a))
        .collect();
    format!(
        "# Written by `swarm-agent install`; `swarm-agent uninstall` removes it.\n\
         [Unit]\n\
         Description=Swarm agent: lends this computer to a Swarm network\n\
         Wants=network-online.target\n\
         After=network-online.target\n\
         \n\
         [Service]\n\
         ExecStart={}\n\
         Environment={}\n\
         Restart=on-failure\n\
         RestartSec=10\n\
         Nice=19\n\
         CPUSchedulingPolicy=idle\n\
         IOSchedulingClass=idle\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        command.join(" "),
        quote(&format!("SWARM_AGENT_STATE={}", state.display())),
    )
}

pub(crate) fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// A launchd agent that runs `bin run args…` at log-in and keeps it running.
pub fn launchd_plist(bin: &Path, args: &[String], state: &Path) -> String {
    let program: String = std::iter::once(bin.display().to_string())
        .chain(std::iter::once("run".to_owned()))
        .chain(args.iter().cloned())
        .map(|a| format!("\t\t<string>{}</string>\n", xml(&a)))
        .collect();
    let state = xml(&state.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `swarm-agent install`; `swarm-agent uninstall` removes it. -->
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{SERVICE_NAME}</string>
	<key>ProgramArguments</key>
	<array>
{program}	</array>
	<key>EnvironmentVariables</key>
	<dict>
		<key>SWARM_AGENT_STATE</key>
		<string>{state}</string>
	</dict>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>ThrottleInterval</key>
	<integer>10</integer>
	<key>ProcessType</key>
	<string>Background</string>
	<key>Nice</key>
	<integer>19</integer>
	<key>LowPriorityIO</key>
	<true/>
	<key>StandardOutPath</key>
	<string>{state}/agent.log</string>
	<key>StandardErrorPath</key>
	<string>{state}/agent.log</string>
</dict>
</plist>
"#
    )
}

/// A Windows command line argument, quoted as `CommandLineToArgvW` reads it.
pub(crate) fn windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// A Task Scheduler task that runs `bin run args…` when the user logs on, below normal
/// priority, without a time limit, restarting after a failure.
pub fn windows_task(bin: &Path, args: &[String], state: &Path) -> String {
    let arguments: Vec<String> = std::iter::once("run".to_owned())
        .chain(args.iter().cloned())
        .map(|a| windows_arg(&a))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Swarm agent: lends this computer to a Swarm network. Written by swarm-agent install; swarm-agent uninstall removes it.</Description>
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
    <Priority>7</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>999</Count>
    </RestartOnFailure>
    <Hidden>true</Hidden>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      <Arguments>{}</Arguments>
      <WorkingDirectory>{}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#,
        xml(&bin.display().to_string()),
        xml(&arguments.join(" ")),
        xml(&state.display().to_string()),
    )
}

/// The task of an agent installed for the whole computer (spec 0051): it starts with the
/// computer, before anyone signs in, as Local Service, an account that can neither open
/// people's files nor change the computer.
pub fn windows_machine_task(bin: &Path, args: &[String], state: &Path) -> String {
    let own = windows_task(bin, args, state);
    let start = own
        .replacen("<LogonTrigger>", "<BootTrigger>", 1)
        .replacen("</LogonTrigger>", "</BootTrigger>", 1)
        .replacen(
            "<LogonType>InteractiveToken</LogonType>",
            "<UserId>S-1-5-19</UserId>",
            1,
        );
    start.replacen(
        "swarm-agent uninstall removes it",
        "swarm-agent uninstall --machine removes it",
        1,
    )
}

/// What leaves the state folder to the agent (Local Service), administrators and the
/// system alone. Anyone may make a folder in ProgramData: one that is there already gets
/// a new owner and loses its own rules first.
pub fn lock_commands(state: &str) -> Vec<Vec<String>> {
    let to = |args: &[&str]| args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
    vec![
        to(&[state, "/setowner", "*S-1-5-32-544", "/T", "/C", "/L", "/Q"]),
        to(&[state, "/reset", "/T", "/C", "/L", "/Q"]),
        to(&[
            state,
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-19:(OI)(CI)F",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-18:(OI)(CI)F",
            "/Q",
        ]),
    ]
}

/// Runs a command; its output becomes the error if it fails.
pub(crate) fn run(program: &str, args: &[&str]) -> anyhow::Result<()> {
    let out = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("running {program}"))?;
    if !out.status.success() {
        bail!(
            "{program} {}: {}{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        );
    }
    Ok(())
}

/// Copies this executable to `bin` (unless it already runs from there).
fn copy_self(bin: &Path) -> anyhow::Result<()> {
    let me = std::env::current_exe().context("finding this program")?;
    copy_to(&me, bin)
}

/// Copies `src` to `dst`, replacing it in one step (unless they are the same file).
pub(crate) fn copy_to(me: &Path, bin: &Path) -> anyhow::Result<()> {
    if me.canonicalize().ok() == bin.canonicalize().ok() {
        return Ok(());
    }
    std::fs::create_dir_all(bin.parent().expect("bin has a parent"))?;
    // Replace rather than overwrite: a running copy keeps its old file.
    let tmp = bin.with_extension("new");
    std::fs::copy(me, &tmp).with_context(|| format!("copying to {}", tmp.display()))?;
    std::fs::rename(&tmp, bin).with_context(|| format!("installing {}", bin.display()))?;
    Ok(())
}

pub(crate) fn home() -> anyhow::Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .context("HOME is not set")
}

#[cfg(target_os = "linux")]
fn unit_path() -> anyhow::Result<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map(PathBuf::from)
        .map_or_else(|| home().map(|h| h.join(".config")), Ok)?;
    Ok(config
        .join("systemd/user")
        .join(format!("{SERVICE_NAME}.service")))
}

#[cfg(target_os = "macos")]
fn plist_path() -> anyhow::Result<PathBuf> {
    Ok(home()?
        .join("Library/LaunchAgents")
        .join(format!("{SERVICE_NAME}.plist")))
}

#[cfg(target_os = "macos")]
pub(crate) fn launchd_domain() -> anyhow::Result<String> {
    let out = Command::new("id")
        .arg("-u")
        .output()
        .context("running id -u")?;
    Ok(format!(
        "gui/{}",
        String::from_utf8_lossy(&out.stdout).trim()
    ))
}

#[cfg(windows)]
const TASK_NAME: &str = "Swarm agent";

/// Installs and starts the service, and the tray when `tray_port` names the status page
/// it should watch and `swarm-tray` sits next to this program; a second install replaces
/// the first.
pub fn install(state: &Path, args: &[String], tray_port: Option<u16>) -> anyhow::Result<()> {
    let me = std::env::current_exe().context("finding this program")?;
    // The service's files (its log, the Windows task) go in the state directory, which
    // a package installation has not made yet.
    std::fs::create_dir_all(state).with_context(|| format!("creating {}", state.display()))?;
    // A running service holds the old executable: stop it first.
    let _ = stop_service();
    // Installed by a package: run it where it is, so the package's upgrades reach the
    // service. Downloaded somewhere: copy it to where nothing moves it.
    let packaged = from_package(&me);
    let bin = if packaged {
        me.clone()
    } else {
        let bin = installed_binary(state);
        copy_self(&bin)?;
        bin
    };
    install_service(&bin, args, state)?;
    let Some(port) = tray_port else {
        crate::tray_start::remove()?;
        return Ok(());
    };
    let tray = me.with_file_name(crate::tray_start::TRAY_EXE);
    if !tray.exists() {
        println!(
            "No {} next to this program: no tray icon.",
            crate::tray_start::TRAY_EXE
        );
        return Ok(());
    }
    // The service runs by now: a tray that cannot start (no desktop session, say, over
    // SSH) is worth a warning, not a failed install.
    let started = (|| {
        let tray = if packaged {
            tray
        } else {
            let copy = installed_binary(state).with_file_name(crate::tray_start::TRAY_EXE);
            // A running tray holds its executable on Windows: stop it first.
            let _ = crate::tray_start::stop();
            copy_to(&tray, &copy)?;
            copy
        };
        crate::tray_start::install(&tray, port, state)
    })();
    if let Err(e) = started {
        eprintln!("No tray icon: {e:#}");
    }
    Ok(())
}

/// The options `install --machine` was given, in the state folder.
pub const OPTIONS_FILE: &str = "options.json";

/// Installs the agent for the whole computer and starts it: the program where only
/// administrators can change it, the state where only the agent can read it, and the
/// tray icon in every session, which says when somebody uses the computer.
#[cfg(windows)]
pub fn install_machine(state: &Path, args: &[String], tray_port: u16) -> anyhow::Result<()> {
    const ADMIN: &str = "installing for the whole computer needs an administrator: \
                         open the terminal with \"Run as administrator\"";
    let me = std::env::current_exe().context("finding this program")?;
    let _ = stop_service();
    let _ = crate::tray_start::stop_everywhere();
    let bin = if from_package(&me) {
        me.clone()
    } else {
        let bin = machine_program()?;
        copy_to(&me, &bin).context(ADMIN)?;
        let tray = me.with_file_name(crate::tray_start::TRAY_EXE);
        copy_to(&tray, &bin.with_file_name(crate::tray_start::TRAY_EXE)).with_context(|| {
            format!(
                "{} must be next to this program",
                crate::tray_start::TRAY_EXE
            )
        })?;
        bin
    };
    std::fs::create_dir_all(state).with_context(|| format!("creating {}", state.display()))?;
    for args in lock_commands(&state.display().to_string()) {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run("icacls", &args).context(ADMIN)?;
    }
    // For `check --machine`: which network, at which address.
    std::fs::write(state.join(OPTIONS_FILE), serde_json::to_vec(args)?)?;
    install_task(&windows_machine_task(&bin, args, state), state).context(ADMIN)?;
    println!("Installed the task \"{TASK_NAME}\". It starts with the computer.");
    crate::tray_start::install_everywhere(
        &bin.with_file_name(crate::tray_start::TRAY_EXE),
        tray_port,
        state,
    )
}

/// Ends the agent and the tray of a whole-computer installation, for a newer version to
/// take their place.
#[cfg(windows)]
pub fn stop_machine() -> anyhow::Result<()> {
    let _ = crate::tray_start::stop_everywhere();
    crate::tray_start::remove()?;
    remove_service()
}

#[cfg(not(windows))]
pub fn stop_machine() -> anyhow::Result<()> {
    bail!("installing for the whole computer is for Windows")
}

#[cfg(not(windows))]
pub fn install_machine(_: &Path, _: &[String], _: u16) -> anyhow::Result<()> {
    bail!("installing for the whole computer is for Windows")
}

/// Where the program of a whole-computer installation goes when no package put it there.
#[cfg(windows)]
fn machine_program() -> anyhow::Result<PathBuf> {
    let base =
        std::env::var_os("ProgramFiles").context("Windows does not say where Program Files is")?;
    Ok(PathBuf::from(base)
        .join("Swarm Agent")
        .join("swarm-agent.exe"))
}

/// Whether `exe` sits where the project's packages put it (`packaging/`): `/usr/bin`
/// (.deb, .rpm), `/usr/local/bin` (macOS .pkg), or a `Swarm Agent` folder (Windows
/// .msi).
pub fn from_package(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    if cfg!(windows) {
        dir.file_name().is_some_and(|n| n == "Swarm Agent")
    } else {
        dir == Path::new("/usr/bin") || dir == Path::new("/usr/local/bin")
    }
}

/// Stops and removes the service, then the state directory with the executable, the
/// client id and the log.
pub fn uninstall(state: &Path) -> anyhow::Result<()> {
    // The tray may run in other sessions too, where a task's end does not reach.
    #[cfg(windows)]
    let machine = crate::machine_state_dir().is_ok_and(|d| d == state);
    #[cfg(windows)]
    if machine {
        let _ = crate::tray_start::stop_everywhere();
    }
    crate::tray_start::remove()?;
    remove_service()?;
    // The program `install --machine` copied; one that a package put there is the
    // package's to remove, and a program cannot delete itself while it runs.
    #[cfg(windows)]
    if machine {
        let copy = machine_program()?;
        let me = std::env::current_exe()?.canonicalize().ok();
        if copy.exists() && copy.canonicalize().ok() != me {
            remove_folder(copy.parent().expect("a folder"))?;
        }
    }
    remove_folder(state)
}

/// Removes a folder. A process that just ended may hold its files a moment longer
/// (Windows locks a running executable): tries again for a few seconds.
fn remove_folder(dir: &Path) -> anyhow::Result<()> {
    let mut tries = 0;
    while dir.exists() {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => break,
            Err(_) if tries < 50 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => {
                return Err(e).with_context(|| format!("removing {}", dir.display()));
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_service(bin: &Path, args: &[String], state: &Path) -> anyhow::Result<()> {
    let path = unit_path()?;
    std::fs::create_dir_all(path.parent().expect("unit dir"))?;
    std::fs::write(&path, systemd_unit(bin, args, state))?;
    run("systemctl", &["--user", "daemon-reload"])?;
    run(
        "systemctl",
        &[
            "--user",
            "enable",
            "--now",
            &format!("{SERVICE_NAME}.service"),
        ],
    )?;
    println!(
        "Installed {}. It starts with your session; to start it at boot before anyone \
         logs in, run once: loginctl enable-linger",
        path.display()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn stop_service() -> anyhow::Result<()> {
    run(
        "systemctl",
        &["--user", "stop", &format!("{SERVICE_NAME}.service")],
    )
}

#[cfg(target_os = "linux")]
fn remove_service() -> anyhow::Result<()> {
    let path = unit_path()?;
    let unit = format!("{SERVICE_NAME}.service");
    if path.exists() {
        let _ = run("systemctl", &["--user", "disable", "--now", &unit]);
        std::fs::remove_file(&path)?;
        run("systemctl", &["--user", "daemon-reload"])?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_service(bin: &Path, args: &[String], state: &Path) -> anyhow::Result<()> {
    let path = plist_path()?;
    std::fs::create_dir_all(path.parent().expect("LaunchAgents"))?;
    std::fs::write(&path, launchd_plist(bin, args, state))?;
    run(
        "launchctl",
        &["bootstrap", &launchd_domain()?, &path.display().to_string()],
    )?;
    println!("Installed {}. It starts when you log in.", path.display());
    Ok(())
}

/// Unloads the agent and waits until launchd has let go of it: `bootout` returns before
/// the job is gone, and a `bootstrap` meanwhile fails ("Input/output error").
#[cfg(target_os = "macos")]
fn stop_service() -> anyhow::Result<()> {
    let target = format!("{}/{SERVICE_NAME}", launchd_domain()?);
    let loaded = || {
        Command::new("launchctl")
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
    bail!("launchd still holds {target} after 10 s")
}

#[cfg(target_os = "macos")]
fn remove_service() -> anyhow::Result<()> {
    let path = plist_path()?;
    let _ = stop_service();
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

#[cfg(windows)]
fn install_service(bin: &Path, args: &[String], state: &Path) -> anyhow::Result<()> {
    install_task(&windows_task(bin, args, state), state)?;
    println!("Installed the task \"{TASK_NAME}\". It starts when you log on.");
    Ok(())
}

/// Registers the agent's task from its definition and starts it.
#[cfg(windows)]
fn install_task(xml: &str, state: &Path) -> anyhow::Result<()> {
    // Task Scheduler reads the XML as UTF-16 with a byte-order mark.
    let task = state.join("task.xml");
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
            TASK_NAME,
            "/XML",
            &task.display().to_string(),
            "/F",
        ],
    )?;
    run("schtasks", &["/Run", "/TN", TASK_NAME])
}

#[cfg(windows)]
/// Ends the task and waits until it no longer runs: `/End` returns before the process
/// is gone, and its executable stays locked until then.
fn stop_service() -> anyhow::Result<()> {
    let running = || {
        Command::new("schtasks")
            .args(["/Query", "/TN", TASK_NAME, "/FO", "CSV", "/NH"])
            .output()
            .is_ok_and(|o| {
                o.status.success() && String::from_utf8_lossy(&o.stdout).contains("\"Running\"")
            })
    };
    if !running() {
        return Ok(());
    }
    run("schtasks", &["/End", "/TN", TASK_NAME])?;
    for _ in 0..100 {
        if !running() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    bail!("the task \"{TASK_NAME}\" still runs after 10 s")
}

#[cfg(windows)]
fn remove_service() -> anyhow::Result<()> {
    let _ = stop_service();
    let _ = run("schtasks", &["/Delete", "/TN", TASK_NAME, "/F"]);
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn install_service(_: &Path, _: &[String], _: &Path) -> anyhow::Result<()> {
    bail!("install is for Linux, macOS and Windows; run `swarm-agent run` instead")
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn stop_service() -> anyhow::Result<()> {
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn remove_service() -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Vec<String> {
        vec![
            "--join".into(),
            "ab$c%d\"e f".into(),
            "--power".into(),
            "50".into(),
        ]
    }

    #[test]
    fn a_whole_computer_task_starts_before_anyone_signs_in_as_local_service() {
        let t = windows_machine_task(
            Path::new(r"C:\Program Files\Swarm Agent\swarm-agent.exe"),
            &["--machine".into()],
            Path::new(r"C:\ProgramData\swarm-agent"),
        );
        assert!(t.contains("<BootTrigger>") && !t.contains("LogonTrigger"));
        assert!(t.contains("<UserId>S-1-5-19</UserId>") && !t.contains("InteractiveToken"));
        assert!(t.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(t.contains("run --machine"));
    }

    #[test]
    fn the_shared_state_is_the_agents_and_administrators_alone() {
        let c = lock_commands(r"C:\ProgramData\swarm-agent");
        // A folder somebody made there first is taken over before its rules are written.
        assert_eq!(c[0][1], "/setowner");
        let last = c.last().unwrap().join(" ");
        assert!(last.contains("/inheritance:r"));
        // Neither Users (545) nor Everyone (1-1-0).
        assert!(!last.contains("S-1-5-32-545") && !last.contains("S-1-1-0"));
    }

    #[test]
    fn package_locations_are_run_in_place() {
        if cfg!(windows) {
            assert!(from_package(Path::new(
                r"C:\Users\a\AppData\Local\Programs\Swarm Agent\swarm-agent.exe"
            )));
            assert!(!from_package(Path::new(
                r"C:\Users\a\Downloads\swarm-agent.exe"
            )));
        } else {
            assert!(from_package(Path::new("/usr/bin/swarm-agent")));
            assert!(from_package(Path::new("/usr/local/bin/swarm-agent")));
            assert!(!from_package(Path::new("/home/a/Downloads/swarm-agent")));
            assert!(!from_package(Path::new("/usr/bin/x/swarm-agent")));
        }
    }

    #[test]
    fn systemd_quotes_what_it_would_expand() {
        let unit = systemd_unit(Path::new("/home/a b/swarm-agent"), &args(), Path::new("/s"));
        assert!(unit.contains(
            r#"ExecStart="/home/a b/swarm-agent" "run" "--join" "ab$$c%%d\"e f" "--power" "50""#
        ));
        assert!(unit.contains(r#"Environment="SWARM_AGENT_STATE=/s""#));
        assert!(unit.contains("Nice=19"));
        assert!(unit.contains("CPUSchedulingPolicy=idle"));
    }

    #[test]
    fn launchd_escapes_xml() {
        let plist = launchd_plist(
            Path::new("/A&B/swarm-agent"),
            &["<x>".into()],
            Path::new("/s"),
        );
        assert!(plist.contains("<string>/A&amp;B/swarm-agent</string>"));
        assert!(plist.contains("<string>run</string>"));
        assert!(plist.contains("<string>&lt;x&gt;</string>"));
        assert!(plist.contains("<string>Background</string>"));
        assert!(plist.contains("<string>/s/agent.log</string>"));
    }

    #[test]
    fn windows_arguments_survive_the_command_line() {
        assert_eq!(windows_arg("plain"), "plain");
        assert_eq!(windows_arg(""), "\"\"");
        assert_eq!(windows_arg("a b"), "\"a b\"");
        assert_eq!(windows_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(
            windows_arg(r"C:\dir with space\"),
            r#""C:\dir with space\\""#
        );
        let task = windows_task(
            Path::new(r"C:\Users\a\swarm-agent.exe"),
            &args(),
            Path::new(r"C:\s"),
        );
        assert!(task.contains("<Priority>7</Priority>"));
        assert!(task.contains("<Command>C:\\Users\\a\\swarm-agent.exe</Command>"));
        assert!(task.contains(
            r#"<Arguments>run --join &quot;ab$c%d\&quot;e f&quot; --power 50</Arguments>"#
        ));
    }

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swarm-service-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The system's own checker accepts the plist, where there is one (macOS).
    #[test]
    fn plutil_accepts_the_plist() {
        let dir = scratch();
        let path = dir.join("swarm-agent.plist");
        std::fs::write(
            &path,
            launchd_plist(&dir.join("bin/swarm agent"), &args(), &dir),
        )
        .unwrap();
        match Command::new("plutil").arg("-lint").arg(&path).output() {
            Ok(out) => assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stdout)
            ),
            Err(_) => eprintln!("no plutil here; skipping"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// systemd's own checker accepts the unit, where there is one (Linux, CI).
    #[cfg(unix)]
    #[test]
    fn systemd_analyze_accepts_the_unit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch();
        // It checks that the program exists and may be run.
        let bin = dir.join("bin with space/swarm-agent");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let unit = dir.join("swarm-agent.service");
        std::fs::write(&unit, systemd_unit(&bin, &args(), &dir)).unwrap();
        match Command::new("systemd-analyze")
            .args(["verify", "--man=no"])
            .arg(&unit)
            .output()
        {
            Ok(out) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                // Only what concerns this unit counts; the host may warn about its own.
                let ours: Vec<&str> = text.lines().filter(|l| l.contains("swarm-agent")).collect();
                assert!(out.status.success() && ours.is_empty(), "{text}");
            }
            Err(_) => eprintln!("no systemd-analyze here; skipping"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
