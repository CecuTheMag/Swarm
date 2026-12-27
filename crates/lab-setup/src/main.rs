//! Run by the whole-computer installer (packaging/windows/swarm-lab.wxs) before it changes
//! anything: `lab-setup <the .msi's path> <JOIN> <UILevel>`. Ends with 0 when there is a
//! code to join with, given or in the file's name; else says what is missing, unless the
//! installation is silent, and ends with 1, which stops the installer.

#![cfg_attr(windows, windows_subsystem = "windows")]

/// Windows Installer's `UILevel` of a silent installation (`/qn`).
const SILENT: &str = "2";

const MISSING: &str = "Инсталаторът не знае в коя мрежа да включи компютъра. Изтеглете го \
от страницата на мрежата си („Добави компютри“) и не променяйте името му: кодът е в него.\n\n\
Нищо не е променено.\n\n\
The installer does not know which network this computer should join. Download it from your \
network's page (“Add computers”) and keep its name: the code is in it.\n\n\
Nothing has been changed.";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", String::as_str);
    if protocol::installer_code(arg(0), arg(1)).is_some() {
        return;
    }
    if arg(2) != SILENT {
        say(MISSING);
    }
    std::process::exit(1);
}

#[cfg(windows)]
fn say(text: &str) {
    os_probe::message("Рояк", text);
}

#[cfg(not(windows))]
fn say(text: &str) {
    eprintln!("{text}");
}
