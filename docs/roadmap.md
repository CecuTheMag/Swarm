# Roadmap

What is left between today's grid and the full vision ([vision.md](design/vision.md)), in build order. Each
item gets its own spec in `docs/specs/` before work starts; this file only orders them.

Status on 2026-11-08: specs 0001–0008 and 0010–0016 implemented (π and path-tracer
templates, leases with expiry, quorum verification with honeypots and reputation, CPU
fallback, load tests, contributor safety, the chaos panel, networks that clients own
and operate from the console, neural network sweeps, a network's own programs with
review for the public network, school timetables with a deputy director's data entry,
printing, pinned lessons and editing by hand, and the hardening of spec 0016) and the
server public at `https://swarmrelay.duckdns.org`.

## Next up, in order (November 2026)

Registration closes on 25 November. Items marked **(owner)** need the owner in person:
accounts, devices, the school.

1. ~~**Reliable CI**~~ — done 6 November: browsers cached and a stalled package mirror
   fails over; failures keep traces; pause and hold waits sized to a unit; `cargo test`
   runs four tests at a time per binary; sign-in optimised in debug builds. Two real bugs
   found on the way (a cheater outvoted after leaving was never shown as caught; example
   schools had namesakes). Left: one Firefox run in four full rounds kept „computing“
   after a pause with only short units queued; not reproduced in six Firefox-only rounds.
