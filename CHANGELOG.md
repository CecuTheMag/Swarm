# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[semantic versioning](https://semver.org/) while it is below 1.0: minor versions may change
the worker protocol (`PROTOCOL_VERSION`).

## [Unreleased]

Stage 2 of the competition, planned in the [roadmap](docs/roadmap.md):

- A native agent for Windows, macOS and Linux ([spec 0022](docs/specs/0022-native-agent.md)).
- Encrypted traffic on every hop, device keys and encrypted backups
  ([spec 0023](docs/specs/0023-encrypted-traffic.md)).
- One large model split across a lab's PCs, after a measurement
  ([spec 0017](docs/specs/0017-ai-on-the-swarm.md)).
- Science and engineering engines: sequence alignment, molecular docking, parameter sweeps.

## [swarm-agent 0.1.1] - 2026-12-11

### Fixed

- The Windows agent refused every unit with "template hash mismatch": git on Windows checked
  the embedded templates out with CRLF line endings, so their hashes never matched the
  coordinator's. Text files are now checked out with LF on every system, and a test guards it.

### Added

- Python tests checked in a WebAssembly sandbox, and code written by a language model with
  `--model` ([spec 0025](docs/specs/0025-coding-agent.md)).
- Sequence alignment on the CPU and the GPU ([spec 0024](docs/specs/0024-sequence-alignment.md)).
- A tray icon; every core used (the old limit was 8); signed updates once an update key is
  set up; a key per device; holding while a program keeps the screen on or on a metered
  connection, with `--ignore-screen` and `--ignore-metered`
  ([spec 0022](docs/specs/0022-native-agent.md), [spec 0023](docs/specs/0023-encrypted-traffic.md)).

## [0.1.0] - 2026-12-07

The version shown at the Национален есенен турнир по информационни технологии „Джон
Атанасов“ 2026, category „Разпределени приложения“, which placed **second**.

### Added

- **The grid.** Devices join by opening a page or scanning a QR code, with nothing to
  install, and compute on the GPU (WebGPU) or, without one, on the CPU (WebAssembly). A Rust
  coordinator (axum, tokio, PostgreSQL) hands out work as leases that expire and return to the
  queue.
- **Verification.** Every unit is computed by redundant devices; known-answer honeypots, a
  reputation per device and re-computation of what a caught cheater returned
  ([spec 0004](docs/specs/0004-verification.md)). A page, „Провери сам“, lets any visitor
  recompute an accepted unit on their own device
  ([spec 0021](docs/specs/0021-check-it-yourself.md)).
- **Workloads.** π by Monte Carlo with a checked random number generator, a path-traced image
  rendered tile by tile, neural network parameter sweeps that are bit-identical on every
  device ([spec 0011](docs/specs/0011-neural-sweep.md)), school timetables
  ([specs 0013–0015](docs/specs/0013-timetables.md)), language-model requests answered by a
  small model on each capable device ([spec 0017](docs/specs/0017-ai-on-the-swarm.md), phase 1),
  and a network's own WebAssembly programs in a sandbox
  ([spec 0012](docs/specs/0012-programs.md)).
- **Networks for schools.** Accounts and roles, join links, approval of devices, pause,
  working hours, per-network programs ([spec 0010](docs/specs/0010-networks.md)).
- **REST API** with an OpenAPI 3.1 description generated from the code
  ([spec 0019](docs/specs/0019-api-reference.md)); **feature flags**
  ([spec 0020](docs/specs/0020-feature-flags.md)); a **chaos panel** and load tools
  ([spec 0008](docs/specs/0008-chaos-panel.md), [0006](docs/specs/0006-load-test.md)).
- **Hardening**: a closed public network, bounded sign-ins, security headers
  ([spec 0016](docs/specs/0016-hardening.md)); a [threat model](docs/competition/threat-model.md).
- **Tests and operations**: 303 Rust tests covering 92 % of lines, 151 browser unit tests,
  end-to-end tests in Chromium (with and without WebGPU), Firefox and WebKit; CI, a nightly
  check of the public site, nightly backups with a restore check, Prometheus metrics.
- **Competition material** in Bulgarian: documentation, presentation with script, brochure,
  registration text ([docs/competition](docs/competition/)), and
  [measurements](docs/measurements.md) behind every number.

### Fixed

- `serde_json` updated to 1.0.157 for RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (stack overflow
  when parsing untrusted JSON).

### Known limits

- Traffic behind the public HTTPS edge is not yet encrypted, and nothing is encrypted at rest
  ([spec 0023](docs/specs/0023-encrypted-traffic.md)).
- The labs' "about 75 % idle" is an estimate from timetables, not a measurement.
- The speed-up curve on the lab's PCs, iPhone and real-school timetable data are not yet
  measured ([measurements](docs/measurements.md)).

[Unreleased]: https://github.com/CecuTheMag/Swarm/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/CecuTheMag/Swarm/releases/tag/v0.1.0
