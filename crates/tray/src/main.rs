//! `swarm-tray`: the agent's icon in the taskbar or menu bar (spec 0022, step 6). It shows
//! what the agent on this computer does, and pauses it, changes its power and opens its
//! status page, all through the agent's own status API on 127.0.0.1. It is a separate
//! program on purpose: the agent stays a headless service, and a tray that is closed or
//! crashes never stops the computing.

// A program of the taskbar, not of a console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod icon;
mod model;

use client::Agent;
use model::{Look, Status, View, view};
use std::{sync::mpsc, time::Duration};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu},
};

/// The agent's status page port, as `swarm-agent install --status-port` sets it.
const DEFAULT_PORT: u16 = 7710;
const POLL: Duration = Duration::from_secs(2);
const POWERS: [u32; 4] = [25, 50, 75, 100];
const ICON_SIZE: u32 = 32;

enum Msg {
    Status(Option<Status>),
    Menu(MenuId),
}

/// What a click asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Pause(bool),
    Power(u32),
    Open,
    Quit,
}

struct Ui {
    tray: TrayIcon,
    menu: Menu,
    line: MenuItem,
    pause: MenuItem,
    power_menu: Submenu,
    powers: Vec<CheckMenuItem>,
    open: MenuItem,
    quit: MenuItem,
    shown: Option<View>,
}

impl Ui {
    /// On a shared computer the icon says when somebody uses it, so there is no closing it.
    fn new(shared: bool) -> Result<Self, String> {
        let line = MenuItem::new("Рояк", false, None);
        let pause = MenuItem::new("Пауза", true, None);
        let powers: Vec<CheckMenuItem> = POWERS
            .iter()
            .map(|p| CheckMenuItem::new(format!("{p} %"), true, false, None))
            .collect();
        let refs: Vec<&dyn tray_icon::menu::IsMenuItem> = powers
            .iter()
            .map(|p| p as &dyn tray_icon::menu::IsMenuItem)
            .collect();
        let power_menu = Submenu::with_items("Мощност", true, &refs).map_err(|e| e.to_string())?;
        let open = MenuItem::new("Отвори Рояк", true, None);
        let quit = MenuItem::new("Затвори иконата", !shared, None);
        let menu = Menu::with_items(&[
            &line,
            &PredefinedMenuItem::separator(),
            &pause,
            &power_menu,
            &open,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip("Рояк");
        let tray = with_icon(tray, icon_of(Look::Absent)?)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tray,
            menu,
            line,
            pause,
            power_menu,
            powers,
            open,
            quit,
            shown: None,
        })
    }

    /// Shows `v`, touching only what changed (a menu rebuilt while open would close).
    fn show(&mut self, v: View) {
        if self.shown.as_ref() == Some(&v) {
            return;
        }
        if self.shown.as_ref().map(|s| s.look) != Some(v.look)
            && let Ok(icon) = icon_of(v.look)
        {
            set_icon(&self.tray, icon);
        }
        let _ = self.tray.set_tooltip(Some(&v.line));
        self.line.set_text(&v.line);
        self.pause.set_text(if v.paused {
            "Продължи"
        } else {
            "Пауза"
        });
        self.pause.set_enabled(v.reachable);
        self.power_menu.set_enabled(v.may_set_power);
        self.open.set_enabled(v.reachable);
        for (item, p) in self.powers.iter().zip(POWERS) {
            item.set_checked(v.power == Some(p));
        }
        // The Linux backend sends the menu over D-Bus as it was when set: send it again.
        if cfg!(target_os = "linux") {
            self.tray.set_menu(Some(Box::new(self.menu.clone())));
        }
        self.shown = Some(v);
    }

    fn action(&self, id: &MenuId) -> Option<Action> {
        if id == self.pause.id() {
            return Some(Action::Pause(
                !self.shown.as_ref().is_some_and(|v| v.paused),
            ));
        }
        if id == self.open.id() {
            return Some(Action::Open);
        }
        if id == self.quit.id() {
            return Some(Action::Quit);
        }
        self.powers
            .iter()
            .zip(POWERS)
            .find(|(item, _)| item.id() == id)
            .map(|(_, p)| Action::Power(p))
    }
}

// macOS draws a template icon in the menu bar's own colour (light or dark); the other
// systems show the icon's own colours. The template calls exist on macOS only.
#[cfg(target_os = "macos")]
fn with_icon(b: TrayIconBuilder, icon: Icon) -> TrayIconBuilder {
    b.with_icon_templated(icon)
}

#[cfg(not(target_os = "macos"))]
fn with_icon(b: TrayIconBuilder, icon: Icon) -> TrayIconBuilder {
    b.with_icon(icon)
}

#[cfg(target_os = "macos")]
fn set_icon(tray: &TrayIcon, icon: Icon) {
    let _ = tray.set_icon_templated(Some(icon));
}

#[cfg(not(target_os = "macos"))]
fn set_icon(tray: &TrayIcon, icon: Icon) {
    let _ = tray.set_icon(Some(icon));
}

fn icon_of(look: Look) -> Result<Icon, String> {
    Icon::from_rgba(icon::rgba(look, ICON_SIZE), ICON_SIZE, ICON_SIZE).map_err(|e| e.to_string())
}

