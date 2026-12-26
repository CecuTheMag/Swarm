# 0022 — Native agent

Status: build order steps 1–5 built 8–9 December 2026: `worker-core` extracted, the
agent runs headless on every core, π, the path tracer and the neural sweep on the GPU,
installs as a service with a status page and the rules that yield to the user, sends
idle telemetry that the console shows, and has installers for the three systems. Steps
6–7 planned. See "Built" at
the end.

## Why

A browser tab is the right way to join in one minute, from a phone, with nothing to
install. It is the wrong way to _stay_: a school that uses Рояк more than twice wants a
program that starts with the computer, runs quietly in the background, survives the tab
being closed, and can use all of the machine. The jury's advice (НЕТИТ, December 2026)
was a native application for Windows, macOS and Linux. The same agent also unlocks three
things the browser cannot do:

- **Staying connected.** Chrome throttles hidden tabs and the 30 s idle timer can drop
  them (`REVIEW.md`, "Background tabs"). A service has no such limit.
- **Real idle measurement.** The agent can sample the machine's load and the user's
  input, so the "about 75 % idle" figure stops being a timetable estimate and becomes
  data (see "Idle telemetry").
- **Memory and engines the browser will not give.** A browser caps a tab's memory and a
  GPU buffer; a native process can hold a share of a model that does not fit anywhere
  else (the revised spec 0017) and run pinned scientific engines.

The browser stays: it is the zero-install door, the phone door and the demo door.

## What it is

One Rust program, `swarm-agent`, per operating system, that speaks the existing worker
protocol (`Backend::Native` already exists in `protocol`). It is not a second product:
the same coordinator, the same templates, the same verification.

```
crates/
  worker-core/   the protocol loop and unit dispatch (extracted from sim-worker)
  sim-worker/    worker-core + fault injection, for tests and load (unchanged behaviour)
  agent/         worker-core + wgpu + operating-system integration  ← new
```

`sim-worker` already speaks the protocol over rustls and computes π, path-tracer, neural
sweep, timetable and program units with the reference kernels, so the first agent is
mostly an extraction, not a rewrite.

## Compute

| Path | How | Notes |
|---|---|---|
| CPU | the reference kernels in `crates/kernels`, `timetable`, `programs` | Exists. Multi-core: one unit per core, bounded by `max_power`. |
| GPU | `wgpu` running the **same WGSL** the browser runs, on Vulkan, Metal and DX12 | New. The kernel source's SHA-256 is the template's pin; the agent refuses a different one, as the browser does. |

- A GPU answer from the agent is checked exactly as a browser GPU's is: exact match for
  integer templates, tolerance and the near-tie rule for float ones (spec 0004). Nothing
  about verification changes.
- `unsafe_code = "forbid"` stays on in our crates. `wgpu` has its own unsafe inside; we
  only call its safe API.
- No GPU, or a driver that fails its self-check, falls back to the CPU path and says so
  in `DeviceInfo`.

## Running it

**Phase A: headless first.**

- `swarm-agent run` in the foreground; `swarm-agent install` registers it with the
  operating system: a systemd user unit (Linux), a launchd agent (macOS), a scheduled
  task or service (Windows). `uninstall` removes everything it created.
- A status page on `127.0.0.1` only (state, units done, power, network joined, pause
  button). No remote access to it.
- Joining: a join link or code, exactly as for the browser (spec 0010).

**Phase B: tray and window.** A tray icon with pause, power and "which network" on top of
the same core. The UI toolkit is decided when phase A is green: Tauri 2 reusing the
existing Svelte pages is the default, because the worker page already exists. (Decided
on 10 December: a small tray program over the status page instead; the window is the
status page itself. Why: below, under "10 December".)

**Resource rules, always on.**

- Never above the network's `max_power` (the control message, spec 0010) or the
  working-hours window.
- Pause while the user is active unless the owner chose "always" (input idle > N
  minutes is the default gate for lab PCs in use), on battery below a threshold, on
  metered connections, and while a full-screen application has the GPU.
- Low priority: `nice` / below-normal priority class / background QoS, so a lesson is
  never slowed by a unit.

## Idle telemetry (answers "how did you prove the 75 %?")

