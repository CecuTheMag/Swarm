# 0022 — Native agent

Status: planned (stage 2, December 2026)

## Why

A browser tab is the right way to join in one minute, from a phone, with nothing to
install. It is the wrong way to _stay_: a school that uses Рояк more than twice wants a
program that starts with the computer, runs quietly in the background, survives the tab
being closed, and can use all of the machine. The jury's advice (НОИТ, December 2026)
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
existing Svelte pages is the default, because the worker page already exists.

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
- A new protocol message carries it (`protocol` version bump, optional on the server so
  browsers are unaffected).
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
