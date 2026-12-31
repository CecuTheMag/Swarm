<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.png">
  <img src="docs/assets/banner-light.png" alt="Рояк (Swarm): a volunteer supercomputer made of browsers" width="100%">
</picture>

**[Try it live](https://swarmrelay.duckdns.org)**  ·  [Guide](https://swarmrelay.duckdns.org/guide)  ·  [REST API](https://swarmrelay.duckdns.org/docs/api)  ·  [Roadmap](docs/roadmap.md)  ·  [Български](README.md)

[![CI](https://github.com/CecuTheMag/Swarm/actions/workflows/ci.yml/badge.svg)](https://github.com/CecuTheMag/Swarm/actions/workflows/ci.yml)
[![Security audit](https://github.com/CecuTheMag/Swarm/actions/workflows/audit.yml/badge.svg)](https://github.com/CecuTheMag/Swarm/actions/workflows/audit.yml)
[![release](https://img.shields.io/github/v/release/CecuTheMag/Swarm?style=flat-square&color=f5a524)](https://github.com/CecuTheMag/Swarm/releases)
![license](https://img.shields.io/badge/license-GPL--3.0-f5a524?style=flat-square)

</div>

---

**Рояк** (Swarm) turns the computers, laptops and phones a school already has into one
computing resource. A device joins by opening a page or scanning a QR code, **with nothing
to install**, and computes part of a large job on its graphics card (WebGPU) or, without
one, on its processor (WebAssembly). The coordinator checks every result, because anyone
can join and try to cheat.

Second place at the National Autumn Tournament in Information Technologies "John Atanasov"
2026 (НЕТИТ), category "Distributed applications".

## Why it is different

- **No installation and no administrator rights.** BOINC and Folding@home need both; in a
  school that is often impossible. Labs that want more can install the agent for Windows,
  macOS and Linux: it computes while nobody uses the PC, on every core and the GPU, and
  updates itself with signed releases.
- **Every school has its own network:** roles, device approval, pause, working hours and
  its own jobs.
- **Results are verified.** Redundant devices compute each unit; known-answer honeypots and
  reputation catch cheaters. Any visitor can recompute an accepted unit on their own device
  at [/verify](https://swarmrelay.duckdns.org/verify) and compare the two answers bit for
  bit ([spec 0021](docs/specs/0021-check-it-yourself.md)).

## What it computes

| | |
|---|---|
| **School timetables** | A deputy head imports the curriculum from a spreadsheet; the school's devices search for timetables in parallel and the coordinator scores each. Manual editing shows the cost of a move first; printing by class and teacher. |
| **Neural network sweeps** | Each device trains one configuration, bit-identical everywhere; the leaderboard fills in live. |
| **Rendering and Monte Carlo** | An image fills in tile by tile; π with a checked random number generator. |
| **Language models** | A small model answers a file of prompts; every device with a GPU runs the whole model in the browser. |
| **Code by AI, checked by tests** | A PC with a large model (Qwen4 35B) writes a Python solution to each task and fixes it until the visible tests pass; then two other devices run it with hidden tests too, in a sandbox. A task counts as solved when its tests pass, not when the text looks right. |
| **DNA and protein search** | Exact Smith-Waterman: your sequences against a whole database (say every protein of *E. coli*), on the GPU through WebGPU or on the CPU. |
| **Your own programs** | WebAssembly with no network, file or clock access, checked on upload. |

## How it works

```mermaid
flowchart LR
  B["Browsers<br/>WebGPU or WebAssembly<br/>in a Web Worker"] <-->|"WebSocket: units,<br/>results"| C["Coordinator<br/>Rust · axum · tokio"]
  C --> P[("PostgreSQL<br/>queue with leases")]
  W["Console and live view<br/>SvelteKit"] -->|REST| C
```

- **Leases.** A unit is handed out for a limited time; if the device goes quiet it returns to the
  queue. The queue lives in PostgreSQL (`FOR UPDATE SKIP LOCKED`).
- **Determinism.** Random numbers depend only on a counter and the arithmetic is integer, so π,
  the neural networks and the timetables give bit-identical results on every device and are
  compared exactly. Rendering is compared with a tolerance.
- **One source of truth.** The Rust kernels serve verification in the coordinator, the
  WebAssembly fallback in the browser and the tests; the WGSL kernels are checked against them
  with shared vectors.
- **Known code only.** A browser runs only a kernel whose hash matches the one the coordinator
  sent.
- **A sandbox for other people's code.** Python tests run in CPython compiled to WebAssembly:
  no network, none of the computer's files, a fixed clock; so two machines give byte-identical
  results that can be compared ([spec 0025](docs/specs/0025-coding-agent.md)).
- **Encrypted everywhere.** TLS 1.3 to devices and between internal services, a key per device,
  encrypted backups ([spec 0023](docs/specs/0023-encrypted-traffic.md)).
- **OpenAPI 3.1.** Everything the console does is available through the API, described by the
  code itself, with a test that every route is documented.

A map drawn from the code: [architecture.html](docs/design/architecture.html).

## Measured

Every number comes from [docs/measurements.md](docs/measurements.md), with its method.

| What | Result |
|---|---|
| 13 lab PCs (2011–2012 Intel i3, no WebGPU) | A 1920×1080 image in about 70 s and 107 billion π samples in 43 s, bit-identical to the server |
| Nothing Phone (1) | 800 million π samples per second, identical over 10.6 minutes, no overheating |
| MacBook Pro, Apple M1 Max | 7.4 billion π samples per second in WebKit; identical to the last bit in Chrome, Edge, WebKit and Firefox |
| 1,000 simulated devices | About 1,000 results per second, none dropped |
| A cheater; two colluding | Caught in 3.1–3.4 s; the pair in about 70 s, their accepted units recomputed |
| Cost of verification | 1.20–1.26 computations per unit instead of 2.0 |
| The agent on a 20-thread PC (Intel i5-14600KF) | 41 % more work than with the old limit of 8 threads |
| 10 *B. subtilis* proteins against all 4,403 of *E. coli* | Each finds its counterpart; 51 ms a unit on a MacBook's GPU (690 ms on its CPU); an RTX 4060 computes up to 20.7 billion cells per second |
| Python in the sandbox on macOS and two Linux PCs | Byte-identical results (after finding and fixing a difference in file order) |
| Code by AI: MBPP's 500 tasks on 4 PCs (2 writing with Qwen4 35B, 4 checking) | 385 solved (77 %), checked with the hidden tests too; 767 tasks an hour; all 500 checked in 9 s, no disagreement |
| The same with 3 writing PCs (one the ThinkPad's integrated GPU) | 398 solved (79.6 %), 654 checks without a disagreement; slower, because the job waited for the slowest writer |
| 12 hours without a break on 5 computers (one a 2014 office PC with Windows 11) | 200,405 units and 359 of 360 jobs; all 8 cheaters blocked within 12 s, no honest device; the one failed job's cause was fixed during the run. The coordinator's memory, which grew by about 5 MB an hour, is fixed: flat over an hour under load |
| A slow device at the end of a job (60 s a unit against milliseconds) | The job ends in 11.5 s instead of 60.1 s: a copy of the slow unit goes to an idle computer |
| Hermes Agent using Рояк as its model (Qwen4 35B) | Wrote a module and 17 tests that pass — 68 s; two sessions at once went to two computers (King and the ThinkPad), each staying on its own; Рояк adds about 0.14 s a request |

Not yet measured: the speed-up curve on the lab's PCs, an iPhone, and a real school's data.
The labs' "about 75 % idle" is an estimate from timetables, not a measurement.

## Run it

You need Docker, Rust (version in `rust-toolchain.toml`), Node with pnpm and
[`just`](https://github.com/casey/just).

```bash
docker compose up -d      # PostgreSQL and Redis
just coordinator          # the coordinator, port 7700
just web                  # the site, port 7701
just sim 4                # four simulated devices
```

`just check` runs everything CI runs; `just e2e` runs the browser tests. See
[CONTRIBUTING.md](CONTRIBUTING.md).

## Tests

About 700 Rust tests (many against a real PostgreSQL: concurrent queue access, property tests
of the timetable search, full scenarios with simulated devices and cheaters, attempts to
escape the sandbox; the GPU kernels are checked against the CPU in CI), over 300 browser unit tests, and end-to-end tests in Chromium with and without WebGPU,
Firefox and WebKit. CI runs on every push and a nightly job checks the public site as a
visitor would use it.

## What is next

Stage 2 of the competition ([roadmap](docs/roadmap.md)); each item gets a spec before code.
Done so far, following the jury's advice: the native agent ([0022](docs/specs/0022-native-agent.md)),
encrypted traffic ([0023](docs/specs/0023-encrypted-traffic.md)), sequence search
([0024](docs/specs/0024-sequence-alignment.md)) and code by AI checked by tests ([0025](docs/specs/0025-coding-agent.md)).

- **Measurements on a real lab:** the PCs' real idle time, and one large model split across
  them against a written bar ([0017](docs/specs/0017-ai-on-the-swarm.md)); the dry run at
  home is in the [measurements](docs/measurements.md).
- more science and engineering engines: molecular docking, parameter sweeps.

## Security and contributing

[SECURITY.md](SECURITY.md) · [Threat model](docs/competition/threat-model.md) (Bulgarian) ·
[CONTRIBUTING.md](CONTRIBUTING.md) · [Code of Conduct](CODE_OF_CONDUCT.md) ·
[Changelog](CHANGELOG.md)

## Licence

Free software under the [GPL-3.0](LICENSE).