Opt-in at install, chosen by the school's administrator, off by default.

- Every 60 s the agent records: CPU load (all cores), GPU load where the driver reports
  it, whether the user was active (input in the last N minutes), on battery or not.
  Nothing else: no process names, no window titles, no files, no input contents.
- It sends **hourly aggregates** per device (minutes idle, minutes in use, minutes
  computing), not the stream. The network's owner sees them per device and per lab.
- **Definition, written down so it can be challenged:** a minute is _idle_ when the
  machine was on, no user input for N minutes, and CPU load below 10 %. "Idle share" is
  idle minutes over minutes the machine was on during the lab's opening hours. The
  timetable's "no class in the room" figure and this one are reported side by side.
- A new protocol message carries it, optional on both sides. (Not a version bump, as
  first written: the coordinator refuses any `hello` of another version, so a bump would
  have shut out every browser. An additive message that browsers never send needs none.)
- Result in `docs/measurements.md` after at least two weeks on at least one real lab. Until
  then the competition documents keep saying "estimate from the timetable".

## Security of the agent

- It only runs **pinned code**: kernels and models by SHA-256, programs in the existing
  fuel-limited interpreter. Phase A runs no native binary a job supplies. Third-party
  scientific engines come later, one spec each, as hash-pinned WASM or hash-pinned
  native builds, sandboxed.
- Connection security (TLS only, device keys, pinning) is spec 0023 and ships with the
  agent, not after it.
- **Updates**: signed with a key the owner holds (minisign-style Ed25519), checked
  before install, no downgrades, update channel served from the coordinator's own
  origin. An agent that cannot verify an update keeps running the old one.
- The agent runs as the user, never as an administrator or root, and asks for no
  inbound port.

## Packaging

| OS | Artifact | Note |
|---|---|---|
| Windows | installer (`.msi` or NSIS) | unsigned builds trigger SmartScreen |
| macOS | `.pkg` / `.dmg`, Apple silicon and Intel | unnotarised builds are blocked by Gatekeeper |
| Linux | `.deb`, `.rpm`, AppImage, and a plain tarball | |

Built by GitHub Actions on a Windows, macOS and Linux matrix; release artifacts carry
checksums. **(owner)** Windows code-signing and Apple notarisation need paid accounts
and the owner's identity; until then the installers work with a documented warning
click, and the demo uses a pre-installed machine.

## Acceptance criteria

1. `swarm-agent` joins the public network over `wss://`, completes π, path-tracer, neural
   sweep, timetable and program units, and the coordinator accepts them.
2. On a machine with a GPU, π, path-tracer and neural-sweep units run through `wgpu` and
   agree with the CPU reference (exact for π and the integer parts, within the existing
   tolerance for float ones); a unit with a wrong kernel hash is refused.
3. Closing the terminal or the login session does not disconnect an installed agent; a
   reboot starts it; `uninstall` leaves nothing behind.
4. The agent never exceeds `max_power` on average over a minute, and stops within 5 s of
   user input when the "yield to the user" rule is on.
5. With telemetry on, a day on a test machine produces hourly aggregates whose idle share
   matches a hand-checked reading (`top`/Task Manager) within a few percent.
6. A signed update installs; a tampered or downgraded one is refused.
7. Installers for the three systems are built in CI and install on a clean machine of each.

## How it is verified

- `cargo nextest` for the extracted `worker-core`, with `sim-worker`'s existing tests
  (including the end-to-end tests against a real coordinator) passing unchanged.
- GPU parity: a CI job on Linux with a software Vulkan driver (lavapipe, as the browser
  tests already use SwiftShader) compares `wgpu` output with the reference kernels.
- Idle sampler: unit tests with a fake clock and fake load readings, including the edge
  cases of the definition (input at minute N, load at exactly 10 %).
- Service install and uninstall: scripted on a clean VM or container per OS where it can
  run in CI; Windows and macOS runs by hand on the owner's machines are recorded in
  `docs/measurements.md`.
- A real two-week idle measurement on a school lab. **(owner)**: the lab, the
  administrator's consent.

## Build order

1. Extract `worker-core` from `sim-worker`; `agent` runs headless on the CPU against the
   public server. Tests unchanged.
