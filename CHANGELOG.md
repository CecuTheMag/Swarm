# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[semantic versioning](https://semver.org/) while it is below 1.0: minor versions may change
the worker protocol (`PROTOCOL_VERSION`).

## [Unreleased]

### Added

- **Installing the app from the site.** `/download` offers the file for the computer it is
  open on, with the steps its system asks for, and carries a network's join link into the app
  ([0072](docs/specs/0072-download-page.md)).

### Changed

- The console keeps only links in its footer and has the guide in its sidebar; a recording
  or an experiment in the public network says how to go on. Phones reach the guide and the
  privacy page from the home page.
- In the desktop app, "agent" now means only the one that writes code.

### Fixed

- A browser that loses the graphics processor (its driver restarted, or the computer ran out of
  memory) gives its work back and starts again by itself, after ten seconds, a minute and five
  minutes, and then computes on the processor; before, it stopped until somebody reloaded the
  page ([0034](docs/specs/0034-self-healing.md)).
- The model of an agent keeps earlier prompts in at most a sixteenth of the computer's memory;
  before, in up to 8 GiB whatever the computer had.
- A computer whose graphics driver hangs while it loads a model gives the work to another computer
  after four minutes at most and says what is wrong; before, it kept the work for ten and
  noticed nothing. Work that is called off no longer waits for the load, nor does an agent that
  is closed.
- A new network with many slow devices no longer waits for its database: looking for late units
  to hand out a second time worked out each job's usual time again for every one of them
  ([0029](docs/specs/0029-stragglers.md)).
- Each connected device holds far less of the coordinator's memory: what a connection reads at
  once is 8 KiB instead of 128.
- A browser tab that computes for days no longer keeps every sequence database, school and
  program it ever downloaded, only the latest four of each.
- A browser whose graphics memory runs out lets go of its models and tries again, and if the
  model still does not fit leaves the job to other devices; before, it failed every later unit
  at once, and the job with them.
- The agent of a network with its own certificate authority can fetch the model's program
  from GitHub.
- An invitation link ends when the member who made it is removed, loses the right to give
  that role, or deletes their account.
- A job on the public network can no longer have its owner take a single device's result
  without the second check.
- A Python test run for the network can no longer fill the disk of the computer running
  it: what it writes is limited to 64 MiB and 256 files.
- An image prompt can no longer carry settings of the image server that pass the job's
  limits.
- The desktop app's coding agent cannot write outside the project through a link to a
  file that is not there, or into git's own folder.
- Retraining a model and drawing an alignment on the server run two at a time.

## [0.1.2] - 2026-12-31

The server, the agent and the desktop app after stage 1 of the competition. Specs in brackets.

### Added

- **For a teacher.** Speech to text, corrected part by part beside its sound ([0036](docs/specs/0036-speech-to-text.md),
  [0060](docs/specs/0060-a-transcript-finished.md)). Timetables with shifts, shared rooms and double lessons, beside the school's own
  ([0061](docs/specs/0061-beside-the-schools-own.md), [0062](docs/specs/0062-shifts-and-shared-rooms.md)). Experiments with many settings ([0063](docs/specs/0063-many-settings.md)), „Познай белтъка“ ([0064](docs/specs/0064-protein-search.md))
  and many texts at once by a larger model ([0067](docs/specs/0067-texts-by-a-larger-model.md)).
- **A computer room.** An installer that knows its network, a page that shows which computer is
  missing and why, and a sheet for the administrator ([0051](docs/specs/0051-a-lab-in-one-afternoon.md)). Every computer
  with the app has a number of its own there ([0071](docs/specs/0071-numbered-computers.md)).
- **The Рояк app** for a computer: lending it, signing in, starting jobs and a coding agent whose
  model runs on the network's computers ([0030](docs/specs/0030-desktop-app.md), [0031](docs/specs/0031-app-accounts-and-jobs.md), [0032](docs/specs/0032-app-coding-agent.md), [0033](docs/specs/0033-streaming-answers.md)).
- **For developers.** An OpenAI-compatible interface and MCP tools ([0027](docs/specs/0027-agent-runtime.md)), team runs
  ([0035](docs/specs/0035-team-runs.md)), the `swarm` command with Python and JavaScript clients ([0065](docs/specs/0065-swarm-command-and-clients.md)).
- **Images by a model**, phase 1 ([0028](docs/specs/0028-ai-images.md)).
- **Accounts and privacy.** Asking for access and new passwords without a mail service
  ([0044](docs/specs/0044-own-account.md)), a second step at sign-in ([0052](docs/specs/0052-safer-accounts.md)), who changed what ([0053](docs/specs/0053-who-changed-what.md)), private data
  sealed in the database ([0054](docs/specs/0054-private-data-sealed.md)), and everything kept about a person in one file ([0055](docs/specs/0055-privacy.md)).
- **The site in English** ([0049](docs/specs/0049-in-english.md)), checked for accessibility ([0048](docs/specs/0048-for-everyone.md)), with short videos
  ([0050](docs/specs/0050-short-videos.md)), Excel and Word files ([0045](docs/specs/0045-known-files.md)) and a notice when a job ends ([0046](docs/specs/0046-told-when-ready.md)).
- **Keeping it running.** Self-healing devices ([0034](docs/specs/0034-self-healing.md)), backup copies of slow units
  ([0029](docs/specs/0029-stragglers.md)), a proven restore ([0040](docs/specs/0040-restore.md)), daily checks of the live site ([0041](docs/specs/0041-live-check.md)), a failure
  drill ([0069](docs/specs/0069-failure-drill.md)) and a demo without internet ([0070](docs/specs/0070-demo-without-internet.md)).

- **Signed updates.** The agent's releases are signed; an installed agent takes a newer one from
  its coordinator and believes it only with the owner's signature ([0022](docs/specs/0022-native-agent.md)). Versions 0.1.1
  and older carry no key: install this one over them once.

### Changed

- The site says exactly how results are checked: a device that has proven itself computes most
  parts alone, and about one in ten is checked by a second one ([0004](docs/specs/0004-verification.md)).
- The console is called „Моите мрежи“, and whoever has one network lands in it. Models are named
  without how their files are packed.
- A device shows how much of a model it has downloaded before its first part.

### Fixed

- A device blocked for wrong answers was listed as switched off; the list now says it is blocked.
- The timetable's table was cut on the right on a 1280 px screen.
- The coordinator takes more than a thousand devices where the system allows it 1,024 open files.
- Proven idle devices no longer compute known answers over and over.
- One device keeps only its newest 200 fault records, so none can fill the disk.
- The live channels that only tell accept messages of at most 4 KiB.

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
[0.1.2]: https://github.com/CecuTheMag/Swarm/releases/tag/desktop-v0.1.2
[0.1.0]: https://github.com/CecuTheMag/Swarm/releases/tag/v0.1.0
