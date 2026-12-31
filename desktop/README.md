# Рояк for the desktop

The app a volunteer opens: a window over the swarm agent ([spec 0030](../docs/specs/0030-desktop-app.md)).
The agent keeps running as a service on its own; the app shows what it does and changes
it. Built with Tauri 2 (Rust, the system web view) and Svelte, from the site's design
system in `web/src/app.css` and `web/src/lib/ui`.

- **Welcome** (no agent yet): the public network or a network by its code or join link,
  checked with the coordinator; when to compute; how much; one button installs the
  service.
- **Преглед**: the computer's state in words, a cell filled with honey to the power,
  pause, power, today's work in one sentence, the last units and their verdicts.
- **Активност**: units or computing time per hour (24 hours) or per day (30 days), totals.
- **Компютърът**: processor, memory, system, graphics card, which kinds of work run where.
- **Настройки**: network, when, battery floor, metered connections, the screen, CPU only,
  telemetry for a network, updates. Applying reinstalls the service with the new options.
- **За Рояк**: version, links, removal of the agent.

Signed in with the same account as the site ([spec 0031](../docs/specs/0031-app-accounts-and-jobs.md)):

- **Профил**: sign-in (the session in the system's credential store), the networks and
  roles, „Включи този компютър“ to join this computer's agent to one.
- **Задачи**: the chosen network's jobs, live; π, a picture, a neural-network sweep,
  questions for a language model, code written by a model, Python tests; results in the
  app (the render's picture, the answers, the leaderboard, the scores); cancel.
- **Агент** ([spec 0032](../docs/specs/0032-app-coding-agent.md)): a coding agent whose
  model runs on the network's computers. A project folder on this computer; tools to
  list, read, write and edit files, search and run commands, confined to the folder;
  modes Питай / Редакции / Авто; each change undoable; conversations kept per project.

## How it reaches the agent

For the account, through the coordinator's own API with the site's session, sent from
the Rust side (`src-tauri/src/account.rs`) with the coordinator's `Origin`; chat turns
with the `x-swarm-network` header. The agent's tools are in `src-tauri/src/workspace.rs`.

For the agent on this computer: only through its local API on `127.0.0.1:7710` (`/status`, `/activity`,
`/pause`, `/resume`, `/power`), from the app's Rust side, so the API still grants no
CORS to any page; and by running the `swarm-agent` it ships with (`install`,
`uninstall`), with only the options `run` knows. See `src-tauri/src/main.rs`.

## Install

The simplest way is the site's [/download](https://swarmrelay.duckdns.org/download): it offers
the file for the computer it is open on.

The installers are built by `.github/workflows/desktop-packages.yml` on each system, then
installed and started there before they are kept; a tag `desktop-v<version>` publishes
them as a release. Each carries its own `swarm-agent` and tray icon.

| System | File | Then |
|---|---|---|
| Windows 10/11 | `Rojak_<version>_x64-setup.exe` | Double-click. It installs for your user only, without administrator rights. |
| macOS 12+ (Apple silicon and Intel) | `Rojak_<version>_universal.dmg` | Open it and drag Рояк to Applications. |
| Debian, Ubuntu | `swarm-desktop_<version>_amd64.deb` | `sudo apt install ./swarm-desktop_*.deb` (it takes the place of the `swarm-agent` package) |
| Fedora, RHEL, openSUSE | `swarm-desktop-<version>-1.x86_64.rpm` | `sudo dnf install ./swarm-desktop-*.rpm` |
| Any Linux | `swarm-desktop_<version>_amd64.AppImage` | `chmod +x` it and run it. |

Not signed yet: Windows SmartScreen asks once (**More info → Run anyway**), macOS
refuses once (**System Settings → Privacy & Security → Open Anyway**).

## Build

```
pnpm install
./scripts/binaries.sh          # swarm-agent and swarm-tray for this computer, bundled with the app
pnpm tauri build --bundles app # src-tauri/target/release/bundle/macos/Рояк.app
```

For a Mac with both architectures: `TARGET=universal-apple-darwin ./scripts/binaries.sh`, then
`pnpm tauri build --target universal-apple-darwin --bundles app,dmg`. On Linux the package
is `swarm-desktop` (`src-tauri/tauri.linux.conf.json`) and its menu entry says Рояк.

`pnpm dev` opens the interface in a browser with a stand-in agent (`?state=welcome`,
`computing`, `waiting`, `paused`, `offline`), for design work. Checks: `pnpm check`,
`pnpm test:unit --run`, and `cargo test` in `src-tauri`; with a coordinator running,
`cargo test -- --ignored` signs in and chats through it (see the test for its variables).
`?signed` in the browser starts the stand-in signed in.

The Tauri crate is its own Cargo workspace: it needs a system web view (WebKitGTK on
Linux), which the rest of the project's builds and CI do not.
