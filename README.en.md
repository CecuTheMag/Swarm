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
2026 (НОИТ), category "Distributed applications". The project is a solo effort by a
high-school student, supervised by a teacher.

## Why it is different

- **No installation and no administrator rights.** BOINC and Folding@home need both; in a
  school that is often impossible. (A native agent for schools that want one is planned.)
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

303 Rust tests covering 92 % of lines (many against a real PostgreSQL: concurrent queue
access, property tests of the timetable search, full scenarios with simulated devices and
cheaters), 151 browser unit tests, and end-to-end tests in Chromium with and without WebGPU,
Firefox and WebKit. CI runs on every push and a nightly job checks the public site as a
visitor would use it.

## What is next

Stage 2 of the competition ([roadmap](docs/roadmap.md)); each item gets a spec before code:

- a **native agent** for Windows, macOS and Linux ([0022](docs/specs/0022-native-agent.md));
- **encrypted traffic** on every hop, device keys, encrypted backups ([0023](docs/specs/0023-encrypted-traffic.md));
- **one large model split across a lab's PCs**, after a measurement ([0017](docs/specs/0017-ai-on-the-swarm.md));
- science and engineering engines: sequence alignment, molecular docking, parameter sweeps.

## Security and contributing

[SECURITY.md](SECURITY.md) · [Threat model](docs/competition/threat-model.md) (Bulgarian) ·
[CONTRIBUTING.md](CONTRIBUTING.md) · [Code of Conduct](CODE_OF_CONDUCT.md) ·
[Changelog](CHANGELOG.md)

## Licence

Free software under the [GPL-3.0](LICENSE).