/// The desktop app's bundle id (spec 0030): on macOS the menu opens the app when it is
/// installed, and the status page otherwise.
#[cfg(target_os = "macos")]
const APP_ID: &str = "org.swarmrelay.desktop";

/// Opens the desktop app, or the agent's page in the default browser.
fn open_page(port: u16) {
    #[cfg(target_os = "macos")]
    if std::process::Command::new("open")
        .args(["-b", APP_ID])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }
    let url = format!("http://127.0.0.1:{port}/");
    let result = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&url).spawn()
    };
    if let Err(e) = result {
        eprintln!("opening {url}: {e}");
    }
}

/// Runs an action on its own thread (the menu stays responsive), then asks for a fresh
/// status at once.
fn perform(agent: Agent, action: Action, poke: &mpsc::Sender<()>) {
    let poke = poke.clone();
    std::thread::spawn(move || {
        let result = match action {
            Action::Pause(p) => agent.pause(p),
            Action::Power(p) => agent.set_power(p),
            Action::Open => {
                open_page(agent.port);
                Ok(())
            }
            Action::Quit => Ok(()),
        };
        if let Err(e) = result {
            eprintln!("{action:?}: {e}");
        }
        let _ = poke.send(());
    });
}

/// Reads the agent's status every two seconds, or at once when poked, and hands it on.
fn poll(agent: Agent, poke: mpsc::Receiver<()>, send: impl Fn(Msg) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        loop {
            if !send(Msg::Status(agent.status().ok())) {
                return;
            }
            match poke.recv_timeout(POLL) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

/// Tells the agent of a shared computer how this session is used, at every look.
#[cfg(windows)]
fn say_who_is_here(agent: Agent) {
    let Some(session) = os_probe::this_session() else {
        return;
    };
    std::thread::spawn(move || {
        loop {
            let idle = user_idle::UserIdle::get_time()
                .ok()
                .map(|t| t.duration().as_millis() as u64);
            let screen = os_probe::screen_busy() == Some(true);
            // An agent that does not answer computes nothing either.
            let _ = agent.report(session, idle, screen);
            std::thread::sleep(POLL);
        }
    });
}

#[cfg(not(windows))]
fn say_who_is_here(_: Agent) {}

fn port_from_args() -> u16 {
    let args: Vec<String> = std::env::args().collect();
    match args.iter().position(|a| a == "--port") {
        Some(i) => args
            .get(i + 1)
            .and_then(|p| p.parse().ok())
            .unwrap_or(DEFAULT_PORT),
        None => DEFAULT_PORT,
    }
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("swarm-tray {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let agent = Agent {
        port: port_from_args(),
    };
    let shared = std::env::args().any(|a| a == "--shared");
    if shared {
        say_who_is_here(agent);
    }
    if let Err(e) = run(agent, shared) {
        eprintln!("swarm-tray: {e}");
        std::process::exit(1);
    }
}

/// Linux: the StatusNotifierItem backend runs its own thread, so a plain loop will do.
#[cfg(target_os = "linux")]
fn run(agent: Agent, shared: bool) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<Msg>();
    let menu_tx = tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = menu_tx.send(Msg::Menu(e.id));
    })));
    let (poke_tx, poke_rx) = mpsc::channel();
    let mut ui = Ui::new(shared)?;
    poll(agent, poke_rx, move |m| tx.send(m).is_ok());
    for msg in rx {
        match msg {
            Msg::Status(s) => ui.show(view(s.as_ref())),
            Msg::Menu(id) => match ui.action(&id) {
                Some(Action::Quit) => return Ok(()),
                Some(a) => perform(agent, a, &poke_tx),
                None => {}
            },
        }
    }
    Ok(())
}

/// macOS and Windows: the tray and its menu live on the main thread's event loop.
#[cfg(not(target_os = "linux"))]
fn run(agent: Agent, shared: bool) -> Result<(), String> {
    use tao::{
        event::{Event, StartCause},
        event_loop::{ControlFlow, EventLoopBuilder},
    };
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    // A menu-bar program: no Dock icon, no app menu.
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let menu_proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = menu_proxy.send_event(Msg::Menu(e.id));
    })));
    let status_proxy = event_loop.create_proxy();
    let (poke_tx, poke_rx) = mpsc::channel();
    let mut poke_rx = Some(poke_rx);
    let mut ui: Option<Ui> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // The tray must be made once the loop runs (macOS).
            Event::NewEvents(StartCause::Init) => match Ui::new(shared) {
                Ok(u) => {
                    ui = Some(u);
                    if let Some(rx) = poke_rx.take() {
                        let proxy = status_proxy.clone();
                        poll(agent, rx, move |m| proxy.send_event(m).is_ok());
                    }
                }
                Err(e) => {
                    eprintln!("swarm-tray: {e}");
                    *control_flow = ControlFlow::ExitWithCode(1);
                }
            },
            Event::UserEvent(Msg::Status(s)) => {
                if let Some(u) = ui.as_mut() {
                    u.show(view(s.as_ref()));
                }
            }
            Event::UserEvent(Msg::Menu(id)) => match ui.as_ref().and_then(|u| u.action(&id)) {
                Some(Action::Quit) => *control_flow = ControlFlow::Exit,
                Some(a) => perform(agent, a, &poke_tx),
                None => {}
            },
            _ => {}
        }
    })
}