2. `wgpu`: π first (exact, small), then the path tracer and the neural sweep.
3. Service install, status page, resource rules.
4. Idle telemetry and its protocol message.
5. Packaging and the three-OS CI matrix.
6. Tray window.
7. Signed updates.

## Not in this spec

- Splitting one model across devices, and the native engines (docking, solvers): their own
  specs, which depend on this one.
- Mobile apps. Phones keep using the browser.
- Anything that needs a native binary supplied by a job.

## Owner needs

Windows and macOS test machines, a lab willing to run the telemetry for two weeks, code
signing and notarisation accounts, the update signing key.

## Built (8 December 2026): steps 1 and 2 (π)

- **`crates/worker-core`**: the protocol loop, downloads (checked by hash), TLS with an
  optional private CA, and the reference kernels, moved out of `sim-worker`. What
  computes a unit is an `Engine`. The loop now computes up to `parallel` units at once as
  one device, keeps units still being computed alive with heartbeats, and, with
  `power` set, rests each slot `t × (100 − p) / p` after a unit of `t`, using the lower
  of its own power and the network's `max_power`. `sim-worker` keeps its options and
  behaviour (one unit at a time, no rest) with its faults as an engine; the whole
  test suite passes unchanged.
- **`crates/agent`, binary `swarm-agent`**: `swarm-agent run [--url] [--join] [--power]
  [--threads] [--cpu-only] [--ca]` and `swarm-agent info`.
  - Connects only over `wss://`, except to this machine (spec 0023 L3); certificates
    are always checked, with the public roots or `--ca`.
  - Keeps its client id in its state directory, so its reputation survives restarts.
  - One slot per core, at most `MAX_LEASES_PER_WORKER` (8, now a protocol constant
    the coordinator's default also uses): a coordinator closes a connection that asks for
    more. A machine with more cores uses 8 of them for now.
  - Each template is pinned to the hash of the same file the coordinator hashes; a unit
    with another hash is refused. Language-model units are refused as unfit, and the
    agent reports no GPU buffer, so the coordinator sends it none.
  - **GPU**: `templates/pi/pi.wgsl`, unchanged, through `wgpu` 31, dispatched in chunks
    as the browser does. It runs only after reproducing every known answer in
    `templates/pi/vectors.json`; otherwise the CPU computes. π units go to the GPU when
    it is free and to the reference kernel on a CPU core when it is not, which gives the
    same bits.
  - Reconnects after a lost connection (1 s doubling to 60 s); stops on Ctrl-C or
    SIGTERM.

Checked: unit tests for the URL rule, the pins, the kept id, the rest formula and the GPU
against the reference (CI runs that one on lavapipe with `SWARM_REQUIRE_GPU=1`). On the
M1 Max (Metal): a local coordinator with redundancy 2, an agent computing every π unit on
its GPU (`--threads 1`) and other devices on the CPU: all 16 units of 2²⁴+1 samples
agreed. The busy share at `--power` 100 / 50 / 25 measured 1.00 / 0.50 / 0.25. It joins the
public server over `wss://` with the public roots.

**9 December: the path tracer and the neural sweep on the GPU** (step 2 done).

- `templates/pt/pt.wgsl` and `templates/nn/nn.wgsl`, unchanged, dispatched as
  `web/src/lib/gpu/pt.ts` and `nn.ts` dispatch them: the path tracer in chunks of
  2¹⁶ paths, the network 20 steps per submission inside a validation error scope, so a
  rejected command fails the unit instead of returning the initial weights. The
  network starts from the reference's initial weights (`kernels::nn::init_layers`) and
  the built-in datasets, as the browser takes them from its WebAssembly reference.
- Each kernel must reproduce its template's vectors first: π and the network exactly
  (score, loss curve and the weights' digest, all six including two on MNIST), path
  tracer tiles within the coordinator's tolerance, the rule now shared from
  `protocol::templates::pt::tiles_agree`. A kernel that fails leaves its template to
  the CPU; the others still run on the GPU.
- `swarm-agent info` lists what the GPU computes.

Checked: the agent's GPU test (π across chunks to the bit, a 32×24 tile at 256 paths
over four dispatches within tolerance, a 2-layer network of 45 steps over three
submissions to the bit) on Metal (M1 Max) and on lavapipe (llvmpipe, Linux), which CI
runs. On a coordinator with redundancy 2, an agent computing everything on its GPU
(`--threads 1`) against a CPU `sim-worker`: 64 path-tracer tiles agreed, and all 16 MNIST
networks of a sweep had the same digest as the CPU's.

**9 December: the service, the status page and the resource rules** (step 3).

- `swarm-agent install [run options]` copies the executable into the state directory
  and registers it for the user who runs it: a systemd user unit (Linux, `Nice=19`,
  idle CPU and I/O scheduling), a launchd agent (macOS, `ProcessType` Background,
  `Nice` 19, log in the state directory), a Task Scheduler task at log-on (Windows,
  priority 7). It restarts after a crash; a second install replaces the first.
  `uninstall` removes the service and the state directory (executable, client id,
  pause, log). Linux starts it with the session; `loginctl enable-linger` starts it at
  boot.
- **Status page** on `127.0.0.1:7710` (`--status-port`, 0 off), in Bulgarian: state,
  network, units, power, GPU, and a pause button that is kept across restarts. It
  answers only requests that name it (`Host`), and pause/resume need a header another
  site cannot send.
- **Rules** (`--when idle|always`, `--idle-minutes 5`, `--battery-min 30`), read every
  2 s: hold while paused here, while discharging below the minimum, and, with `idle`,
  until nobody has used the keyboard or mouse for the set minutes. Idle time from the
  system on macOS and Windows, from logind's idle hint on Linux (desktops set it once
  the session idles); where it cannot be read, the agent computes at low priority and
  says so. Holding back leaves the network: the coordinator gives the units held to
  other devices. π and path-tracer units stop part-way (between chunks on the GPU,
  between pieces on the CPU); a network, timetable or program unit on the CPU
  finishes first, at the lowest priority. Metered connections and a full-screen
  application on the GPU are not detected yet (built on 10 December: see "Screen and
  metered connection" below).

Checked on this Mac: pause on the page took the agent from 8 busy cores (775 % CPU) to
0 % within about 4 s as `ps` reports it; its 8 units went back as released; resume
reconnected. A request without the header got 403, another `Host` 421. As a launchd
service: running at nice 19, restarted after `kill -9`, reinstalled three times with
other options, and after `uninstall` no process, plist, state or page was left.
`plutil -lint` accepts the plist; `systemd-analyze verify` the unit (Linux, in CI). A
CI job installs, reads the page and uninstalls on macOS and Windows runners.

**9 December: idle telemetry** (step 4).

- `swarm-agent install --join CODE --telemetry` (only with `--join`: the public network
  keeps none, so volunteers' home computers leave no usage pattern on the server).
  Every minute the agent notes four facts: input within `--idle-minutes`, the share of
  the processor used by the other programs (`sysinfo`: all of it minus the agent's own),
  whether it was computing, whether on battery. GPU load is not read: no driver reports
  it portably. The minutes go into hourly counts kept in `telemetry.json` in the state
  directory (two weeks at most), so a restart or days offline lose nothing.
- `telemetry` (worker → coordinator, the finished hours and the one in progress) right
  after connecting and every 10 minutes; `telemetry_stored` answers, and the agent forgets
  the finished hours up to it. The coordinator keeps the consistent ones in
  `device_hours` (per device of the network, the latest value of an hour winning),
  dropping hours that cannot be true, lie in the future or are over 30 days old.
- `GET /api/networks/{id}/telemetry?from&to&open_from&open_to&weekdays` (any member):
  per device and in total, minutes on, idle, in use, computing and on battery, and the
  idle share, during opening hours in the network's time zone (08–15 on school days of
  the last two weeks by default). The console's new tab „Заетост“ shows it, with the
  definition in words.
- A machine that is off, or whose agent is not running, adds no minutes; at a login
  screen with no one logged in the agent runs only with `loginctl enable-linger`
  (Linux) or as a system service (later), so the minutes on are those of a session.

Checked: unit tests of the counting (each kind of minute, hours closing and surviving a
restart, the cap at 60 minutes and two weeks); a coordinator test of storing, the latest
value winning, the checks, the public network keeping none, the report's opening hours,
weekdays and roles. A real run: an agent with telemetry on this Mac against the
development coordinator; the console's „Заетост“ showed its minutes (in use, on battery,
as the Mac was), and an empty state outside the opening hours.

**9 December: installers** (step 5). How to install and use them: [docs/agent.md](../agent.md).

| System | Built | Installs to |
|---|---|---|
| Linux x86_64 and aarch64 | `.deb` (cargo-deb), `.rpm` (cargo-generate-rpm), `.tar.gz` | `/usr/bin` |
| macOS, one universal binary (Apple silicon + Intel, `lipo`) | `.pkg` (`pkgbuild`), `.tar.gz` | `/usr/local/bin` |
| Windows x86_64 | per-user `.msi` (WiX 5), `.zip` | `%LOCALAPPDATA%\Programs\Swarm Agent`, added to the user's PATH; no administrator rights |

- `packaging/linux.sh`, `macos.sh`, `windows.ps1` build them (`just package` on the
  machine at hand); the "Agent packages" workflow builds all on their own runners,
  installs each on a clean one, runs it, and removes it. A tag `agent-v<version>`
  publishes them as a release with `SHA256SUMS`.
- A package only puts the program in place; `swarm-agent install --join CODE` makes
  the service. Run from where a package put it, the service uses that executable
  instead of a copy, so the package's upgrades reach it after a restart.
- Removing the Windows app runs `swarm-agent uninstall` first (task and state gone);
  on Linux and macOS, `swarm-agent uninstall` comes before removing the package
  (docs/agent.md), as a package manager running as root cannot reach a user's service.
- Not signed: SmartScreen and Gatekeeper ask once (docs/agent.md says how).
  **(owner)** Code-signing and notarisation accounts.
- AppImage moves to step 6: it bundles desktop applications, and the tray is the first
  one; the tarball serves the headless agent on any Linux meanwhile. (Step 6 found it
  unnecessary: see "10 December".) WiX stays at 5,
  the last version without the maintenance-fee licence of WiX 6 and later.

Checked here: the macOS universal package built on this Mac (both halves run, the Intel
one under Rosetta, the GPU found by both); the Linux packages built for aarch64 in a
container, the `.deb` installed and run on Debian and the `.rpm` installed, run and
removed on Fedora. The workflow's run on the three systems is in its log.

**10 December: tray icon** (step 6).

- `swarm-tray` (crates/tray) is a program of its own, next to `swarm-agent` in every
  package. It shows a hexagon in the menu bar or the notification area (filled while it
  computes, an outline while it waits, faint when the agent does not answer), a line
  saying what the agent does, **Пауза / Продължи**, **Мощност** 25/50/75/100 %, a link to
  the status page, and **Затвори иконата**. It talks only to the agent's status page on
  `127.0.0.1` (the same endpoints and header as the page's buttons), so it has no rights
  the page lacks, and the agent runs the same without it.
- Power is now a setting of the running agent: the status page and the tray change it
  at once (`POST /power`, 1-100, from this machine only), and it is kept across restarts
  in the state directory; `--power` at install sets the starting value. The network's
  cap still lowers it.
- `swarm-agent install` starts the tray at log-in when it sits next to the agent and the
  status page is on: a launchd agent limited to the graphical session (macOS; started
  again after a crash, not after **Затвори иконата**), a second scheduled task at log-on
  (Windows), an XDG autostart entry (Linux desktops). `--no-tray` leaves it out;
  `uninstall` removes it with the service.
- Why not Tauri: Tauri brings a web view (WebKitGTK on Linux, a hundred megabytes of
  dependencies in a lab image) for a menu of six items, and the window it would show
  already exists as the status page. The tray uses `tray-icon` (the library Tauri uses
  underneath): on Linux through StatusNotifierItem over D-Bus in pure Rust, so the binary
  links only libc, which also makes an AppImage unnecessary (the tarball runs on any
  Linux, and so does the tray).

Checked: unit tests of the menu's lines, the icon's three looks, the HTTP client (plain
and chunked answers, against a real agent) and the log-in files (`plutil -lint` on macOS,
`desktop-file-validate` on Linux); on this Mac, a real install: both launchd jobs
running, the icon in the menu bar following the agent (outline while connecting, filled
when connected, outline when paused), a killed tray started again by launchd, and
`uninstall` removing both jobs, both files and the state; the menu's actions through the
same endpoints the menu calls; Linux in a container (clippy, tests, `ldd`); the packages'
installs and removals in the workflow. A Linux desktop and Windows on real screens: the
home test.

**10 December: more than 8 cores.** A connection could hold 8 units, so the agent used
8 cores at most. Now `hello` says how many units the device computes at once
(`parallel`, one per core), and the coordinator lets the connection hold half as many
again, so each core has its next unit ready: never fewer than 8, never more than 96
(`protocol::lease_limit`), said in `welcome` as `max_leases`. The browser says nothing
and keeps 8. Older coordinators omit `max_leases`: the agent asks for 8 first and the
rest only after `welcome` allows them, so it never asks an old one for too many. The
ceiling bounds what a device that lies about its cores can hold, as leases already
expire and are re-issued. `sim-worker --parallel` acts as such a device for load tests.

Checked: a unit test of the limit; a coordinator test (a plain device held to 8, a
16-core one to 24, one claiming 10,000 to 96, a 25th request refused, and a simulated
16-core worker holding 24 units at once through the `welcome` top-up). Measured on this
Mac (docs/measurements.md): 10 slots against 8 on an M1 Max make no measurable
difference, as its two extra cores are efficiency cores; the gain belongs to PCs with
more than 8 equal cores, still to be measured on one.

**10 December: screen and metered connection.** Two more reasons to hold back, read
every 2 s (the screen) and 30 s (the connection), and shown on the status page and in
the tray:

- *A program keeps the screen on, or runs full screen*: a film, a game, a presentation,
  a call. It holds even with `--when always`, because nobody touches the keyboard during
  a film and a unit on the GPU would make it stutter. macOS: a display-sleep assertion
  (`pmset -g assertions`), which video players, browsers playing video, games,
  presentations and calls take, windowed or not. Windows: the shell's notification
  state (`SHQueryUserNotificationState`: a full-screen program, Direct3D full screen,
  presentation mode). Linux: the desktop's idle inhibitor (GNOME's session manager, KDE's
  power management), which the same programs take.
- *The connection is metered*: macOS's "expensive" or "constrained" network path
  (Network.framework: a phone's hotspot, cellular, Low Data Mode); Windows' connection
  cost (not unrestricted, roaming or over its limit); NetworkManager's `Metered` on Linux
  (set or guessed, as it guesses for a phone's hotspot). `--ignore-metered` computes
  anyway, for a network flagged by mistake.
- Where a system cannot tell, the agent does not hold. The two calls that need foreign
  functions (macOS's path monitor, Windows' shell state) live in `crates/os-probe`, the
  one crate allowed `unsafe`, each block with its safety argument; the agent keeps
  forbidding it.

Checked: rule tests (the screen first, then the connection; `--ignore-metered`;
unknown does not hold; pause and battery still first), parser tests of `pmset`,
`busctl` and NetworkManager's values, and the probes answering on this Mac (screen not
in use, Wi-Fi not metered) and answering "unknown" in a Linux container without a
desktop. Live on this Mac: an agent with `--when always` held as "screen in use" while
`caffeinate -d` held a display assertion, the same a video player takes, and computed
again when it ended. Windows runs its probe tests in CI. On a real Linux desktop (GNOME 51,
the owner's PC, 10 December) the Caffeine extension's inhibitor made the agent hold as
„screen in use“, which added `--ignore-screen` for computers kept awake on purpose, and
NetworkManager's metered value was read. Still for a home test: a phone's hotspot and a
Windows film in full screen. `swarm-agent info` shows both readings.

**Step 7: signed updates (design, 10 December).**

What: an agent installed from the tarball or zip keeps itself current; one installed by a
package says an update is waiting and leaves installing it to the package manager (its
files are root's, or the MSI's). Nothing it cannot verify ever runs.

- **Key.** A minisign key pair (Ed25519). The owner generates it (`minisign -G`) and
  keeps the secret key, password-protected; release builds carry the public key, given
  at build time (`SWARM_UPDATE_KEY`, set by the release workflow from a repository
  variable). A build without one never updates. Tests make a throwaway key at run time.
- **Channel.** The coordinator serves a directory (`SWARM_AGENT_UPDATES`) at
  `/agent/update/`: `manifest.json`, its signature `manifest.json.minisig`, and the
  binaries. Same origin as the worker endpoint, so a lab's firewall needs nothing new.
  The manifest gives the version and, per platform (`linux-x86_64`, `linux-aarch64`,
  `macos-universal`, `windows-x86_64`), each file's name, size and SHA-256.
- **Checks, in order.** The manifest's signature by the built-in key (prehashed minisign
  signatures only); a version strictly above the running one (no downgrade, no
  replay); this platform listed; each file downloaded within its stated size and
  matching its SHA-256; each new binary run once with `--version`, which must print the
  manifest's version (a binary for another processor fails here). Any failure keeps the
  running version and is logged; the next check is in 6 hours.
- **Install.** Only when the agent runs as the installed copy in its state directory.
  Every file is staged first, then each replaces its old one (on Unix by rename, which a
  running program survives; on Windows the running file is renamed aside first, as
  Windows allows), the old ones are kept as `.old`, and the agent exits with code 75:
  systemd, launchd and the scheduled task restart it on a failed exit, now as the new
  version. A tray already running keeps its old file until the next log-in.
- **When.** A first check a few minutes after start (spread, so a lab does not ask at
  once), then every 6 hours. `--no-updates` turns it off; `swarm-agent update` checks
  now and says what it found.

Acceptance (criterion 6): a correctly signed newer version installs and the agent comes
back as it; a manifest changed after signing, one signed by another key, an older or
equal version, and a binary whose hash differs are each refused with the running
version untouched. Verified by unit tests for each refusal, a test that installs a
staged update into a scratch directory, and a real run on this Mac: an installed agent
updating itself from 0.1.0 to a locally built newer version through a coordinator.

Not in this step: rolling back automatically if a new version crashes at start (the
`.old` files allow it by hand), and running a new MSI on Windows packaged installs.

**Built (10 December).** `crates/agent/src/update.rs` (verification with
`minisign-verify`, a small dependency-free crate by minisign's author), the run loop's
checks and restart, `swarm-agent update`, the status page's "a newer version is out" for
packaged installs, `/agent/update/` on the coordinator (tower-http's `ServeDir`, behind
the proxy as `/agent/update/*`), `packaging/update_manifest.py`, the owner's
`examples/update-key.rs` (key generation and signing in minisign's formats), the release
job's signing and self-check, and `just deploy-update`. The owner's steps:
[docs/agent-updates.md](../agent-updates.md).

Checked: seven unit tests (versions; a newer signed manifest offered; a manifest changed
after signing, a stranger's key and a non-signature refused; older and equal versions
not taken; only plain file names of known programs; and against a server, a wrong hash
and a binary claiming another version refused with the old program untouched, then a
correct update installed with `.old` kept); a coordinator test of the update directory
(files served as they are, nothing outside it, no listing, nothing without the
setting); the manifest script on the real 0.1.0 archives of all four platforms. A real
run on this Mac: an agent built with a throwaway key, installed as a launchd service,
found a signed 0.1.1 in its coordinator's update directory, downloaded and checked
both programs in 12 s, replaced them, exited with 75, and launchd had it back as 0.1.1
in under a second, connected under the same device id. Then, against that 0.1.1: a
version changed after signing, a stranger's signature, a signed 0.1.2 whose binary says
0.1.1, a signed 0.1.2 with a wrong hash, a signed downgrade to 0.1.0 and a replay of
0.1.1 were each refused, and it kept running 0.1.1. The owner's key and the repository
settings: **(owner)**, docs/agent-updates.md.

Next: the two-week measurement on a real lab **(owner)**: install
with `--telemetry` on the lab's PCs, then compare the idle share with the timetable's
"no class in the room" figure in `docs/measurements.md`.