2. **Timetables for a real school** (specs 0013, 0014):
   - ~~data entry for a deputy director~~ — done (spec 0014): the plan imported from a
     spreadsheet, the week, teachers, classes and rooms, hours away on a grid, checks
     before a search, versioned saves;
   - ~~printing~~ — done: a page per class or teacher, all classes or all teachers;
   - shifts (a second shift's week) and a class's own room;
   - rounds: later searches continue from the best timetables found so far;
   - ~~pinning lessons by hand and editing the result~~ — done (spec 0015): pins in the
     plan and the editor, a found timetable moved hour by hour with each move's cost
     shown first, kept per job, printed, and searched again around what was pinned;
   - **(owner)** a real school's data, from the deputy director, and their feedback;
     measurements on it and on a public benchmark (XHSTT) in `docs/measurements.md`.
3. **Real devices (owner)** — a phone on mobile data, an iPhone (Safari's WebGPU), wake
   lock and losing signal on a real phone, a program and a timetable job on a phone, the
   laptop fallback (`docs/competition/demo-day.md` Plan B); results in `docs/measurements.md`.
   The MacBook's part (Safari, Metal, an iPhone through Web Inspector, the presenting
   laptop) is planned in `docs/tests/macbook.md`.
4. ~~**Registration material**~~ — done 21 November: the annotation in
   [registration.md](competition/registration.md), around what Рояк is now, with measured numbers
   only; the school agreed to the lab run (4 November); the labs' idle time is logged
   by the owner: about 75 % of the week, depending on the lab.
5. **Defense run sheet** — written 21 November (`docs/competition/demo-day.md`, „The 20 minutes“);
   the deck and the full script were added 23 November (`docs/competition/presentation/`: `Рояк.pptx`
   with Morph transitions, `Рояк.pdf` as a fallback, `сценарий.md` timed to the regulation's
   20 minutes and mapped to its scoring protocol);
   still to rehearse and time: the committee joins by QR, a
   timetable for a real school is searched live on their phones, a cheater is caught,
   a device is switched off mid-job; `docs/competition/demo-day.md` updated and timed.
6. ~~**README for the jury**~~ — done 21 November, in Bulgarian; the original design
   moved to [vision.md](design/vision.md) without the catalog metadata.
6a. **AI on the swarm** — every capable device runs a whole small model in the browser
   (a language model, speech recognition), and the swarm spreads many requests over
   them: a lesson transcribed, 2 000 essays summarised ([spec 0017](specs/0017-ai-on-the-swarm.md)); verification of
   float outputs (fixed decoding, tolerance on scores, spot checks on trusted devices)
   and model caching on the school's network are the hard parts.
   Phase 1 done 21 November: SmolLM2-360M answers a file of prompts on the network's
   devices with WebGPU, models pinned by hash and cached, the near-tie rule for GPUs that
   round differently, the console's form and answers; a known answer checked whenever a
   device loads a model, so a GPU that computes it wrongly takes none of its units (it
   found two runtime defaults that break the Adreno 642L). Done 26 December: a model that
   answers Bulgarian (Apertus 1.5B), and phase 2, speech to text with Whisper
   ([spec 0036](specs/0036-speech-to-text.md)), run on the MacBook and King.
7. **More example programs** — a Monte Carlo experiment a physics teacher would run in
   class and a parameter sweep, in `examples/programs`, and a C header for programs not
   written in Rust.

## Stage 2 (from 7 December 2026)

Stage 1 of the competition ended with second place. The jury's advice, and what follows
from it, in build order; each item has its spec first:

1. ~~**Encrypted traffic, server side**~~ ([spec 0023](specs/0023-encrypted-traffic.md)) —
   built 8 December: TLS 1.3 only at the edge, TLS 1.3 on every internal hop with a
   private CA, the coordinator refuses plain HTTP off loopback, backups encrypted with
   age. Deployed the same day; `testssl.sh` and the load test with internal TLS on and
   off are in [measurements](measurements.md#encrypted-traffic-spec-0023).
2. **Native agent** ([spec 0022](specs/0022-native-agent.md)) for Windows, macOS and Linux:
   headless first, GPU through `wgpu`, a service that starts with the computer, signed
   updates; with TLS-only connections and device keys from spec 0023. Started 8
   December: `worker-core` shared with `sim-worker`, `swarm-agent run` on every core with
   the power cap; π, the path tracer and the neural sweep on the GPU, checked against
   the CPU; `install` as a service with a status page, pausing while the computer is
   in use or on a low battery. Built since: installers for the three systems (9
   December), and on 10 December the tray icon, more than 8 cores, signed updates,
   device keys (spec 0023, L4) and holding while a program keeps the screen on or on a
   metered connection; deployed the same day. Left **(owner)**: the update signing key,
   code signing and notarisation accounts.
3. ~~**Idle telemetry**~~ in the agent, opt-in — built 9 December (spec 0022): hourly
   counts per device, the console's „Заетост“ with the idle share during opening
   hours. Left **(owner)**: two weeks on a real lab, to replace the timetable estimate
   of the labs' idle time (about 75 %) with measured data.
4. **Model splitting**: one large mixture-of-experts model split across a lab's PCs,
   overnight batch work. Spec 0017 is revised first (it rejected splitting for phones on
   Wi-Fi in a browser); a measurement on the real lab with a written go/no-go bar comes
   before any claim.
5. **Science and engineering engines**: sequence alignment (exact, cheap), then
   molecular docking, then engineering parameter sweeps and optimisation; each a pinned,
   sandboxed engine with a known-answer check. One spec each. Sequence alignment started
   10 December ([spec 0024](specs/0024-sequence-alignment.md)): the Smith-Waterman kernel
   matches 73 known answers from Biopython.
6. **Agent runtime** ([spec 0027](specs/0027-agent-runtime.md)): Рояк as the model and
   the hands of agent harnesses (Hermes Agent, OpenHands, aider and the like). First an
   OpenAI-compatible endpoint on the coordinator, each request served by a device holding
   the model — **done 13 December** for private networks ([guide](harnesses.md); Hermes
   Agent ran a full round with tools through it, and on 26 December wrote and tested a
   program with the real model); then
   the harness's tool calls (running code and tests, searching) as verified units in the
   sandbox; then one agent made of many computers: an orchestrator splitting a task into
   sub-agents on several machines, their work checked and merged, with the split model
   (spec 0017) as the brain for models too large for one machine. Layer 2 built 19
   December: harnesses run their tests on the swarm over MCP (`run_tests`). Layer 3 built
   the same day ([spec 0035](specs/0035-team-runs.md)): a team run plans a goal into parts,
   writes them in waves on different computers, checks, merges, tests and repairs; in the
   console and as the MCP tool `build_module`; run on the real model 26 December.
8. **The desktop app „Рояк“** ([spec 0030](specs/0030-desktop-app.md)): a window over
   the agent for people without a terminal: joining a network by code or link, live
   state with pause and power, activity per hour and per day, the computer, settings that
   reinstall the service, removal. Built 14 December with Tauri 2 and the site's design
   system; on this Mac it applied settings to the running service. The same day: sign-in
   with the site's accounts, the network's jobs started and watched from the app
   ([spec 0031](specs/0031-app-accounts-and-jobs.md)), and a coding agent whose model runs
   on the network's computers, working in a project folder with approvals and undo
   ([spec 0032](specs/0032-app-coding-agent.md)). Left: a run of the agent on the real
   model, signing **(owner)**. The installers for Windows (per user), Linux (.deb, .rpm,
   AppImage) and macOS (universal .dmg) are built, installed and started in CI.
7. **AI images across devices** (spec 0028, after 0027): many images, one per device —
   prompts in, whole images out — not one image split (diffusion is global). Phones run a
   small model in the browser through WebGPU, agents larger ones; the render's live view
   becomes a gallery filling up. Checked by a second device regenerating the same prompt
   and seed and comparing within a tolerance, or by a small vision model.
   Phase 1 built 19 December with simulated devices; on 26 December FLUX.2 Klein ran on
   three graphics cards and the tolerance did not separate honest pictures from another
   seed's, so no real model is offered until the comparison is improved.

## 1. Defense readiness (before registration, ≤ 25 November 2026)

The school defense has the committee join from their phones. That has to work the
first time.

1. ~~**Load test**~~ — done (spec 0006): the coordinator takes ~1 000 results/s; the
   demo moved from Tailscale Funnel (2 MB/s) to a real domain on the home line
   (20 MB/s). No VPS needed.
2. ~~**Lock-down**~~ — done: starting and stopping jobs and the chaos panel need an
   account with a role in the network or an API key (`SWARM_SUBMIT_TOKEN` for the
   public network); joining as a worker stays open.
3. ~~**Contributor safety**~~ — done (spec 0007): power levels (75 % by default),
   pause on a hidden page (unless `?background`) and below 30 % battery, a clear stop.
4. ~~**QR join**~~ — done: each network's QR code and link open its join page, and
   `/join` takes the code typed on PCs without a camera.
5. ~~**Networks**~~ — done (spec 0010): accounts by invitation, networks with roles,
   device approval, pause, power cap and working hours, live stats on joined devices.
6. **Bulgarian UI** — Bulgarian is done everywhere; English is still to add.
7. ~~**Chaos panel**~~ — done (spec 0008): in a network's live view, switch off or cut off a
   device, add a cheater or colluders; counters for what was caught and redone.
8. **Real devices** — a phone on mobile data, an iPhone, wake lock and losing signal on
   a real phone, the laptop fallback (docs/competition/demo-day.md Plan B); results go into
   docs/measurements.md.
9. ~~**Registration material**~~ — done: [registration.md](competition/registration.md).

## 2. Full version (December 2026 – February 2027)

Scheduling:
- Device benchmark on join; unit size targeted at a fixed expected runtime and at
  the device's link (slow uploads get bigger units; spec 0009 phase 2).
- ~~Straggler mitigation: duplicate slow units when a job is nearly done.~~ Done 13
  December ([spec 0029](specs/0029-stragglers.md)); the slow device is told to stop its
  copy since 18 December.
- Weighted fair queuing across submitters.

Trust:
- Signed templates: Ed25519 manifests verified in the browser (today: hash pinning).
- ~~"Check it yourself"~~ — done (spec 0021): a visitor's device recomputes a random accepted
  π or neural-network unit of the public network and compares it bit for bit. Next: a
  verification audit trail per unit.

Templates:
- 2D Ising model temperature sweep (phase-transition plot).
- ~~Hyperparameter sweep~~ — done (spec 0011): an integer-only MLP trained bit-exact on
  every device, with a live leaderboard. Next: MNIST and Fashion-MNIST, a convolutional
  layer, successive halving (spec 0011 phase 4).
- N-body / cellular-automata parameter sweep.
- ~~School timetables~~ — done (spec 0013): a school's devices search its weekly
  timetable in parallel, every timetable re-scored by the coordinator. Next: data entry
  for a deputy director (tables, spreadsheet import), printing per class and teacher,
  rounds that continue from the best timetables, and measurements on a real school's
  data and on public benchmarks (XHSTT).
- ~~Own programs~~ — done (spec 0012): a network runs its own WebAssembly on its devices;
  reviewed programs run on the public network with each device's consent.

Product:
- Sign-in with a school's Google or Microsoft account (OIDC), next to email and password.
- Submitter portal on the REST API with OpenAPI; quotas, reviewer approval for large jobs.
- Kiosk mode for lab PCs: the join page opens at boot and survives restarts.
- Lab node (spec 0009, planned): one PC in the lab takes the lab's traffic over the
  LAN, compares copies and sums passes locally, and sends ~16× fewer bytes upstream;
  each PC tests the lab path and falls back to the server. Only if the school's
  network checks say it pays off.
- Reproducible job bundles: params, seeds and template hash replayed bit-exactly by
  `sim-worker`.

Operations and evidence:
- Prometheus metrics and Grafana dashboards; Unleash flags for template rollout.
- k6 / headless scaling runs to 1,000 simulated workers.
- Energy estimate per job from measured device power.
- School lab run: speed-up and efficiency curve; verification-overhead graph.

## 3. Stretch (March 2027 onwards)

- WebRTC peer-to-peer data distribution.
- Federated learning template.
- Multi-school run.
