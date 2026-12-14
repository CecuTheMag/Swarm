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

## How it reaches the agent

Only through the agent's local API on `127.0.0.1:7710` (`/status`, `/activity`,
`/pause`, `/resume`, `/power`), from the app's Rust side, so the API still grants no
CORS to any page; and by running the `swarm-agent` it ships with (`install`,
`uninstall`), with only the options `run` knows. See `src-tauri/src/main.rs`.

## Build

```
pnpm install
./scripts/binaries.sh          # swarm-agent and swarm-tray for this computer, bundled with the app
pnpm tauri build --bundles app # src-tauri/target/release/bundle/macos/Рояк.app
```

`pnpm dev` opens the interface in a browser with a stand-in agent (`?state=welcome`,
`computing`, `waiting`, `paused`, `offline`), for design work. Checks: `pnpm check`,
`pnpm test:unit --run`, and `cargo test` in `src-tauri`.

The Tauri crate is its own Cargo workspace: it needs a system web view (WebKitGTK on
Linux), which the rest of the project's builds and CI do not.
