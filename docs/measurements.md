# Measurements

Every number used in the competition documents comes from this log.

## WebGPU support by device

| Date       | Device                       | GPU                                                 | OS              | Browser                                       | WebGPU                                                                           | Notes                                                                                                                                                                                                                                                   |
| ---------- | ---------------------------- | --------------------------------------------------- | --------------- | --------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-10-27 | Dev PC                       | NVIDIA RTX 4060                                     | Arch Linux      | Chromium 154 (headless)                       | Only with `--enable-unsafe-webgpu --enable-features=Vulkan`; SwiftShader adapter | Headless does not use the real GPU                                                                                                                                                                                                                      |
| 2026-10-28 | Nothing Phone (1)            | Adreno 642L (Snapdragon 778G+)                      | Android 15      | Chrome 156                                    | Yes                                                                              | Adapter `qualcomm` / `adreno-6xx`; self-test bit-exact on all vectors                                                                                                                                                                                   |
| 2026-10-28 | Lenovo ThinkPad T540p (2014) | Intel HD Graphics 4600, driver 20.19.15.5126 (2020) | Windows 10 22H2 | Edge 156                                      | No                                                                               | `edge://gpu` reports WebGPU enabled, but `requestAdapter()` returns null for default, high-performance, low-power, compatibility and fallback adapters. Joins through the CPU fallback (spec 0005)                                                      |
| 2026-11-21 | MacBook Pro, Apple M1 Max    | Apple M1 Max, 24-core GPU (Metal)                   | macOS 26.3.1    | Chrome 158                                    | Yes                                                                              | Adapter `apple` / `metal-3`, `maxBufferSize` 4 GiB; self-test bit-exact on all vectors, the path tracer and the neural network included (3 runs)                                                                                                        |
| 2026-11-21 | MacBook Pro, Apple M1 Max    | Apple M1 Max, 24-core GPU (Metal)                   | macOS 26.3.1    | Edge 157                                      | Yes                                                                              | As Chrome: adapter `apple` / `metal-3`; bit-exact on all vectors (3 runs)                                                                                                                                                                               |
| 2026-11-21 | MacBook Pro, Apple M1 Max    | Apple M1 Max, 24-core GPU (Metal)                   | macOS 26.3.1    | WebKit 27.2 (Playwright, in a window)         | Yes                                                                              | Safari's engine and WGSL compiler; adapter `apple` / `apple`, `maxBufferSize` 2 GiB; bit-exact on all vectors (3 runs)                                                                                                                                  |
| 2026-11-21 | MacBook Pro, Apple M1 Max    | Apple M1 Max, 24-core GPU (Metal)                   | macOS 26.3.1    | Firefox 157 (Playwright's build, in a window) | Yes, slowly                                                                      | Firefox's WGSL compiler (naga); the adapter reports no vendor; bit-exact on all vectors, but π at 38 M samples/s, about 150× slower than the other engines. Playwright's patched build, not the released Firefox 160, so not a number for Firefox users |

## Browser engines (automated tests)

Every browser test (self-test against the Rust reference, a worker computing exact π, a
worker rendering, the dashboard, losing the connection mid-unit, keeping the screen on)
runs in each engine. Headless Firefox and WebKit on Linux expose no WebGPU, so there they
test the CPU fallback, which is what a browser without WebGPU gets.

| Date | Engine | Version | Backend | Result |
|---|---|---|---|---|
| 2026-10-29 | Chromium (headless, SwiftShader) | Playwright 1.64 | WebGPU | All pass; π exact, path tracer within tolerance |
| 2026-10-29 | Chromium (headless, no WebGPU) | Playwright 1.64 | CPU (WebAssembly) | All pass, bit-exact |
| 2026-10-29 | Firefox (headless) | Playwright 1.64 | CPU (WebAssembly) | All pass, bit-exact; screen wake lock works |
| 2026-10-29 | WebKit, Safari's engine (headless, Ubuntu container) | Playwright 1.64 | CPU (WebAssembly) | All pass, bit-exact; wake lock not tested (WebKit on Linux has none) |
| 2026-11-11 | Chromium 156 (headless, macOS 26.3.1, M1 Max) | Playwright 1.64.1 | WebGPU, SwiftShader adapter (`google` / `swiftshader`): the Vulkan flag picks it on macOS too | All pass |
| 2026-11-11 | Chromium 156 (headless, no WebGPU, macOS) | Playwright 1.64.1 | CPU (WebAssembly) | All pass, bit-exact |
| 2026-11-11 | Firefox 157 (headless, macOS) | Playwright 1.64.1 | CPU (WebAssembly): no adapter in Playwright's headless Firefox | All pass, bit-exact |
| 2026-11-11 | WebKit 27.2, Safari's engine (headless, natively on macOS) | Playwright 1.64.1 | **WebGPU on the real GPU** (adapter `apple` / `apple`, Metal on the M1 Max) | All pass; self-test bit-exact on the GPU; screen wake lock works. The first automated run on real GPU hardware |

Not yet tested on real devices: Safari on an iPhone (iOS 26 ships WebGPU, so it would
take the GPU path) and the released Firefox with WebGPU (Windows, macOS). Safari's engine on Apple's
GPU passes in WebKit on macOS above, which is the same WebGPU stack the iPhone uses.

**Three shader compilers, one GPU (2026-11-21).** On the M1 Max the same WGSL goes to
Metal through Tint (Chrome, Edge), WebKit's compiler and naga (Playwright's Firefox).
All three give the reference's results bit for bit: π, the neural network's accuracy,
loss curve and SHA-256 of the final weights for all six vectors, and the path tracer's
five tiles exactly, not only within the GPU tolerance. Spec 0011's sentence about Apple
silicon holds. The Rust workspace's 263 tests also pass natively on `aarch64-apple-darwin`,
so the shared vectors are checked on a second processor architecture.

## School lab, 2026-11-04

13 PCs (Intel i3 of 2011–2012, 4 GB, Intel HD Graphics, Windows 10), all on the CPU
path; no WebGPU adapter on any. Each page in `docs/tests/` has the details.

| Test | Result |
|---|---|
| Self-test, Edge and Chrome 156 | Bit-exact on all 13; 224–369 million π samples/s and 1.5–2.2 million light paths/s per PC |
| π, public network, 400 × 2²⁸ samples | 43 s, 0 disagreements |
| π, the lab's own network, 600 × 2²⁸ samples | 60 s |
| Picture 1920×1080, 1 024 samples per pixel | About 70 s, 2 304 units, 0 disagreements |
| Neural network sweep, 672 trainings | 154 s on one thread per PC; 91 s on three, with an identical leaderboard |
| MNIST sweep, 240 trainings of 2 500 steps | 112 s; best 93.7 % of 2 000 unseen handwritten digits |

## Speedup curve, virtual devices (2026-11-28)

The same job computed by 1, 2, 4, 6 and 8 identical "virtual devices": native
sim-worker processes (`target/release/sim-worker`), each pinned with `taskset` to an
efficiency core of its own (cores 12–19 of an Intel i5-14600KF, Gracemont, 4.1 GHz,
one thread per core). The coordinator (release build) and PostgreSQL are pinned to the
other cores (0–11), so they never share a core with a device. Every run starts from an
empty database, with one result per unit (`SWARM_REDUNDANCY=1`; a fresh database has no
honeypot answers), so this measures how the work spreads over devices, not the cost of
verification (that is 1.20–1.26 computations per unit, under „Result verification“). The
time is the job's own `created_at` → `finished_at` on the server. Three rounds of each;
`scripts/speedup.sh pi` / `pt` repeats it.

| Workload | Devices | Median time | Range (3 runs) | Speedup | Efficiency |
|---|---|---|---|---|---|
| π, 96 units × 2²⁸ samples | 1 | 81.99 s | 81.98–82.01 s | 1.00× | 100 % |
| | 2 | 41.01 s | 41.01–41.01 s | 2.00× | 100 % |
| | 4 | 20.77 s | 20.76–20.84 s | 3.95× | 99 % |
| | 6 | 13.92 s | 13.86–13.96 s | 5.89× | 98 % |
| | 8 | 10.48 s | 10.40–10.56 s | 7.82× | 98 % |
| Path tracer, 1280×768, 128² tiles, 64 spp × 2 passes (120 units) | 1 | 48.03 s | 48.01–48.05 s | 1.00× | 100 % |
| | 2 | 24.26 s | 24.26–24.28 s | 1.98× | 99 % |
| | 4 | 12.45 s | 12.35–12.47 s | 3.86× | 96 % |
| | 6 | 8.27 s | 8.21–8.29 s | 5.81× | 97 % |
| | 8 | 6.54 s | 6.53–6.55 s | 7.35× | 92 % |

π's units all take the same time, so eight devices finish together. The path tracer's
tiles do not (sky against walls and light), and with 15 tiles per device at eight devices
the last, slowest tiles leave some devices idle at the end: smaller tiles or more of them
would raise the 92 %. Both stay close to linear because each unit is independent and a
device asks for its next unit before the current one is done (two in flight).

What this does and does not show: identical devices on one machine with a fast local
network, so no network delay and no device slower than the others. The school lab
(13 real PCs, below) and the phone through the public address measure those; a curve on
the lab's PCs is still to be done.

## Test coverage (Rust)

2027-01-01, King (Intel Core i5-14600KF, Arch Linux, a real GPU), `cargo llvm-cov nextest
--workspace --all-features --summary-only --ignore-filename-regex
'(/tests/|/examples/|main\.rs|sim-worker)'`: the 699 Rust tests run against a real
PostgreSQL and with the Python sandbox, instrumented, and every source file of the workspace
is counted except the tests themselves, the examples, the binaries' `main.rs` and the
simulated worker.

| Measure | 2026-11-28 (303 tests) | 2027-01-01 (699 tests) |
|---|---|---|
| Lines | 92.4 % (9 003 of 9 744) | **90.1 %** (26 365 of 29 276) |
| Regions | 91.5 % | 88.2 % |
| Functions | 90.3 % | 87.2 % |

There is three times as much code, and the share went down by two points. What decides
results and who may do what stays the best covered: voting and bans (`db/results.rs`) 98 % of
lines, handing out units (`db/claims.rs`, `db/leases.rs`) 98–99 %, signing in (`auth.rs`,
`second_step.rs`) 99 %, the timetable search and its costs 99–100 %, the kernels 91–100 %, the GPU kernels
98–99 %. The least covered needs what a test machine does not have: a language or picture
model of many gigabytes (`writer.rs` 50 %, `painter.rs` 46 %), the download of the Python
runtime (`python.rs` 38 %), the operating system's services (`service.rs` 57 %). These are
tried on real computers ([below](#school-lab-idle-time), [docs/tests](tests/)).
`crates/kernels-wasm` (342 lines) shows 0 %: it is the WebAssembly build of the kernels,
which only the browser tests load.

This measures what the Rust tests execute, not that every behaviour is asserted. The web
interface is covered by 310 unit tests and the Playwright runs in four engines, which are not
part of this figure.

## School lab idle time

| Date | Lab | PCs | Observed idle hours | Method |
|---|---|---|---|---|
| 2026-11-28 | School labs, the lab of the 2026-11-04 run among them | 13 in that lab | About 75 % of the week, depending on the lab | Idle time logged by the owner |

Use it in the competition documents as „около 75 % от седмицата, според кабинета“: the
share differs from lab to lab, so never present it as one fixed number. The logging
details (dates, labs, method) are the owner's to add here.

## School network (for spec 0009)

| Date | Lab | Download / upload | Private names resolve | PCs reach a laptop in the lab | Decision |
|---|---|---|---|---|---|

## Benchmarks

| Date | Device | Template | Units/s | GFLOPS | Notes |
|---|---|---|---|---|---|
| 2026-10-28 | Nothing Phone (1), Chrome 156 | π, 2²⁸ samples/unit | 2.98 | — | 800 M samples/s sustained: 388 units, 335 ms average, no slowdown over ~5 min of work; on charger, GPU 36 °C. Self-test: 901 M samples/s |
| 2026-10-28 | Nothing Phone (1), Chrome 156 | π, 2²⁴ samples/unit | 40 | — | 25 ms per unit: units this small are dominated by per-unit overhead (680 M samples/s) |
| 2026-10-28 | Nothing Phone (1), Chrome 156 | π, 2²⁸ samples/unit, 10.6 min | 2.83 | — | Sustained-load run: 1800 units (4.83·10¹¹ samples) submitted from the T540p's dashboard, computed by the phone alone. Unit time 332 ms average, 351 ms p95, flat from first to last minute: no thermal throttling. GPU 36–37 °C, skin 37–38 °C, battery 32 °C, on charger. 761 M samples/s wall-clock including coordinator round trips |

| 2026-10-28 | ThinkPad T540p (i5-4300M, 2C/4T), Edge 156, CPU fallback (3 threads) | π, 2²⁷ samples/unit | 4.05 | — | 544 M samples/s: 128 units, 247 ms average, 255 ms p95, 36 s for the job. Self-test: 512 M samples/s. About two thirds of the phone's GPU, from a laptop with no usable WebGPU |
| 2026-10-29 | Nothing Phone (1), Chrome 156, through the public address | path tracer, 128² tiles × 64 spp | — | — | 9.66 M paths/s while computing (109 ms per unit), about 7 server CPU workers (1.41 M paths/s each). Self-test: 5.96 M paths/s, bit-exact on all vectors. After the render: GPU 43 °C, battery 35 °C, on charger |
| 2026-10-29 | magserver (Xeon E5-1620, 4C/8T, 2012), 8 native sim-workers | path tracer, 1280×720, 32² tiles, 16 spp × 16 passes | 310 | — | 14 720 units (2.36·10⁸ paths, 256 spp) in 47.5 s. 1.42 M paths/s per worker while computing, 5.0 M paths/s overall: units of ~11 ms are dominated by per-unit overhead on a server that also runs the coordinator and Postgres. Larger tiles or more samples per unit are needed for efficiency |
| 2026-10-29 | Dev laptop, headless Chromium | path tracer self-test, 64² tile × 16 spp | — | — | SwiftShader (software WebGPU): 2.98 M paths/s, bit-exact with the reference. CPU fallback (WebAssembly): 8.19 M paths/s, bit-exact |
| 2026-10-29 | Dev laptop, headless Chromium, through the public address (Tailscale Funnel) | path tracer, 160×90, 32² tiles, 8 spp × 2 passes | 1.5 | — | 30 units in 20.3 s although each computes in milliseconds: ~0.67 s round trip per unit through Funnel's relay. Units for remote devices must carry seconds of work |
| 2026-11-21 | MacBook Pro M1 Max, Chrome 158, WebGPU (Metal) | π, 2²⁸ samples/unit, 128 units | 14.4 | — | 66 ms average, 75 ms p95: 4.07 G samples/s while computing, 3.86 G/s for the 8.9 s job. 5× the phone's 335 ms per unit |
| 2026-11-21 | MacBook Pro M1 Max, Edge 157, WebGPU (Metal) | π, 2²⁸ samples/unit, 128 units | 14.4 | — | 64 ms average, 73 ms p95: 4.19 G samples/s while computing; same engine as Chrome, same speed |
| 2026-11-21 | MacBook Pro M1 Max, WebKit 27.2 (Safari's engine), WebGPU (Metal) | π, 2²⁸ samples/unit, 128 units | 24.6 | — | 37 ms average, 39 ms p95: 7.26 G samples/s while computing, 6.61 G/s for the 5.2 s job. 1.8× Chrome on the same GPU: WebKit's compiler produces the faster kernel |
| 2026-11-21 | MacBook Pro M1 Max, Chrome 158, WebGPU (Metal) | π, 2²⁸ samples/unit, 10 min | 15.4 | — | Sustained-load run on mains power, Low Power Mode off: 9 236 units (2.48·10¹² samples), 63 ms average, 77 ms p95; 62 ms in the first minute, 63 ms in the last: no throttling. 4.13 G samples/s wall-clock including coordinator round trips |
| 2026-11-21 | MacBook Pro M1 Max, WebKit 27.2, WebGPU (Metal) | π, 2²⁸ samples/unit, 10 min | 27.6 | — | Sustained-load run as above: 16 571 units (4.45·10¹² samples), 35.6 ms average, 38 ms p95, the same in every minute: no throttling. 7.41 G samples/s wall-clock, 98 % of the time computing |
| 2026-11-21 | MacBook Pro M1 Max, Chrome 158, CPU fallback (9 threads) | π, 2²⁸ samples/unit, 128 units | 12.3 | — | 74 ms average, 83 ms p95: 3.63 G samples/s. π is light integer work, so eight performance cores come close to the GPU in Chrome |
| 2026-11-21 | MacBook Pro M1 Max, WebKit 27.2, CPU fallback | π, 2²⁸ samples/unit, 128 units | 11.5 | — | 77 ms average, 78 ms p95: 3.49 G samples/s |
| 2026-11-21 | MacBook Pro M1 Max, Chrome 158, WebGPU (Metal) | path tracer, 1280×768, 128² tiles × 64 spp × 2 passes | 40.0 | — | 22 ms average, 26 ms p95: 47.7 M paths/s while computing, 41.9 M/s for the 3.0 s job. 4.9× the phone (9.66 M/s) |
| 2026-11-21 | MacBook Pro M1 Max, Edge 157, WebGPU (Metal) | path tracer, as above | 41.4 | — | 21 ms average, 26 ms p95: 49.9 M paths/s while computing |
| 2026-11-21 | MacBook Pro M1 Max, WebKit 27.2, WebGPU (Metal) | path tracer, as above | 63.2 | — | 15 ms average, 17 ms p95: 69.9 M paths/s while computing, 66.2 M/s for the 1.9 s job |
| 2026-11-21 | MacBook Pro M1 Max, Chrome 158, CPU fallback (9 threads) | path tracer, as above | 15.0 | — | 63 ms average, 68 ms p95: 16.6 M paths/s; the GPU is 2.9× faster here, where the work is floating point |
| 2026-11-21 | MacBook Pro M1 Max, WebKit 27.2, CPU fallback | path tracer, as above | 13.8 | — | 69 ms average, 74 ms p95: 15.2 M paths/s |
| 2026-11-21 | MacBook Pro M1 Max, 10 native sim-workers | path tracer, 1280×720, 32² tiles, 16 spp × 16 passes | 646 | — | The magserver job above: 14 720 units in 22.8 s (47.5 s on magserver), 5.8 ms per unit, 2.82 M paths/s per worker while computing, 10.3 M paths/s overall; coordinator (release build) and PostgreSQL on the same Mac |

Throughput through the public address (2026-10-29): one browser worker on the dev laptop
(CPU fallback, 15 threads), connecting through Tailscale Funnel, path-tracer units of
128² tiles × 64 spp (57–61 ms of compute, a 262 KiB result). Fetching one unit at a time:
0.73 units/s, the device idle ~95 % of the time: every unit cost a round trip of about
1.3 s through the relay. With units fetched in advance (as many as the round trip and
unit time call for, up to 8): 1.62 units/s, 2.2× faster, now limited by bandwidth:
uploads through the relay ran at ~300 KB/s against 17.5 MB/s on the LAN. Both ends were
behind the same home connection here, so results crossed its slow upload; a phone
elsewhere only uses the server's download. Default render jobs now use 64² tiles × 128
spp: 4× fewer bytes per light path.

Grid correctness (2026-10-28): a 128-unit π job (2²⁷ samples/unit, seed 2026) computed by
the phone (52 units) and four CPU sim-workers (76 units) gave exactly the same count as a
CPU-only run: 13 492 969 218 inside of 17 179 869 184. A 64-unit job (seed 7001) whose
phone tab was reloaded mid-unit also matched its clean rerun exactly. The same seed-2026
job computed by the T540p alone through the CPU fallback matched too.

The first CPU-fallback build lost counts when several threads finished chunks at once
(`inside += await …` reads `inside` before awaiting). The coordinator accepted those
wrong results: a 128-unit job came out at 10 442 581 916 instead of 13 492 969 218.
Shared test vectors now include a unit of five 2²² chunks, and the browser tests fail
on that build. It is also a concrete case for result verification (spec 0004): a
faulty client, not only a malicious one, can return plausible wrong counts.

## Result verification (spec 0004)

Method: a coordinator with production settings (2 agreeing results per unit, honeypots
5 % / 20 % for untrusted clients, 10 % spot checks for trusted ones) on a fresh database.
A 20-unit job is verified first so honeypots have known answers. Then the same 400-unit
π job (2·10⁶ samples per unit, seed 2026) runs three times with 6 honest simulated
workers: alone, with 2 workers that always make up random results, and with 2 colluders
that always return the same wrong result. Overhead = results computed per unit.

| Date | Scenario | Result | Results per unit | Units decided alone by trusted clients | Cheaters banned | Honest clients marked wrong |
|---|---|---|---|---|---|---|
| 2026-10-29 | Honest only | 628 338 914 | 1.20–1.21 | 318–322 of 400 | — | 0 |
| 2026-10-29 | + 2 random cheaters | 628 338 914 (exact) | 1.24–1.26 | 313–317 | 2 of 2 | 0 |
| 2026-10-29 | + 2 colluders | 628 338 914 (exact) | 1.20–1.25 | 319–324 | 2 of 2 | 0 |

Real devices with verification on (2026-10-29): the phone (Adreno 642L, Chrome 156, through
the public HTTPS address) and 8 native workers on the server rendered 1280×720 at 512 spp
(128² tiles × 64 spp, 8 passes: 480 units) in 62.5 s. No disputes and no disagreements.
Of the 23 units computed by both the phone's GPU and a server CPU, 18 were bit-identical
and 5 differed slightly yet agreed within the tolerance: on full tiles a real GPU
occasionally takes another branch, although it matched every self-test vector exactly.
Exact comparison alone would have rejected the phone. The phone became trusted during
the job and computed 54 units alone; 58 of 58 decided honeypots were answered correctly.

Two rounds each. No wrong result was accepted in any run: every scenario produced the
honest count. About 150 honeypots per round caught the cheaters (6–7 wrong answers).
Without adaptive replication the overhead would be at least 2.0; trusted clients halve it.

Found by these runs and fixed: a deadlock between a ban (which reverses verdicts on
other clients' leases) and a concurrent completion dropped a worker's connection
(transactions are now retried on `40P01`/`40001`); and reversing verdicts read the new,
not the old, value from `RETURNING`, so honest clients kept marks earned against
colluders' answers.

Chaos panel on the server (2026-11-03, spec 0008): a 640×360 render (360 units) with 4
honest simulated devices (300 ms per unit) and cheaters added through the panel's API.

| Cheaters | Caught after | Units they got accepted | Redone | Result |
|---|---|---|---|---|
| 1 random | 3.4 s (3 disagreements) | 0 | — | Done |
| 2 colluders | ~70 s (first: 2 failed honeypots; second: disagreements) | 49 of 360, the job had already finished | 49, in 11 s; the job reopened and finished again | Done, all 49 recomputed by honest devices |

Before this run's fix a ban only redid units of jobs still running, so the 49 tiles
would have stayed in the finished image.

## Coordinator capacity (load test, spec 0006)

Setup: dev PC (20 threads), release coordinator and PostgreSQL 18 (Docker) on the same
machine, redundancy 2 with honeypots on, π units of 2¹⁶ samples (≈ free to compute), so
the coordinator is the only bottleneck. `sim-worker --in-flight 4`, connections ramped
over 2–5 s. Round trip = result sent → ack received.

| Date | Workers | Run | Results/s | Round trip p50 / p95 / p99 | Failed |
|---|---|---|---|---|---|
| 2026-10-30 | 10 | 20 s | 508 | 37 / 92 / 123 ms | 0 |
| 2026-10-30 | 100 | 20 s | 564 | 355 / 516 / 613 ms | 0 |
| 2026-10-30 | 300 | 15 s | 718 | 741 / 1249 / 1378 ms | 0 |
| 2026-10-30 | 1000 | 30 s | 841 | 2147 / 3209 / 3905 ms | 0 |

Limit: every completion updates its job's row, so results for one job queue on that row
lock. PostgreSQL wait events during the run are almost all `Lock:tuple` and
`Lock:transactionid`; the coordinator used ~33 % of one core and each database backend
~14 %. Real units take seconds (a phone renders about one 64-pixel tile per second), so
one job serves several hundred devices before this lock binds. These runs predate
the changes under [Scale](#scale-load-tests) below, which shorten the time each
completion holds that lock.

## Public relay (Tailscale Funnel)

| Date | Path | Measured | Result |
|---|---|---|---|
| 2026-10-30 | Home line (Cloudflare speed test) | 20 MB up ×2, 50 MB down | 4.5 MB/s up, 21.9 MB/s down |
| 2026-10-30 | Through Funnel (3 ingress addresses × 3) | 2.0 MB PNG download | median 534 KB/s (216–1384), first byte 0.30–0.90 s |
| 2026-10-30 | Direct tailnet path, same file | 2.0 MB PNG download | 18.2 MB/s, first byte 0.03 s |
| 2026-10-29 | Phone through Funnel (commit b12fa25) | path-tracer results upload | ~300 KB/s, 1.62 units/s |
| 2026-10-30 | Through Funnel, one stream (3 ingress addresses) | 1.87 MB request body upload | 0.72, 0.91, 1.43 MB/s |
| 2026-10-30 | Through Funnel, 4 / 12 parallel streams | 1.87 MB each | 1.36 / 1.74 MB/s in total |
| 2026-10-30 | Direct tailnet path, same body | 1.87 MB upload | 21.4 MB/s |

A 64-pixel tile result is 65.5 KB (64·64·3 floats in base64), so Funnel's ~1.5 MB/s of
upload carries about 25 results per second for the whole grid. With the demo defaults a
phone finishes a tile in ~0.1 s (~650 KB/s of results each), and every tile is computed
twice until devices are trusted: through Funnel the room computes at the speed of two or
three phones, however many join. The relay, not the coordinator or the home line,
limits the demo.

## Public address: relay sweep (spec 0006)

Method (2026-11-03): `sim-worker` in a container on the server, `--in-flight 4`, 2 s
ramp, 30 s per run, path-tracer units of 64² tiles × 2 spp (a 62 KB result, almost no
computing), production verification. Through the new address it connects to the
home line's public IP (`--connect-to`), so traffic leaves the server, turns at the
router and comes back in through the front Caddy (TLS), Swarm's proxy and the
coordinator. Through Funnel it crosses the internet to Tailscale's relay and back.

| Workers | `swarmrelay.duckdns.org`: results/s | MB/s | round trip p50 / p95 | Funnel: results/s | MB/s | round trip p50 / p95 | Funnel connections failed |
|---|---|---|---|---|---|---|---|
| 1 | 50 | 3.1 | 25 / 52 ms | 11 | 0.7 | 171 / 338 ms | 0 |
| 5 | 292 | 18.0 | 25 / 44 ms | 27 | 1.7 | 354 / 938 ms | 0 |
| 10 | 311 | 19.2 | 52 / 121 ms | 28 | 1.8 | 695 / 1801 ms | 0 |
| 30 | 319 | 19.8 | 134 / 326 ms | 30 | 2.0 | 1110 / 3215 ms | 10 of 30 |

The direct address carries about ten times what Funnel does, with no failed
connections; Funnel also refused a third of 30 simultaneous devices. The plateau at
~20 MB/s matches the direct LAN path measured before (17.5–18.2 MB/s): the TLS front
adds no limit of its own. For devices outside, the home line is the ceiling: 21.7–22.1
MB/s down (results arriving), 4.8 MB/s up (units and images leaving), measured the
same day. With 62 KB per result that is ~350 results/s, about 35 phones rendering
default units at full speed.

The sweep from the dev laptop, which was on a phone hotspot tunnelled home, measured
that link instead (86 KB/s up) and is not counted.

## Scale (load tests)

Method: a second coordinator on the server (Xeon E5-1620, 4C/8T, 2012; it also runs
other services) with its own database and production settings (2 agreeing results per
unit, honeypots, spot checks). Simulated workers run on the dev laptop and connect over
the LAN; each waits a set time per unit, as a device would, instead of computing for it
(`sim-worker --delay-ms`). New clients, so no worker is trusted yet: about 2.3 results
per unit (two copies plus 20 % honeypots for new clients).

| Date | Workers | Unit time | Job | Results/s (steady) | Request → unit (p50 / p95 / p99) | Failed workers | Result |
|---|---|---|---|---|---|---|---|
| 2026-10-29 | 100 | 1 s | π, 2 000 units | 92 (of ~100 ideal) | 6 / 9 / 12 ms | 0 | Exact |
| 2026-10-29 | 1 000 | 1 s | π, 10 000 units | 930–980 (of ~1 000 ideal) | 19 / 209 / 356 ms | 0 | Exact |
| 2026-10-29 | 1 000 | none (saturation) | π, 10 000 units | 1 000–1 100 | 462 / 553 / 703 ms | 0 | Exact |
| 2026-10-29 | 1 000 | 1 s | path tracer 1280×720, 7 200 units, render page open | 600–850 | 200 / 469 / 653 ms | 0 | Done in 43 s |

All 1 000 workers connected within 5 s (and at once without a ramp) and none failed.
At saturation the server runs out of processor (PostgreSQL ~5 cores, coordinator ~1);
path-tracer results are larger, and in that run other services on the server took two
cores. For comparison, a school lab of 30 PCs needs about 75 results/s and 30 phones on
the GPU about 200.

Found by these runs and fixed:

- The projector page fell 15 s and more behind with 1 000 devices (it showed 8 % while
  the job was at 96 %): the coordinator sent one event per decided unit, and the browser
  copied the whole state for each. Decided units now go out in batches every 250 ms;
  the page then showed every job finished within a second of the real end.
- Picking a known-answer unit (honeypot) scanned every unit of a finished job and found
  none in about a third of the tries: `random()` in the join condition was drawn anew
  for every row. It is now drawn once and uses the index.
- Every decided unit updates its job's row, and each commit waited for the disk while
  holding that row, so a job's results went one at a time. Results are now committed
  without waiting for the disk (a database crash may lose the last fraction of a second
  of results, which are then computed again; job creation still waits). Short queries
  no longer pay for JIT compilation either. p95 latency with 1 000 workers went from
  246 ms to 173 ms.
- Each image request held the lock that every accepted unit needs while it read the
  database and encoded the PNG. Units now update their own tile, and one cached PNG is
  shared by all viewers.

Also found (outside the load tests):

- A worker that lost its connection while computing, and got new units on the new
  connection before the old one finished, stopped computing: it held the new units
  (keeping them alive with heartbeats) for up to the 10-minute lease limit. Found with
  a unit test that drops the connection at exactly that moment.
- WebSocket pings reset the coordinator's idle timer, so a connection kept open by a
  proxy, with the worker gone, held its units indefinitely.

## Encrypted traffic (spec 0023)

**Cost of internal TLS, 2026-12-08.** The coordinator and PostgreSQL in Linux containers
on the dev laptop (OrbStack, 10 cores), with the setup of [Coordinator
capacity](#coordinator-capacity-load-test-spec-0006): redundancy 2 with honeypots,
π units of 2¹⁶ samples, 100 `sim-worker`s in containers, `--in-flight 4`, ramped over
3 s, 23 s per run. *Plain*: `ws://` to the coordinator and `sslmode=disable` to the
database. *TLS*: `wss://` (TLS 1.3, rustls) and `sslmode=verify-full` (TLS 1.3). Runs
alternated.

| Run | Plain results/s | TLS results/s | Round trip p50 / p95 / p99, plain | TLS | Failed |
|---|---|---|---|---|---|
| 1 | 552 | 581 | 36 / 64 / 67 ms | 41 / 58 / 62 ms | 0 |
| 2 | 582 | 581 | 32 / 51 / 56 ms | 40 / 58 / 60 ms | 0 |
| 3 | 582 | 580 | 31 / 51 / 56 ms | 40 / 58 / 62 ms | 0 |

Throughput is the same within the noise between runs (spec 0023's bar was at most 5 %
lost); the median round trip is about 8 ms longer, p99 about 5 ms. The first plain run
warmed the database.

**Public site, 2026-12-08, after the deploy.** `testssl.sh` 3.2.5 against
`swarmrelay.duckdns.org`: TLS 1.3 only (SSLv2 to TLS 1.2 not offered), only
forward-secret AEAD suites (AES-256-GCM, ChaCha20-Poly1305, AES-128-GCM), key exchange
X25519MLKEM768, X25519 or P-256. The hops behind it (the host's Caddy to Swarm's proxy,
the proxy to the coordinator and the site, the coordinator and the backups to
PostgreSQL) are TLS 1.3 with the private CA. On the test stack a packet capture in the
coordinator's, the database's and the site's containers found none of the marker
strings sent through them (an e-mail, a job's seed, a cookie); the same capture on the
proxy's plain loopback port found the marker, so the method sees plaintext where there
is any. A `sim-worker` on the laptop completed units through the public address and
through the Funnel; a browser joined the public network.

**The capture, automated (2026-12-18).** `scripts/capture-check.sh` on the MacBook (Docker
in a VM, the server stack built from the tree): a π job of 8 units with a random 9-digit
seed and a random API key, done by two simulated devices joining through the proxy; three
pages of the site with a random cookie. Captured inside each container (`tcpdump -i any`):

| Container | Bytes | seed | API key | result | cookie |
|---|---|---|---|---|---|
| proxy | 290,598 | absent | absent | absent | absent |
| coordinator | 308,200 | absent | absent | absent | absent |
| site | 101,712 | absent | absent | absent | absent |
| PostgreSQL | 268,115 | absent | absent | absent | absent |

The control, a marker in a header to the proxy's plain loopback port, was found in the
proxy's capture. The same check runs in CI (`Encrypted traffic` workflow).

**Crypto provider: ring → aws-lc-rs, 2026-12-09.** Dev laptop (Apple M1 Max, 10 cores,
macOS, Rust 1.95, `strip=none` as on every Mac build). Clean `cargo build --release -p
agent -p coordinator` into an empty target directory, main against the change:

| | ring + aws-lc-rs (before) | aws-lc-rs only (after) |
|---|---|---|
| Wall time | 93.3 s | 92.9 s |
| Crates compiled | 322 | 320 |
| `coordinator` | 29,216,176 bytes | 28,693,600 bytes (−1.8 %) |
| `swarm-agent` | 24,331,136 bytes | 23,769,936 bytes (−2.3 %) |

aws-lc-sys was compiled before the change too (reqwest's `rustls` feature), so nothing
new is built; ring no longer is. Handshake cost, one client in a loop over loopback
against the coordinator's `server_config` (release, 2,000 handshakes each, two rounds):
X25519MLKEM768 836 and 792 µs, X25519 773 and 760 µs per handshake including the TCP
connection, so the post-quantum share costs about 30–60 µs once per connection.

## Sequence alignment (spec 0024)

**2026-12-10, dev laptop** (Apple M1 Max, 10 cores). Kernel alone, release build, one
core, a 500-letter query against 400 sequences of 1,000: **304 M cells/s** (protein),
**316 M cells/s** (DNA).

**A real search on the swarm** (`scripts/sw-dataset.sh`, UniProt, CC BY 4.0): 10
*Bacillus subtilis* housekeeping proteins (6,071 letters: GAPDH, RecA, SecA, RpoB, GyrB,
DnaK, GroEL, EF-Tu, EF-G, ATP synthase β) against the whole *E. coli* K-12 proteome
(4,403 proteins, 1,354,442 letters): 8.2·10⁹ cells in 47 units. Computed by Chromium
(WebAssembly on its CPU threads, 9 threads) and `swarm-agent` (native, 10 threads) on
this laptop together, against the development coordinator:

- Every query's best hit is its *E. coli* counterpart (G3P1→GapA 979, RecA→RecA 1071,
  SecA→SecA 2169, RpoB→RpoB 2848, GyrB→GyrB 1798, DnaK→DnaK 1746, GroEL→GroEL 1687,
  EF-Tu→EF-Tu 1618 — tied with the second, identical EF-Tu gene, as it should — EF-G→EF-G
  2144, AtpD→AtpD 1524). GAPDH's alignment: 56 % identical, 74 % similar, 3 gaps over
  333 columns.
- With one result per unit, the job finished **11 s** after the agent joined (the
  browser had started first): 33 units by the browser, 14 by the agent, every one's best
  hit re-scored by the coordinator.
- With two devices per unit (`SWARM_REDUNDANCY=2`): the agent, now trusted, computed all
  47; the 7 spot-checked units were computed by the browser as well and **agreed
  exactly** (no disagreement recorded): WebAssembly and native give the same bits.
- Mean time per unit: 0.65–0.87 s native, 0.69 s in the browser (units of about
  1.7·10⁸ cells, so roughly 200–260 M cells/s per thread either way).

**On the GPU (phase 2), 2026-12-10.** The kernel against random sequences (the agent's
`gpu_alignment_matches_the_cpu` test, release build; equal to the CPU kernel on every
one), in M cells/s:

| Query letters | M1 Max CPU, one core | M1 Max GPU (Metal) | i5-14600KF, one core | RTX 4060 (Vulkan) |
|---|---|---|---|---|
| 37 (DNA / protein) | 311 / 311 | 2,779 / 2,816 | 324 / 224 | 6,988 / 6,522 |
| 400 | 311 / 315 | 3,633 / 4,519 | 372 / 217 | 16,208 / 15,785 |
| 2,500 | 311 / 310 | 5,979 / 5,849 | 364 / 220 | 20,731 / 3,778 |

(One-letter queries are too little work for a GPU: 66–260 M cells/s.) The real search
above, again: Chromium on the M1 Max computed all 47 units on its GPU through WebGPU at
**51 ms a unit** (690 ms on its CPU threads), the whole search done 4 s after a second
device joined; that device's GPU computed 9 of the units again and agreed on every one,
and the result is identical to the CPU run's.

## Native agent beyond 8 cores (spec 0022)

**2026-12-10, dev laptop** (Apple M1 Max: 8 performance and 2 efficiency cores, on
battery at 88 %). Release `coordinator` (redundancy 1) and `swarm-agent run --cpu-only
--when always --power 100` on the same machine; a π job of 600 units × 2²⁷ samples,
timed from creation to finish by the coordinator. A fresh agent each run, 8 slots
(`--threads 8`, the old cap) and 10 (one per core, now allowed) alternating:

| Slots | Round 1 | Round 2 | Round 3 | Mean |
|---|---|---|---|---|
| 8 | 15.04 s, 39.9 units/s | 14.26 s, 42.1 units/s | 14.76 s, 40.6 units/s | 40.9 units/s |
| 10 | 14.15 s, 42.4 units/s | 14.37 s, 41.8 units/s | 14.73 s, 40.7 units/s | 41.6 units/s |

+2 %, within the rounds' spread: on this machine the two cores beyond 8 are efficiency
cores and add next to nothing to integer work the performance cores already saturate.

**2026-12-10, a desktop beyond 8 threads** (the owner's PC: Intel Core i5-14600KF, 6
performance cores with two threads each and 8 efficiency cores, 20 threads; 31 GB; Arch
Linux 7.3). Same job, same procedure, a local coordinator:

| Slots | Round 1 | Round 2 | Round 3 | Mean |
|---|---|---|---|---|
| 8 | 20.02 s, 30.0 units/s | 20.96 s, 28.6 units/s | 21.04 s, 28.5 units/s | 29.0 units/s |
| 20 | 14.02 s, 42.8 units/s | 15.49 s, 38.7 units/s | 14.67 s, 40.9 units/s | 40.8 units/s |

**+41 %**: what the old cap of 8 left unused on a 20-thread PC.

## Native agent on a Linux desktop (spec 0022)

**2026-12-10, the same PC** (Arch Linux, GNOME 51 on Wayland, NVIDIA RTX 4060 with
driver 620.73). Release build of 8e89025.

- `swarm-agent info`: 20 cores, AVX2 and FMA, and the GPU through Vulkan passes the π,
  path-tracer and neural-sweep checks (the first NVIDIA card checked).
- `install`: a systemd user service (`Nice=19`, restarts on failure), the status page
  answering, the tray started and registered on the session bus
  (`org.kde.StatusNotifierItem-…`), its autostart entry valid by `desktop-file-validate`.
  GNOME shows no tray icons without the AppIndicator extension, which this desktop does
  not have: the icon is registered and waits for a host.
- The screen rule on a real desktop: the Caffeine extension keeps an idle inhibitor, and
  the agent held as „a program keeps the screen on“ (GNOME's `IsInhibited(8)` = true),
  which led to `--ignore-screen` for such computers. NetworkManager reports the wired
  connection as „guessed not metered“ (`u 4`), read as not metered.
- A signed update (a throwaway key): the installed 0.1.0 took a signed 0.1.1 from its
  coordinator, replaced both programs (kept as `.old`) and exited with 75; systemd started
  it again as 0.1.1, **12 s** from install to the new version. Its device key: a
  key-derived id, the same before and after the update, the key file `-rw-------`.
- `uninstall`: the service, the autostart entry, the state folder and both programs gone.


## A phone on mobile data through the public address

2026-11-03: Nothing Phone (1), Chrome, on 5G (A1), opened `https://swarmrelay.duckdns.org/worker`
(Let's Encrypt certificate, nothing installed) and tapped „Включи се“ on the redesigned page.
It joined, kept the screen on and rendered a 640×360 job at 75 % power: 166 of 240 tiles in
about two minutes, alone. The rest were spot checks that wait for a second device, so the job
was stopped there. Battery 94 %, 35 °C, on a charger.

2026-11-03, after spec 0010: the same phone on 5G opened `/join`, typed the code `public`
and joined on its graphics card (Adreno 6xx); the network card showed it live. The glass
header showed the page under it sharply: the production CSS had lost
`backdrop-filter` (only the `-webkit-` twin survived the minifier, which Chromium
ignores). Fixed the same day; `e2e/look.e2e.ts` guards it.

## Contributor safety on a real phone (spec 0007)

Nothing Phone (1), Chrome 156, on USB power, worker page through `adb reverse` to the dev
server; π units of 2²⁷ samples (~165 ms on the Adreno 642L). 20 s per level.

| Date | Power | Units/s | Unit time | Share of time computing |
|---|---|---|---|---|
| 2026-10-30 | 100 % | 6.10 | 161 ms | 98 % |
| 2026-10-30 | 75 % | 4.70 | 168 ms | 79 % |
| 2026-10-30 | 50 % | 3.00 | 167 ms | 50 % |
| 2026-10-30 | 25 % | 1.45 | 173 ms | 25 % |

Pause: pressing Home hid the page; the coordinator logged the worker leaving and
returned its one prefetched unit at once, and no unit was computed in the next 10 s.
Back in Chrome, the page rejoined within 4 s and computed 5.8 units/s again. The battery
pause is covered by unit tests only (the phone's battery state cannot be lowered without
overriding system settings).

**Known limit: the battery pause works only in Chromium browsers** (2026-11-21, M1 Max).
`navigator.getBattery` exists in Chrome 158 and Edge 157 (both report the Mac's charge),
but not in WebKit 27.2, Safari's engine, nor in Firefox 157: neither engine offers the
Battery Status API to web pages. In Safari (on a Mac or an iPhone) and in Firefox the
pause below 30 % therefore never fires; the power level, the pause on a hidden page and
„Спри“ still apply. The Screen Wake Lock API is present in all four.

## Random number generator validation (π template)

Method: 16 units × 2²² samples per run (67.1M samples), independent seeds per
run, error of the π estimate measured against the exact value. `z` is the mean
error divided by its standard error; |z| > 3 means a real bias. A good generator
also matches the binomial standard deviation √(π(4−π)/N) = 2.00·10⁻⁴.

| Date | Generator | Grid point | Runs | Mean error | z | SD | Verdict |
|---|---|---|---|---|---|---|---|
| 2026-10-27 | `pcg_hash(base+2i)`, `pcg_hash(base+2i+1)` | cell corner | 40 | +2.71·10⁻⁴ (vs lattice) | +7.8 | 2.21·10⁻⁴ | Biased; rejected |
| 2026-10-27 | `pcg2d(i, base)` | cell centre | 400 | −2.8·10⁻⁶ | −0.3 | 1.67·10⁻⁴ | Unbiased but samples correlated (SD 17% below binomial) |
| 2026-10-27 | `pcg2d(i, base)` + `lowbias32` | cell centre | 400 | +4.2·10⁻⁶ | +0.4 | 2.12·10⁻⁴ | **Chosen**: unbiased, binomial variance |

Grid bias: testing cell corners of a 32768² grid overestimates π by 1.21·10⁻⁴;
testing cell centres of a 16384² grid reduces it to 1.1·10⁻⁶.

## Neural network sweep: integer training against f32 (spec 0011)

2026-11-03, `cargo run --release -p kernels --example nn_sweep`, one core of the
development laptop. The same networks, the same initial weights and the same batches,
trained once with the integer arithmetic every device uses and once in `f32`; accuracy
on the 1 024 held-out `glyphs` images (chance: 10 %).

| hidden | layers | lr | batch | steps | integer | f32 | ms (integer) |
|---|---|---|---|---|---|---|---|
| 32 | 1 | 0.05 | 32 | 600 | 67.4 % | 67.6 % | 199 |
| 32 | 1 | 0.2 | 32 | 600 | 71.9 % | 71.6 % | 199 |
| 64 | 1 | 0.1 | 32 | 600 | 73.4 % | 73.8 % | 429 |
| 128 | 1 | 0.1 | 32 | 600 | 75.1 % | 75.0 % | 1022 |
| 128 | 1 | 0.3 | 32 | 600 | 80.9 % | 80.7 % | 1038 |
| 64 | 2 | 0.1 | 32 | 600 | 76.4 % | 75.9 % | 638 |
| 128 | 2 | 0.1 | 32 | 1000 | 82.7 % | 83.0 % | 3201 |
| 128 | 1 | 0.02 | 32 | 600 | 66.2 % | 66.1 % | 1022 |
| 16 | 1 | 0.1 | 16 | 600 | 56.2 % | 56.2 % | 54 |
| 256 | 1 | 0.1 | 64 | 600 | 75.3 % | 75.6 % | 4010 |

Integers cost nothing measurable: every pair is within half a point. The settings matter
(56 % to 83 %), which is what makes a sweep worth running. A first version of `glyphs`
was too easy (99–100 % for every setting); stronger distortion, noise and a stray stroke
on half the images give the spread above.

Bit-exactness, checked the same day on the shared vectors (`templates/nn/vectors.json`):
the Rust reference, its WebAssembly build in Chromium and Firefox, and the WGSL kernel on
Chromium's WebGPU (SwiftShader) give the same accuracy, loss curve and SHA-256 of the
final weights for every vector. A local sweep of 48 trainings on 12 simulated devices
finished in seconds; the best setting reached 82.8 % (1 × 128, learning rate 0.4).

The same sweep natively on one core of the M1 Max (2026-11-21, `aarch64-apple-darwin`):
every integer accuracy is identical to the table above, while the `f32` column differs on
two rows by 0.1 point (128 × 1 at lr 0.1: 75.1 %; 256 × 1: 75.7 %). Floating point
differs between x86-64 and ARM; the integer training does not. Times: 52 ms to 3 455 ms
(the table's 54–4 010 ms). On the M1 Max's GPU the shared vectors are bit-exact in Chrome,
Edge, WebKit and Firefox ([above](#browser-engines-automated-tests)).

## School timetables (spec 0013)

Example high schools from `timetable::sample` (grades 8–12, 31 hours a week per class,
5 days × 7 periods, subject teachers with full loads, labs and gyms in proportion, one
teacher in eight away one day a week). Dev PC (Intel i5-14600KF), one thread, release
build; `cargo run --release -p timetable --example searches -- CLASSES ITERATIONS SEARCHES [L]`.

Speed (2 000 000 iterations, one search): 0.38 s for 20 classes (620 lesson hours), 0.40 s
for 40 (1 240), 0.41 s for 60 (1 860): an iteration costs the same whatever the size, as
costs are updated incrementally. The WebAssembly build that browsers run (Node 24, same
machine) takes 0.45–0.48 s for the 40-class school and gives exactly the native costs
(60, 35, 50 for searches 0–2).

MacBook Pro M1 Max, one thread, natively on ARM (2026-11-21): 0.46 s for 20 classes,
0.49 s for 40, 0.48 s for 60, with exactly the same costs as the dev PC (10, 60, 150 for
one search; 60, 35, 50 for searches 0–2 of the 40-class school).

History length `L` of late acceptance, 40 classes, six searches each (cost; every
timetable valid, so costs are soft only):

| L | 2 000 000 iterations | 10 000 000 iterations |
|---|---|---|
| 1 | 70 70 60 55 45 65 | 0 30 10 20 10 5 |
| 10 | 60 60 45 65 60 35 | — |
| 20 | 75 35 80 35 55 70 | 5 5 5 0 5 20 |
| 50 | 85 50 50 75 55 60 | 0 0 5 5 5 0 |
| 100 | 55 60 65 80 75 55 | 5 5 5 10 5 5 |
| 200 | 70 105 105 85 100 80 | 5 10 10 0 10 0 |
| 500 | — | 35 25 30 40 40 30 |

At the budgets a unit has, lengths from 10 to 100 do best and longer ones have no time
to settle (the first portfolio, 500–5 000, gave costs of 400–1 000 at 10 M iterations).
Units therefore cycle through L = 10, 20, 50, 100.

Best cost against the number of searches (2 000 000 iterations each, the portfolio):

| Classes | 1 | 2 | 4 | 8 | 16 | 32 | Spread of the 32 |
|---|---|---|---|---|---|---|---|
| 20 | 10 | 5 | 0 | 0 | 0 | 0 | 0–25 |
| 40 | 60 | 35 | 35 | 35 | 35 | 35 | 35–80 |
| 60 | 150 | 150 | 150 | 125 | 125 | 125 | 125–240 |

Every search found a valid timetable (no clashes, no unavailable slots). More searches
give a better best timetable, with diminishing returns; the spread is what a single
computer running one search would risk. These example schools are easier than a real
one (no class or room preferences beyond the gym and labs): the numbers for a real
school's data are still to be measured.

### Against published problems (spec 0062)

2026-12-27, MacBook Pro M1 Max, release build, five searches at a time, all of the job on this one machine.
[XHSTT-2014](https://www.utwente.nl/en/eemcs/dmmp/hstt/archives/XHSTT-2014/) of the University of Twente has 25
problems of schools of ten countries. Three of them, of Brazilian schools, fit our rules. The other 22 need what
we cannot say: students' own choices, a teacher or a room picked by the search, lessons of several classes or
teachers, double lessons that must not be split. `scripts/published-timetables.py` turns each into our school,
searches it with the code devices run, and scores the timetable by the archive's own rules, apart from our cost.
The archive has no timetables to check that scorer with; the script only makes sure that no score is better than
the best known, which for these three are proven optimal.

Broken wishes by the archive's rules (fewer is better); every timetable in the table breaks no hard rule but the
one marked:

| Problem | Before (no double lessons, no teacher's days) | 32 searches of 2 000 000 | 32 of 8 000 000 | Best known |
|---|---|---|---|---|
| BR-SA-00 | 247 | 13 | 13 | 5 |
| BR-SM-00 | 262, with 2 hard | 78 | 82, with 1 hard* | 51 |
| BR-SN-00 | 675 | 66 | 66 | 35 |

"Before" is 16 searches of 2 000 000 by the version that could not be told the two wishes, so it says what they
are worth and not only what the search is. All three problems took 27 s with 2 000 000 iterations and 126 s with
8 000 000.

\* A subject twice in a day: a hard rule there, a wish of weight 50 here. Our cost was lower (635 against 640).

What this says: the timetables are valid and close, and not the best there are. Searching four times longer
did not help these schools: the searches settle before that. Longer histories (up to 10 000, at both budgets)
and shaking a search that has settled (at 2 000 000) were tried, and none was better on all three.

Speed with the new rules: one search of 2 000 000 takes 1.9 s for the example schools of 20 and of 60 classes with
double lessons, against about 0.5 to 0.8 s without: a chain moves many hours, and is charged for them.

## Language models on the swarm (spec 0017)

2026-11-21, MacBook Pro M1 Max (macOS 26.3.1, mains power), SmolLM2-360M-Instruct
(`q4f16`, 273 MB of files) through transformers.js 4.3.2 on WebGPU, one browser alone on
the local grid, 50 English prompts, system prompt „Answer in one or two sentences.“, at
most 64 new tokens, greedy decoding.

| Browser | First unit (model loaded from the server) | First unit, model from the cache | Other units | Tokens/s | 50 prompts |
|---|---|---|---|---|---|
| Chrome 158 | 2 029 ms | 2 008 ms | 426 ms | 67.4 | 23.2 s |
| Edge 157 | 2 516 ms | 2 034 ms | 429 ms | 67.0 | 23.9 s |
| WebKit 27.2 (Safari's engine) | 1 913 ms | 1 842 ms | 449 ms | 65.0 | 24.1 s |

Tokens per second count every generated token over the units' compute time, the prompt
included; answers averaged 28 tokens. Loading the model costs about 1.6 s on top of a
unit, whether its files come over the network (here from the same machine) or from the
browser's checked copy: hashing 273 MB and preparing the GPU dominate. Over the home
line (4.8 MB/s up, [above](#public-address-relay-sweep-spec-0006)) the download alone is
about a minute per device, once.

**Do different GPUs choose the same tokens?** The same 50 prompts in the three browsers:

- Chrome and Edge (the same shader compiler, Tint): identical answers for 50 of 50, margins
  included.
- Chrome or Edge against WebKit (another compiler on the same GPU): identical for 34 of 50.
  Every other answer parted at a token both browsers chose by at most 0.31 (logit of the
  chosen token minus the runner-up's), at token 5 to 29, never at the first.
- Margins of Chrome's 1 416 tokens: median 1.97; 74 below 0.1, 253 below 0.5. 16 of 150
  first tokens (all three browsers) were chosen by less than 0.5.

With exact agreement, an honest iPhone and an honest Android phone would have disagreed on
a third of the prompts, and each disagreement counts against a device's trust. Phase 1
therefore takes the near-tie rule from phase 3: two answers agree when they are the same
up to a token both devices chose by less than 0.5, and not at the first token (matching
the first token takes running the model). Under it all 150 pairs above agree.

**„Спри“** during a 512-token answer: the page stopped 24 ms after the click; the
coordinator released the unit as the device left and it went back to the queue with no
result.

**Language.** SmolLM2-360M answers English well and does not answer Bulgarian: for
„Какво е фотосинтеза?“ and „Назови три реки в България.“ it repeated the question. A
model for Bulgarian prompts is still to be chosen and measured.

**Caching in WebKit.** In Chrome and Firefox a new page reads the model from Cache
Storage with no request. In WebKit as Playwright opens it (a private session) a new
page's worker found the cache empty and downloaded the files again; a Safari profile on
a real device is still to be checked.

**On a phone (2026-11-21).** Nothing Phone (1) (Adreno 642L, Android 15, Chrome 157, on
a charger), on the Mac's dev server through `adb reverse`. The page reports WebGPU with
`shader-f16` and a 1 GiB largest buffer, so it qualifies for SmolLM2.

*With ONNX Runtime's defaults (the first run, the same 50 prompts):*

- **Wrong answers.** Every answer parted from the Mac's at the first token, 14 of 14, and
  the text is not language („together_mond_des+oles-268same-splitn_18…“). The near-tie
  rule agreed with none of them, so against a Mac these answers were refused, but two
  phones with the same GPU could have agreed with each other.
- **Speed.** 15.0 s per answer after a first unit of 33.8 s (download over USB, hash,
  set-up): 4.25 tokens/s.
- **GPU lost.** After 14 answers the page reported „GPU device lost“ and stopped; its two
  units in hand went back to the queue. Battery 40 °C, thermal status normal.

*Cause, found one setting at a time* (the prompt „What is the capital of France?“, the
model alone in a worker, the Mac's answer „The capital of France is Paris.“ as the
reference):

- With the runtime's own GPU device the Adreno's kernel log shows `gpu timeout` and
  `gpu fault`, and Chrome restarts its GPU process, for `q4f16` and `q4` alike. With a
  device made without the `subgroups` feature nothing hangs.
- Without subgroups the first token is right (logit 17.31 against the Mac's 17.44 for
  `q4f16`; 17.325 for `q4` on both) and every later token is wrong, differently from run
  to run: the prompt is computed right, decoding one token at a time is not. `q4` (32-bit
  activations) is just as wrong, so 16-bit floats are not the cause.
- Run on the CPU, one operator kind at a time: attention, the rotary embedding and the
  final matrix product leave the answer wrong; the layer norms
  (`SkipSimplifiedLayerNormalization`) make it right. In decoding the runtime fuses each
  layer norm with the 4-bit matrix product after it into one kernel; graph optimisation
  `basic` (no fusions) gives the right answer for `q4f16` and `q4`, `extended` does not.
- On the M1 Max the two settings cost 8 % (68.7 → 61.2 and 69.1 → 63.6 tokens/s over
  two runs of 96 tokens).

*With the runner's settings* (no subgroups, level `basic`, now for every GPU):

- **Known-answer check** („List the first five planets of the solar system, one per
  line.“, 20 tokens, every margin at least 0.80): the same 20 tokens on the phone, in
  Chrome, WebKit and the CPU path on the M1 Max; 7.1 s on the phone.
- **The phone and the Mac on the same units** (verification on, two answers per unit,
  30 English prompts, at most 64 new tokens): 30 of 30 agreed, 9 identical to the last
  token, 21 parted at a near-tie both devices reported (margins at most 0.23, at token 6
  to 52). 3.2 tokens/s on the phone, 19.4 s per answer (median; 14.1 to 34.1 s), 9.5
  minutes for the job, no GPU fault in the kernel log, battery 42 °C at the end.
- **A device that computes wrongly is refused.** With the fused kernels put back on the
  phone only for the test: its check failed, the two units it held went back without
  being charged a try, the coordinator gave it nothing more of the job, the page said so,
  and the Mac answered all 10 prompts.

## Model splitting, dry run at home (spec 0017, stage 2)

**2026-12-10.** Not the lab spike (that needs the lab): a dry run of its procedure and
tools (`scripts/split-spike`) on two machines at home, llama.cpp v1.1.1 built from
source on both (source SHA-256 `fc070bab…e4ed7b`), the 20 fixed prompts, greedy, 128
tokens each. `rpc-server` has no authentication, so it listened on its machine's
loopback only and the head reached it through an SSH tunnel.

**1. Two machines, two kinds of GPU.** Qwen4-35B-A3B (unsloth UD-IQ2_XXS, 2 files, 23 GB;
mixture of experts, 3 B active). Reference: the MacBook (M1 Max, 32 GB) alone, Metal.
Split: the MacBook as the head (Metal, ¾ of the layers) and the owner's PC (RTX 4060,
CUDA, ¼) over the LAN.

| | 1 stream | 4 streams | 16 streams |
|---|---|---|---|
| Reference, tokens/s | 34.5 | 57.0 | 76.8 |
| Split, tokens/s | 9.6 | 13.0 | 12.8 |
| Split, tokens identical to the reference | 76.1 % | 53.6 % | 68.1 % |
| The reference run again, identical to the first | **100 %** | 61.5 % | 61.7 % |

Load: 57 s for the reference from the external SSD, 72 s for the split (the PC's 4.1 GB
sent over the network). Fault test: `rpc-server` killed during a 16-stream run, the head
restarted on the MacBook alone: answers again **9.3 s** after the first failure, the
same as the reference's (the file was in the MacBook's cache by then).

**2. One machine, the same arithmetic.** Gemma4-26B-A4B (a community fine-tune, Q4_K_M,
17 GB; 30 layers, 128 experts, 8 active), on the owner's PC, CPU only (CUDA hidden), 10
threads each, 1 stream: the whole model in one process against layers 0–14 in the head
and 15–29 in an `rpc-server` on the same machine.

| | Load | tokens/s | Tokens identical to the reference |
|---|---|---|---|
| One process (reference) | 12 s | 15.50 | — |
| Split in two | 43 s | 15.24 | **77.5 %** |

What it shows:

- **Several streams are not reproducible even on one machine**: the same server and file
  gave 100 % the same tokens at 1 stream but about 62 % at 4 and 16 (which requests share
  a batch changes the arithmetic). Agreement can only be measured at 1 stream.
- **Splitting changes the answers even with the same arithmetic**: 77.5 % on one CPU,
  76 % across Metal and CUDA. The cause is in llama.cpp's paths for a split model, not the
  network or mixed hardware; once a greedy answer differs by one token, the rest of it
  differs.
- Speed and recovery are far inside the bar: the split costs nearly nothing on one
  machine, and a lost part recovers in seconds.

**Against the bar of spec 0017** (fixed before the run): the throughput and recovery
criteria would hold; the third, ≥ 95 % of tokens identical to the reference, cannot be
met by llama.cpp's splitting as it is, in the friendliest setup there is. Run as written,
the lab spike would be a **no-go on that criterion**. See spec 0017 for what this means
for the lab run (to be decided before it, never after).

## Interface cost (design refinement, 2026-11-23)

Dev laptop (MacBook Pro M1 Max, macOS 26.3.1), headless Chromium 156 from Playwright 1.64.1
with WebGPU on SwiftShader, local coordinator and dev server, 18 simulated devices
computing π units in the background.

Worker page while this browser computes (390×844, power 100 %, 20 s windows, two runs
each, Chrome DevTools Protocol `Performance.getMetrics`):

| Page | Main-thread time | Style recalculations | Layouts |
|---|---|---|---|
| Before: the circle inside the ring's SVG turns, the live dot pulses with `box-shadow` | 57.4 / 56.5 ms per s | 60 per s | 60 per s |
| After: the whole SVG turns, the dot's ring scales and fades | 3.3 / 6.3 ms per s | 2.8 / 7.0 per s | 0.3 / 0.8 per s |
| After, with reduced motion (nothing moves) | 3.0 / 1.9 ms per s | 1.1 / 0.8 per s | 0.9 / 0.7 per s |

The "before" row injects the previous ring and dot styles into the current page. Units
per second are not compared: this browser shared one queue with 18 simulated devices,
so its share varied more between runs than any effect of the page.

Home page live field (1440×900):

| Devices | Drawing cost per frame | Frames drawn |
|---|---|---|
| 19 (18 simulated + this browser) | 0.05–0.06 ms (moving average) | 91 in 3 s while visible (30 per s cap) |
| 319 (300 more simulated) | 0.32 ms | — |
| 19, tab hidden | — | 0 in 3 s |
| 19, scrolled off screen | — | 0 in 3 s |

## Python sandbox (spec 0025, 2026-12-10)

CPython 3.15.2 for WASI under wasmtime 48, with the `pytest` template's pinned limits
(fuel 20·10⁹, 256 MB, 64 KB of output). Times are one run each, from
`cargo run --release -p sandbox --example check`, including starting CPython (no
compiled bytecode: the standard library is read from source every run).

| Machine | One task (start, import, 1–3 tests) | Loop of 10⁶ additions | 10⁷ | 3·10⁷ |
|---|---|---|---|---|
| MacBook, M1 Max | 142–164 ms | 253 ms | 1,240 ms | out of fuel at 1.76 s |
| King, i5-14600KF | — | 181 ms | 895 ms | out of fuel at 1.27 s |
| ThinkPad, Ryzen 7 7730U | — | 286 ms | 1,425 ms | out of fuel at 2.05 s |

The fuel runs out at the same point on every machine; only the time differs.

**Same output on every machine.** Eight tasks printing what could differ (string and
tuple hashes, set order, the random generator, `os.urandom`, floats from `sin`, `exp`,
`lgamma` and a long sum, the clock, `id` of a new object, deep recursion, a 1 GB
allocation, an endless loop): byte-identical outputs on macOS (APFS) and on both Linux
machines (ext4) — after one fix. The first run differed in `id(object())`: Linux lists
folders in another order than macOS, CPython's imports read those listings, and so
objects landed elsewhere in memory (which also reorders a set of plain objects). Since
then the standard library comes from one zip in a fixed order, the runner sorts every
listing and the run's files carry the fixed time.

**End to end.** A job of two tasks on a local coordinator with a fresh agent: the agent
fetched CPython from the coordinator (`/runtimes/`, 16 MB, checked by SHA-256), loaded
it, reconnected offering `python`, and checked both: the right solution passed 2 of 2,
an endless loop ended `out_of_time`. Coordinator test with simulated devices: a device
without the sandbox gets no unit; one claiming every test passed loses to two honest
ones.

## Code written by a model, then checked (spec 0025, 2026-12-10)

MacBook M1 Max, 32 GB; Qwen4-35B-A3B, Unsloth's UD-IQ2_XXS GGUF (23 GB, two files) on
the external SSD; llama.cpp 1.1.1 built from source (the Homebrew build, 0.9.0, does not
know Qwen4's tokenizer); two slots of 8,192 tokens; no thinking; temperature 0.2.

| Step | Time |
|---|---|
| Checking the model's two files against the catalog (first time) | 40 s |
| The same, remembered | under 1 s |
| llama-server loading the model from the SSD (first time) | 41 s |
| The same, files in the page cache | 1 s |
| One answer of about 300 tokens | 8 s (41 tokens/s) |
| Five tasks written, model already loaded | 34 s |

Five small tasks in MBPP's style, each with one visible and one to three hidden tests,
written and checked on the local coordinator: four passed their visible test at the
first round; **three were solved** after the checks with the hidden tests. One
(`remove_Occ`) passed its visible test with a wrong solution, which only the hidden
tests caught; one (ludic numbers) never ended within the fuel in four rounds. Stopping
the agent in the middle of a write stops llama-server with it; idle, llama-server
stops after two minutes.

### MBPP on four machines (2026-12-10)

MBPP's 500 test problems (task ids 11–510, `scripts/mbpp-tasks.py`): the statement is
MBPP's text, the visible test its first assert, the hidden tests the other asserts
(1,000+ in all). MBPP's own reference solutions pass all their tests in the sandbox on
497 of the 500, so the harness itself costs at most 3 points. Up to 4 rounds per task.
One coordinator on the MacBook (checks with quorum 2); the other machines reached it
through SSH tunnels.

- **Writers:** the MacBook (M1 Max, Metal, model on the external SSD) and King
  (i5-14600KF + RTX 4060 8 GB, attention on the GPU and the experts on the CPU:
  `--llama-arg=--n-cpu-moe --llama-arg=99`), two slots each.
- **Checkers:** both writers, the ThinkPad (Ryzen 7 7730U, Arch Linux) and the home
  server (Ubuntu 24.04, 4 threads at half power, an agent built in a Debian container).

| | |
|---|---|
| **Solved** (every visible and hidden test passes, checked by two devices) | **385 of 500 (77.0 %)** |
| Passed the visible test on the writing device | 444 of 500; 59 of them then failed a hidden test |
| Rounds used | 1: 384 · 2: 40 · 3: 5 · 4: 71 |
| Writing, 500 tasks | 2,348 s (39 min): **767 tasks an hour** with two writers |
| Tasks written | MacBook 263 (median 6.1 s, mean 17.6 s), King 237 (median 7.0 s, mean 19.4 s) |
| Tokens generated | 218,401 |
| Checking, 500 tasks | **9.1 s** after the writes were done |
| Checks computed | 553 for 500 units (trusted devices with spot checks): King 291, ThinkPad 125, MacBook 116, server 21; mean 0.26–0.70 s each |
| Disagreements between checkers | 0 of 553 |

The first attempt failed: one task's long expected values made the retries outgrow
llama-server's context of 8,192 tokens, the agent reported the refused request as a
failure, and after eight tries the coordinator failed the whole job. Since then each
round sends only the task, the last solution and its failures (cut to 3,000 bytes),
and a request the server refuses ends the unit with the best solution so far. The
rerun above refused nothing; that task used four rounds.

## The agent on a Windows 11 office PC (2026-12-11)

A Fujitsu Esprimo E520: Intel Core i3-4170 (2 cores, 4 threads, 2014), 3.9 GB of RAM,
Intel HD Graphics 4400, Windows 11 (10.0.26200), reached over SSH. swarm-agent 0.1.1 from
its release (the zip, its SHA-256 checked against `SHA256SUMS`), CPU only, against the
public address:

- It fetched CPython for WebAssembly from the coordinator and loaded it in **13 s**, then
  reconnected offering Python checks.
- With a π job (8 units of 2²² samples) and a Python job on the public network, it
  computed **all 8 π units and the Python unit**, every one agreeing with the other
  devices, with no "template hash mismatch" — the bug of 0.1.0, whose Windows build pinned
  templates checked out with CRLF line endings, never matching the coordinator's.
- Through SSH, Windows offered only its **Basic Render Driver** (a renderer in software,
  on the CPU) as the GPU; 0.1.1 took it, which would only take CPU time from the CPU
  kernels. The agent now refuses a renderer in software (`SWARM_SOFTWARE_GPU=1` allows one,
  for tests).

## The lab installer on the same office PC (spec 0051, 2026-12-27)

The Esprimo above, on a network of its own that cannot reach the server's home address;
`swarm-lab-0.1.1` built from `8d2eaf1`, against the live site over its public address:

- Silent install (`msiexec /qn`) with `JOIN=`: **4 s**, exit 0; it joined at once. Under a
  file name with the code and no parameter it joined too.
- After a restart, with nobody signed in, it was connected again within **50 s** of
  Windows' start. It runs as Local Service; its folder is closed to ordinary users.
- Silent removal left no process, task, folder or entry in the list of programs.
- With the ThinkPad (Radeon) and King (RTX 4060) in one network, three results wanted for
  every part: π (24 parts), a render (16), networks (2), a timetable (4) and a sequence
  search (1) finished in 0–2 s each; **no result was wrong** (92 judged).

Not yet seen there: stepping aside for a person at the keyboard (criterion 3).

## Twelve hours without a break (spec 0026, 2026-12-12)

08:28–20:28 local time, coordinator 0.1.1 (release build of `dc7bc3c`; King's agent from
`0ab70cf` after 11:31, see below) on King with its own PostgreSQL, two results per unit, honeypots and reputation on. Every
device reached it through SSH tunnels from the MacBook. A job every 2 minutes in turn: π,
a render, a neural sweep, a sequence search (10 *B. subtilis* proteins against 4,403 of
*E. coli*), Python tests (20 MBPP reference solutions), code by the model (5 MBPP tasks),
a timetable. `scripts/soak.py` sampled every minute.

| Device | What it ran |
|---|---|
| King, i5-14600KF + RTX 4060 | coordinator, PostgreSQL; agent on the GPU, writing code with Qwen4 |
| MacBook, M1 Max | agent on the GPU, writing code with Qwen4 from the SSD; two headless Chromium tabs (WebAssembly) |
| ThinkPad, Ryzen 7 7730U, Radeon Vega | agent on the GPU |
| Home server | agent, CPU, half power; 100 simulated devices reconnecting every 5–30 minutes as new ones; 5 cheaters and 3 colluders |
| Office PC, i3-4170 (2014), Windows 11 | agent 0.1.1, CPU |

**Work.** 360 jobs (51–52 of each kind, and the 50 checks of the code jobs), **200,405
units**, from 4,286 device identities. Median job time: π 0.9 s, render 1.4 s, sweep
0.4 s, timetable 0.8 s, Python tests 1.5 s, sequence search 13.4 s, code (writing and
checking 5 tasks) 55 s.

**Verdict of the script: FAIL, as written.** In detail:

| Criterion | Result |
|---|---|
| Every job done, known answers right | **359 of 360.** One code job failed at 11:27 (below) |
| Cheaters banned, nobody else | **Pass.** All 8, each within 12 s of its first wrong answer; 183,866 honeypot checks answered right by honest devices, 9 wrong, all by the cheaters |
| No overdue lease, no unit waiting 30 min | **Pass**, all 12 hours |
| Job time, last hour against the second (p95) | **Pass**: 33.7 s against 56.0 s |
| Database bytes per unit | **Pass** |
| Agents' memory after the first hour | **Pass** for every soak agent: King −31 %, server +0.9 %, MacBook +4 % (68 → 71 MB), ThinkPad −0.6 %, office PC +4 % (the script's raw figures, +28 % and +55 %, counted the side test's agents too; with them subtracted, from their own samples) |
| Coordinator's memory after the first hour | **Fail, +48 %**: 200 MB at 09:28, 209 MB at 11:28, then the side test's burst (297 MB at 12:28), and with that load steady **258 → 290 MB from 13:28 to 19:28, about 5 MB an hour**. Found and fixed on 15 December: see *The coordinator's memory under load* below |

**The failed job, and the fix.** From 11:26 the owner played a game on King, which took
4.2 GB of its 8 GB of graphics memory. llama-server could no longer load the model, the
agent reported each code unit as a plain failure, and the coordinator gave the same unit
back to King eight times in 20 seconds and failed the job, while the MacBook could have
written it. Fixed during the run (`0ab70cf`): a model that does not load makes the device
unfit for the job, so its units go to other writers. King ran the fixed agent from 11:31;
no job failed in the 9 hours after, the game running for part of them.

**Other events.** Windows Update restarted the office PC twice at 08:22–08:26, ending its
agent, which was started again (an installed agent starts with the computer). Hottest
sensors: King's CPU 82 °C, GPU 65 °C (mean 46 °C); ThinkPad CPU 84 °C; server CPU
74 °C, GPU 73 °C.

### Side test: the two quiet machines at full power

The ThinkPad and the office PC got little of the soak's work (the simulated devices and
the strong machines took the units first), so from 11:54 a second agent on each, at
100 %, joined a private network of their own fed with large jobs (quorum 2): renders
for eight minutes (which put 1.1 GB of tiles into the database; π only after that) and
π after. Until 20:29: **1,399 jobs; the ThinkPad's Radeon computed 365,367 units, the
office PC's CPU 46,365**, with **no disagreement** between the two. Their memory was
flat (ThinkPad 199 → 200 MB, office PC 26 → 27 MB); the office PC's CPU at 100 % for 8.5
hours.

### MBPP with three writers (2026-12-12, after the soak)

The same 500 MBPP tasks and model as on 10 December, on a fresh database of the same
coordinator; writers: the MacBook and King as before, and the **ThinkPad** (Radeon Vega,
integrated) with **llama.cpp's official Linux Vulkan build b13171** (its archive checked
against the SHA-256 GitHub publishes; it loaded Qwen4 in 16 s: spec 0025, phase 5's first
data point). Checkers: all five agents.

| | 10 December, 2 writers | 12 December, 3 writers |
|---|---|---|
| Solved (visible and hidden tests, two checkers agreeing) | 385 (77.0 %) | **398 (79.6 %)** |
| Writing all 500 | 2,348 s | **2,705 s** |
| Tasks written | MacBook 263, King 237 | MacBook 309 (median 5.6 s), King 180 (7.0 s), ThinkPad 11 (60.9 s) |
| Rounds used (1 / 2 / 3 / 4) | 384 / 40 / 5 / 71 | 394 / 43 / 9 / 54 |
| Checks, disagreements | 553, 0 | 654, 0 |

The third writer made the job **slower**: the ThinkPad's integrated GPU wrote a task in a
minute against the others' six or seven seconds, and the job waited for its last ones —
stragglers, which the roadmap's "duplicate slow units when a job is nearly done" is for;
measured here. The solved share differs from 10 December's by the model's own variation
between GPUs (each writes slightly different code), not by a change of method.

## Agent harnesses through Рояк (spec 0027), 13 December 2026

Local coordinator on the MacBook (debug build), one private network, one simulated device
holding the model (`sim-worker --model`, an echo stand-in, so this measures Рояк's own
overhead, not a model).

- **Hermes Agent v0.23.1** ran a full round through `/v1`: it listed the model, sent its
  request with 20 tools, received a tool call, ran the tool, sent the result and printed
  the final answer (exit 0). Two chat jobs, 2 and 4 messages.
- **Overhead per request**, 20 requests each, the same device:

  | | median | p90 | max |
  |---|---|---|---|
  | idle devices ask again every 2 s | 1.585 s | 2.042 s | 2.053 s |
  | idle devices wait for new work | 0.136 s | 0.151 s | 1.632 s |

  A harness takes many turns per task, so the wait was paid on every one of them.

**With the real model** (later the same day): King's agent (RTX 4060, Qwen4 35B-A3B
IQ2_XXS, `--context 65536`, experts on the CPU, 6.3 GB of GPU memory) in the private
network, the coordinator on the MacBook. A plain question: 64 tokens in 1.7 s
(42 tokens/s). **Hermes Agent** (`--reasoning low`) was asked to write `primes.py` with
`is_prime` and `primes_below`, unittest tests including the edge cases, run them and fix
until they pass. It finished in **68 s** with 17 tests passing (run again independently:
OK), in three requests:

| Turn | Messages | Time | Prompt tokens | Output tokens |
|---|---|---|---|---|
| write both files | 2 | 52.1 s | 12,414 | 1,143 |
| run the tests | 5 | 4.9 s | 13,799 | 77 |
| final report | 7 | 7.8 s | 14,212 | 268 |

The first turn reads Hermes's 12k-token instructions and tools once; later turns reuse
llama-server's cache. Found on the way and fixed: Hermes's default `reasoning_effort`
"medium" is refused by Qwen4's template, which Рояк used to treat as a device failure
(eight retries, then a failed job) — the refusal now goes back to the harness at once.

## Stragglers (spec 0029), 13 December 2026

Local coordinator on the MacBook (debug build), a fresh database per run, π job of 24
units; one simulated device that takes 60 s per unit (like the ThinkPad's 60.9 s median
write against the MacBook's 5.6 s in MBPP) holds a unit before two fast devices join.

| | job time | backup copies |
|---|---|---|
| without backups | 60.1 s | — |
| with backups | 11.5 s | 1 |

The backup comes once the unit has been out `straggler_after` (10 s) and three times the
job's median unit time; the fast device that takes it decides the unit.

**The slow copy called off (18 December 2026).** The same setup with the release build
and `cancel` (spec 0029): π job of 24 units, one device taking 60 s per unit holds one,
two devices taking 0.4 s per unit join a second later.

| | |
|---|---|
| backup copy given out | 10.4 s after the slow device took its unit |
| slow device told to stop | 0.4 s later, when the backup decided the unit |
| job time | 10.9 s |
| leases | 24 completed, 1 released as `cancelled` |

Before, the slow device stayed on its copy until the 60 s were up; now it is free about
50 s sooner and takes new work.

Cost of looking for copies to stop after each decided unit, the release build before and
after on the MacBook (on battery, PostgreSQL in Docker), 100 simulated devices, 4 units in
flight each, π units of 2¹⁶ samples, 25 s per run, alternating:

| Round | before (results/s) | after (results/s) |
|---|---|---|
| 1 | 34 | 109 |
| 2 | 94 | 137 |
| 3 | 129 | 142 |
| 4 | 115 | 136 |

No loss; the spread between rounds is this laptop (on battery the numbers are far below
the dev PC's in [Coordinator capacity](#coordinator-capacity-load-test-spec-0006)), so
the table compares the two builds and nothing else.

### Two harnesses on two computers at once (13 December 2026)

King (RTX 4060, experts on the CPU) and the ThinkPad (Ryzen 7 7730U; the model wholly on
its integrated Radeon, whose memory is the laptop's RAM) in one private network, both
with `--context 65536`; the coordinator on the MacBook. On the ThinkPad, llama.cpp's own
benchmark (2,048-token prompt, 64 tokens generated) chose the setup:

| ThinkPad setup | prompt, tokens/s | generation, tokens/s |
|---|---|---|
| all on the integrated GPU | 107.8 | 11.6 |
| CPU only | 92.9 | 8.7 |
| integrated GPU, experts on the CPU | 104.3 | 7.1 |

Two Hermes Agent sessions started at the same second with different tasks (primes;
word frequencies with ties). Рояк sent them to **two computers**, and **every turn stayed
on its conversation's computer** (spec 0027, "Which device answers"):

| Session | Computer | Requests | Turn times | Total | Tests (run again independently) |
|---|---|---|---|---|---|
| primes | King | 5 | 48.7, 3.2, 17.5, 5.9, 9.7 s | 92 s | 9 pass |
| word frequencies | ThinkPad | 3 | 247.0, 12.5, 28.7 s | 294 s | 6 pass |

The first turn reads Hermes's 12,400-token instructions (the ThinkPad: 149 s at 84
tokens/s); the later turns, on the computer that already holds them, take seconds. Had a
later turn gone to the other computer, it would have read them all again.

## The harness's tests through MCP (spec 0027, layer 2), 19 December 2026

MacBook, local coordinator (release build), a private network with two `swarm-agent`s
(release, CPU, the Python sandbox), each in its own state folder.

- **Hermes Agent** (v0.23.1) as the MCP client: `hermes mcp test swarm` connected in 1.6 s
  and found `run_tests`. With a stand-in model (`sim-worker --model`, which calls the first
  tool it is offered), Hermes sent its chat through Рояк, called `mcp__swarm__run_tests`
  through Рояк's MCP server, and passed the tool's answer back to the model: a full round.
  Hermes normally offers MCP tools through its own search tool; for the stand-in that was
  turned off. A round with the real model, which picks real arguments, waits for King.
- **`run_tests` on the two agents**, four versions of `fib` against two tests, three calls:

| Call | Time | Solved | Checked by |
|---|---|---|---|
| 1 | 3.33 s | 1 of 4 | 2 |
| 2 | 1.46 s | 1 of 4 | 2 |
| 3 | 1.67 s | 1 of 4 | 2 |

The iterative version passes; the recursive one runs out of time on `fib(90)`; the
off-by-one and the floating-point versions fail, each with its assertion's line. The first
call includes the agents compiling the runtime's code.

## The coding agent in the app on the real model (spec 0032), 14 December 2026

The desktop app (`Рояк.app` 0.1.1 on the MacBook), signed in to a private network whose
devices were King and the ThinkPad, both holding Qwen4 35B A3B (UD-IQ2_XXS) with
`--context 65536`; the coordinator on the MacBook. An empty project folder, mode
„Редакции“ (files written without asking, commands only after „Разреши“). The request,
in Bulgarian: a module `primes.py` with `is_prime(n)` and `primes_up_to(n)`, tests with
`unittest` in `test_primes.py`, run them and fix what fails.

| Turn | What the model did | Model time | Generation |
|---|---|---|---|
| 1 | listed the folder (empty) | 14.0 s | 31.3 tokens/s |
| 2 | wrote `primes.py` and `test_primes.py` | 25.0 s | 32.2 tokens/s |
| 3 | ran `python3 -m unittest -v` (after „Разреши“): 8 tests, all pass | 4.8 s | 32.1 tokens/s |
| 4 | a summary in Bulgarian | 7.4 s | 31.3 tokens/s |

**51.2 s of model time** for a working module and 8 passing tests; the four tools ran in
0.4 s together. Every turn went to King (the conversation stays on its device). The tests,
run again independently afterwards: 8 pass. The app's own system prompt is short, so the
first turn took 14 s, not the 49 s of Hermes's 12,400-token instructions.

## Answers that stream (spec 0033), 14 December 2026

King (the new agent, streaming from llama-server) in the private network, the coordinator
on the MacBook; one request with `stream: true` and `reasoning_effort: low`: „Обясни в
около 120 думи какво е доброволно разпределено изчисление.“

| | Time from the request |
|---|---|
| first piece of the model's thinking | 2.3 s |
| first word of the answer | 14.4 s |
| the whole answer (115 words) | 22.2 s |

397 pieces of thinking and 258 of the answer arrived as the model wrote them, at 33 tokens/s;
before, the first thing a caller saw came at 22.2 s. The same request through a coordinator
of the earlier version (no `partials` in `welcome`) came back whole at 22.6 s: old and new
still work together. In the app, the agent's answer now appears word by word.

## The coordinator's memory under load (15 December 2026)

The twelve-hour run (12 December) saw the coordinator grow by about 5 MB an hour. In the
code, one list only grew: the decided units per network for the join page's rate, a new
entry four times a second, trimmed only when someone watched that network's join page.
Now it is trimmed whenever it grows (`the_rate_window_keeps_only_its_window`).

Measured on the server (Ubuntu 24.04, glibc 2.39; each coordinator in the production
image, Debian trixie), apart from production: three coordinators, each with its own
database, under the same load for an hour: 20 devices that stay, 2 × 30 that leave every
45 s and come back as new ones, a π job of 120 units every 3 s. Each decided about 143,600
units and 1,197 jobs. Resident memory:

| | minute 15 | minute 30 | minute 45 | minute 60 |
|---|---|---|---|---|
| the code before | 42.1 MB | 45.1 MB | 48.6 MB | 48.9 MB (peak 50.1) |
| the list trimmed | 43.0 MB | 43.4 MB | 43.9 MB | 43.7 MB |
| trimmed, and `MALLOC_ARENA_MAX=2` | 36.8 MB | 36.0 MB | 36.2 MB | 36.3 MB |

The list was the leak: with it trimmed, the coordinator stays flat. glibc's allocator keeps
a pool of memory per busy thread and holds what it frees; two pools keep the coordinator
7.4 MB (17 %) smaller, still flat, at the same work. Production now sets
`MALLOC_ARENA_MAX=2` (`deploy/compose.server.yaml`).

## Self-healing (spec 0034), 15 December 2026

A real agent (MacBook Pro, Apple M1 Max, debug build) in a private network of the local
coordinator, with a device holding a stand-in model (`sim-worker --model`, which answers
the diagnosis prompt with the first allowed action), checks every 5 s:

| Fault, made how | Found | Action, chosen by | Healed | Time |
|---|---|---|---|---|
| graphics card: 3 units made to fail (`SWARM_CHAOS_GPU_FAILS=3`) | at the next check | `gpu_off`, rule | yes; the 3 units were computed again on the processor at once | under 1 s |
| Python runtime: `python.wasm` cut to its first 4 KB | 5 s after start | `python_refetch`, rule (deleted, fetched from the coordinator, hash checked, loaded) | yes | 11 s |
| disk: the threshold set above the free space (`--heal-min-free-mib`) | 5 s after start | `free_space`, rule; not enough, so another device's model was asked | no, as it should be; the advice and its explanation recorded | under 1 s for the advice |

The last run first lost its question: the agent reconnected at that moment (its Python
sandbox had become ready) and the answer had nowhere to go. It now waits for the new
connection and asks again.

The coordinator's side is tested with PostgreSQL
(`devices_diagnose_each_other_and_the_network_sees_its_health`): no device with a model
gives an answer that says so; a device with a model answers another's report and the
action comes back checked against the fault's list; three devices' incidents within an
hour show as one pattern; the summary is written by a device's model. A simulated lab of
eight devices with faults (`sim-worker --fault gpu|python|disk [--fault-ask]`) is shown in
the console's **Здраве**.

### With the real model, King and the ThinkPad (same day)

Qwen4 35B A3B (UD-IQ2_XXS) through llama.cpp, the coordinator on the MacBook, both PCs
over SSH tunnels, checks every 10 s:

| Fault, made how | What happened | Time |
|---|---|---|
| King (RTX 4060, 8 GB): `--context 262144`, far beyond the graphics memory | a request made llama-server fail while loading; the rule read the out-of-memory error and lowered the context 262,144 → 131,072 → 65,536 tokens a slot; the model loaded; the next request was answered ("Здравей", 37.5 tokens/s) | 3 s from the fault to healed |
| ThinkPad: `--llama-server` pointing at a file that does not exist | no rule fixes a missing program; the report went to King's model through the coordinator, which named the cause ("the llama-server binary is missing from the expected path"). It first picked `free_space`, harmless but useless; with the instruction to choose `none` when no action can remove the cause, it chose `none` and wrote the owner what to do. The incident stays *not healed*, as it should | 5.2–5.6 s for the advice |

Both requests sent while the ThinkPad was broken were answered, by King. The path in the
report reached the model as `/home/~/…`: the user's name was removed. The model's Bulgarian
had two slips ("изтеклите", "да уверите се"): a 2-bit model's explanation is a draft for a
person, which is why the console, the app and the status page mark it as the model's.

## Agents on the real model (specs 0027 and 0035), 26 December 2026

Qwen4 35B A3B (UD-IQ2_XXS) on King (RTX 4060) and the ThinkPad, the coordinator on the
MacBook, both PCs over SSH tunnels; the MacBook's agent checks code but holds no model.
King fetched the pinned llama-server by itself. King writes 21–30 tokens/s, the ThinkPad
6.8–7.7.

- **Hermes Agent** was asked for `roman(n)` in two versions, to have both run with
  `run_tests`, and to save the one that passes. It did: both versions passed 4 of 4 tests,
  each checked by two computers, and the saved file is right. 753 s; an attempt before it
  ran into its 560 s limit. **Again with the two fixes below: 140 s**, two versions 5 of 5
  on two computers each, every answer of the conversation from King (first turn 12,458
  prompt tokens read in 47 s with the answer; later turns reuse 12,500–15,900 of them).
- Two placement faults made it slow, both fixed the same day: a device never measured came
  *last* among equals, so King got nothing while the ThinkPad answered; and of several
  earlier turns of equal length the *oldest* chose the device, not the newest.
- **A team run** (spec 0035): four parts planned, three written on King and one on the
  ThinkPad, each checked by two of the three computers, the goal's tests 3 of 3, no repair:
  217 s. One part passed 4 of 5 of its own checks and a rewrite was no better; the whole
  passed all the same.

## Speech to text (spec 0036)

26 December 2026. 40 Bulgarian recordings of the FLEURS test set (CC BY 4.0), people
reading sentences: 432 s, 928 words. Word error rate: words substituted, left out or added,
over the words of the reference, without punctuation and case. WebGPU through the console's
own runner.

| Model | Words wrong |
|---|---|
| whisper-base | 62.5 % |
| whisper-small | 35.8 % |
| whisper-large-v3-turbo, 16-bit encoder | 10.6 % |
| **whisper-large-v3-turbo, 4-bit weights, 32-bit encoder** (in the catalog) | **11.1 %** |

**The same answer on different cards?** Each recording on three engines, compared token by
token with Chrome on the M1 Max:

| | WebKit, M1 Max | Chromium, King (RTX 4060) |
|---|---|---|
| 16-bit encoder | 34 of 40 identical, the rest near-ties | 26 of 40 identical, **2 outside the near-tie rule** (one an overflow, „!!!!…“) |
| 32-bit encoder | 38 of 40 identical, the rest near-ties | 36 of 40 identical, the rest near-ties |

With the 32-bit encoder the margins where answers part are at most 0.094, against the
rule's 0.5. One recording (10.8 s on average) takes 2.1 s on Chrome, 2.6 s on WebKit and
1.7 s on King. The ThinkPad's browser did not start under remote control, so AMD is not
measured.

**The whole path.** The 40 recordings joined into one of 7 min 29 s, given to the console
as a file, two computers asked for each piece (MacBook and King, both loading the 619 MB
model first): cut into 19 pieces, uploaded in 0.5 s, done in 106 s. All 38 answers agreed;
4.2 s a piece on the MacBook, 2.9 s on King. 10.5 % of the words wrong, so cutting in the
pauses and the 8-bit sound cost nothing measurable. The sound was deleted from the server
within a minute of the end.

**The first job on a new computer** (28 December 2026, King: RTX 4060, Chromium 159, the example
recording, the server on the same machine, one run each). From the press of the button to the
finished text: 8.1 s in a browser that has never had the model, of which the 621 MB take about one
second and preparing the model about four; 6.1 s when the browser already keeps it. The 133 s seen
the same day were with the site reached over the home network from another computer: nearly all of
it was the download. The page now says how much of the model has come.

## Names and terms (spec 0060)

27 December 2026, MacBook Pro M1 Max, Chrome (WebGPU), the console's own runner. The same 40
recordings and 928 words as above, whisper-large-v3-turbo of the catalog, the sound as 8-bit
μ-law. "Names right": of 21 places where the reference has a name or term of the list, how many
the transcript spells the same.

| Given to the model | Words wrong | Names right | One recording |
|---|---|---|---|
| nothing | 11.1 % | 13 of 21 | 2.7 s |
| **a list of names and terms said in the recordings** | **10.1 %** | **19 of 21** | 2.6 s |
| a list of names nobody says | 11.6 % | 12 of 21 | 2.6 s |

The list was written from the references, as a teacher knows what their lesson was about. It
was one list for all 40 recordings. No recording became nonsense because of a list.

## A language model that answers Bulgarian (spec 0017), 26 December 2026

Apertus 1.5B Instruct, 20 Bulgarian prompts, at most 64 tokens each, through the console's
own runner. Identical answers against Chrome on the M1 Max:

| Build | Chrome, M1 Max | WebKit, M1 Max | King (RTX 4060) |
|---|---|---|---|
| 16-bit (`q4f16`, 1.24 GB) | 10.4 tokens/s | 11 of 20, **2 outside the near-tie rule** | refused: fails the known-answer check |
| **32-bit (`q4`, 1.85 GB)** (in the catalog) | 39.0 tokens/s | 20 of 20, 30.4 tokens/s | 20 of 20, 66.3 tokens/s |

The first unit, which loads the model, takes 8 s on the MacBook and 38 s on King over the
SSH tunnel.

## Private data sealed in the database (spec 0054), 27 December 2026

One π job of 6 000 units of 2¹⁶ samples on a private network, 100 simulated workers with 4 units
in flight each, the production settings (two agreeing results until a device is trusted, units with
known answers; about 7 500 results in all), release build, coordinator, PostgreSQL (Docker) and
workers all on the MacBook (M1 Max, other programs open). The key is the only
difference; in three pairs of runs the open one went first, in three the sealed one.

| Database | Results/s in the six runs | Median |
|---|---|---|
| open | 397, 427, 436, 468, 469, 510 | 452 |
| sealed | 365, 401, 507, 554, 566, 580 | 531 |

The runs differ from each other more than the two ways do, so this shows no cost that can be
measured here, not that sealing is faster. In every sealed run all 6 000 stored results were sealed.

## Can the browser's language model do the ready tasks? (spec 0043), 27 December 2026

Apertus 1.5B Instruct (`q4`) in headless Chromium on the M1 Max, with the console's own
instructions; every answer was compared with its text by reading. Few texts, so this shows what
kind of mistakes it makes, not how often.

| Task | Texts | Result |
|---|---|---|
| Summary, Bulgarian | 2 of about 700 characters | one invented (a "10th grade", "safer menu"), one copied most of the text |
| The same, asked for two short sentences | 2 | one copied the text, one repeated one sentence to the end |
| Summary, English, the same texts | 2 | the facts right, but longer than asked |
| Translation from English to Bulgarian | 4 short ones | all understandable, all with mistakes: "gym" became „гимназията“, "the eighth grades" „осемте класове“, "cucumbers" „цукърни“ |
| Correction of Bulgarian | 3 with common mistakes | none of the mistakes corrected |

So in Bulgarian the model is good for trying the task, not for relying on it. The page says so,
and the guide has no video of it. The larger model is measured in the next section.

## The ready goals for a coding team on the real model (spec 0066), 27 December 2026

Qwen4 35B (IQ2_XXS) wrote on one ThinkPad with integrated graphics, about 11 tokens a second; two
agents on the MacBook ran the tests. Once each; a team with a graphics card would be quicker.

| Goal | Tests passed | Parts | Time | Work of the writer | Repair of the joined module |
|---|---|---|---|---|---|
| Grades | 3 of 3 | 3 | 139 s | 155 s | none |
| Cipher | 4 of 4 | 4 | 344 s | 389 s | none |
| Calendar, as first worded | stopped after 11 minutes | 3 | – | – | – |
| Calendar, as it is now | 4 of 4 | 3 | 576 s | 568 s | none |

The first calendar failed on `weekday`: twice the model chose a reference day and got the shift
from it wrong. The goal now says which day the count starts from (1 January of year 1 is a
Monday), and one more round of writing was enough.

## Texts in Bulgarian: the browser's model and the larger one (spec 0067), 27 December 2026

18 texts written for this (`scripts/text-quality/set.json`), with the page's own instructions,
each once. What must be in an answer was written down before any model saw the texts.
`node scripts/text-quality/measure.mjs count` gives the numbers from the kept answers. Small:
Apertus 1.5B (`q4`) in headless Chrome on the M1 Max, 84 s in all. Large: Qwen4 35B
(IQ2_XXS) on the ThinkPad's integrated graphics, 185 s in all.

| Task | Texts | Small | Large |
|---|---|---|---|
| Summary: facts kept | 4 | 15 of 16 | 16 of 16 |
| Summary: runs of four words copied | | **86 %** | 31 % |
| Summary: length of the text's | | 95 % | 93 % |
| Simpler wording: facts kept, copied | 3 | 11 of 11, 59 % | 11 of 11, 14 % |
| Three test questions with answers | 3 | none usable | 9 of 9 questions answered from the text |
| Translation: facts kept | 4 | 14 of 20 | 19 of 20 |
| Correction: mistakes left or added, of 16 | 4 | 8 | 5 |

Read by us, not by a language teacher:

- **Small:** a summary is the text again, two of three simpler wordings too, and there is no
  question among the test questions. So the page no longer offers it these three tasks. It
  corrects about half of the mistakes, and its translations are wrong in places („Гимназията“ for
  the gym, „15:30“ for half past eight).
- **Large:** summaries and simpler wordings are right, but the summaries of these short texts are
  hardly shorter than the texts. In translation two of four have a wrong word that changes the
  meaning („син асансьор“ for a blue jacket), and one comes with the model's own hesitation
  before it. It left „Незнам“ and „влязахме“ uncorrected.
- Four texts a task show what kind of mistakes a model makes, not how often.

## Images on three graphics cards (spec 0028)

26 December 2026. FLUX.2 Klein 4B (Q4_0) with Qwen3 4B (Q4_K_M) as its text encoder,
sd-server `master-1263-a4c03b6`, 512×512, 4 steps, 12 prompts. Difference: the
coordinator's, the mean over 64×64 grey copies, 0 to 1.

| Two pictures of | Pairs | Least | Median | Largest |
|---|---|---|---|---|
| the same unit, King and the MacBook | 12 | 0.006 | 0.020 | 0.041 |
| the same unit, all three pairs of cards | 36 | 0.004 | 0.026 | **0.109** |
| the same prompt, another seed | 12 | **0.024** | 0.194 | 0.431 |
| the same prompt and seed, 3 steps | 12 | **0.005** | 0.047 | 0.079 |
| the same prompt and seed, 2 steps | 12 | 0.010 | 0.086 | 0.193 |
| two prompts | 66 | 0.177 | 0.378 | 0.750 |

With sd-server's per-card choices fixed and 32-bit arithmetic on Vulkan, 4 prompts, 8
pairs: at most 0.039.

A picture takes 2.2 s on King, 10.2 s on the MacBook and 41 s on the ThinkPad; with the
fixed choices 12 s on the MacBook and 68 s on the ThinkPad (browser tests ran on the
MacBook meanwhile).

## The ready experiments against what is known (spec 0063)

27 December 2026. The module the site carries, in Node on the MacBook, each result against the
exact answer.

| Experiment | Against | Runs | Largest difference |
|---|---|---|---|
| Pendulum's period, let go from 5° to 175° | the elliptic integral | 35 | 0.0002 % |
| Magnet's magnetisation, temperature 1 to 2.1 | Onsager's solution for an endless magnet | 12 | 0.003 |
| The same at 2.2, just under the change at 2.27 | the same | 1 | 0.011 (the square of 40 is not endless) |
| Epidemic's final size, 100 000 people, 1.5 to 5 infected by each | its equation | 4 | 0.14 points of % |
| Diffusion of balls of 100 to 2 000 nm, 100 000 balls | Stokes and Einstein | 4 | 0.2 % |
| Saving without a swing, 10 to 40 years | the sum of the series | 3 | 0.00005 % |

The longest run the limits allow takes 3.1 s there (a magnet of 200 × 200, 5 000 rounds); a row of
the tables the page begins with, under 0.2 s.

## The ready protein search (spec 0064), 27 December 2026

The prepared sets, from UniProt release 2026_04 (CC BY 4.0): 20,429 human proteins, 11,417,710 letters, 7.1 MB
compressed; 231 proteins of animals, 30,833 letters, 9.5 kB compressed.

- **One processor thread** of an Apple M1 Max, WebAssembly (Node), human haemoglobin beta (147 letters) against
  every human protein: **5.6 s** (three runs, 5.58–5.61), 1.68·10⁹ cells. The swarm splits it in 9 parts.
- **The answers**, checked by the site's tests with the same kernel: the changed blood protein is haemoglobin beta,
  146 of 147 letters the same; the sperm whale's myoglobin is nearest to the pygmy sperm whale's, then other whales
  and dolphins; human haemoglobin beta's first four are the human, the chimpanzee, the bonobo and the gorilla.

Not measured: the time on a phone, and in a classroom.

## Pages on a mid-range phone (spec 0068, 2026-12-28)

Chromium on a MacBook M1 Max with its processor slowed four times, 9 Mbit/s and 85 ms, first
visit, the finished site behind `pnpm preview` with a local coordinator. *Usable* is when the
largest content is shown and the page is no longer busy; *weight* is scripts, styles and fonts,
compressed. The laptop stands for a phone; no phone was measured.

| Page | Usable | Weight before | Weight now |
|---|---|---|---|
| Home | 1.1 s | 436 KB | 307 KB |
| Worker | 0.9 s | 238 KB | 208 KB |
| Guide | 0.5 s | 248 KB | 211 KB |
| Dashboard | 1.2 s | 220 KB | 189 KB |
| Sign-in | 1.3 s | 223 KB | 193 KB |
| Check it yourself | 0.8 s | 234 KB | 196 KB |
| Console | 1.0 s | 219 KB | 188 KB |
| A network | 1.3 s | 239 KB | 209 KB |
| Its texts | 1.3 s | 241 KB | 210 KB |
| Its jobs | 1.4 s | 293 KB | 225 KB |
| Its schools | 1.3 s | 240 KB | 210 KB |
| Its devices | 1.3 s | 228 KB | 197 KB |

On a slow connection (1.6 Mbit/s, 150 ms), measured before the change, the pages showed their
content after 0.8 to 2.8 s.

## Four failures in the middle of a job (spec 0069, 2026-12-28)

`scripts/fault-drill.py` on a MacBook M1 Max: 1,000 simulated devices, a π job of 10,000 parts,
two results a part, its own PostgreSQL. Undisturbed the job took 36 s.

| Failure, at a quarter of the job | The answer | The job took | Work went on after it was mended |
|---|---|---|---|
| Coordinator killed, 5 s away | the same | 33 s | 1.5 s |
| Database killed, back by itself in 5 s | the same | 35 s | 1.6 s |
| Every device's network silent for 45 s | the same | 73 s | 3.6 s |
| Database's disk full for 15 s | the same | 52 s | 1.6 s |

No part was lost, no honest device banned, and all 1,000 devices were back before each job ended.

## The demo without internet (spec 0070, 2026-12-28)

`just offline-demo` against `just stack` on a MacBook M1 Max, two rounds in a row: a presenter's
browser and three devices (headless Chromium), none able to look up another machine's address; a
960×540 picture of 8 passes. During it a device was switched off from the panel, then the
coordinator, the database and the proxy were killed one after the other. **Both rounds passed, in
57 and 59 s.** The work went on 1.4 to 1.9 s after each of the three was killed, the live view was never
reloaded, and no page asked another machine for anything. The Wi-Fi itself was not switched off: the
browsers were denied every other address, and the server parts have no way out by design.

## The new home line (2026-12-31)

The server moved to a fibre line (1000 / 700 Mbit/s by contract, router still a MikroTik wAP ac). The
old line cut a visitor off after a few dozen new connections; the same checks were repeated from
GitHub's runners.

| What | Old line | New line |
|---|---|---|
| Speed test, down | 21.9 MB/s (2026-10-30, one stream) | 92 MB/s with one stream, 111 with six (server) |
| Speed test, up | 4.5 MB/s (2026-10-30, one stream) | 38 to 39 MB/s with one stream, 76 to 77 with 8 and 16 (server) |
| A new connection per request for 70 s | 0 of 3 visitors got through, cut off after 17 to 49 connections (2026-12-29) | 6 of 6 got through, 55 to 64 connections each |
| 30 connections at once, 600 in all | not measured | 0 lost, median 0.50 s, worst 2.65 s |
| 100 connections at once, 500 in all | not measured | 0 lost, median 0.58 s, worst 1.06 s |
| A visitor downloads a 193 MB model file, 6 times | not measured; at most 4.8 MB/s, the line's upload | 14.8 to 17.8 MB/s |
| Eight such downloads at once, 3 rounds | the same limit for all together | 46.9, 58.5 and 60.3 MB/s in all, for 25 s |
| Live check from GitHub | 1 of 4 runs passed (2026-12-29) | 34 checks, 0 failed (one run) |

The old and the new speed tests are the same service; the new one also used several streams.

## The coordinator's memory per device (2027-01-01)

During the long test of that day (below), with 1,000 simulated devices, the coordinator held
600–990 MB and was climbing. Every WebSocket had the library's default read buffer, 128 KiB, filled whole
and kept for as long as the connection lasted, while most messages are under a kilobyte. A
connection now reads 8 KiB at once; a larger message still gets the room it needs
(`large_messages_arrive_whole`, 3 MB).

Four coordinators side by side on King, release builds, a database each, apart from the test's:
600 devices that stay and 30 that leave every 30 s and come back as new ones; a job every 20 s
in turn (π, a render, a sweep, a timetable), the same 18 jobs for each. Resident and swapped
memory:

| | minute 1 | minute 2 | minute 4 | end (5:50) |
|---|---|---|---|---|
| before, glibc's default pools | 182 MB | 234 MB | 262 MB | 280 MB |
| before, two pools (as in production) | 151 MB | 147 MB | 188 MB | 149 MB |
| 8 KiB, glibc's default pools | 54 MB | 83 MB | 105 MB | 124 MB |
| **8 KiB, two pools** | 53 MB | 63 MB | 67 MB | **68 MB** |

Six minutes show the size, not whether anything grows over hours. So the two with two pools ran
again for 4 h 57 min, 600 devices that stay and 30 that leave every 30 s, limited to a share of the
processor:

| | 6 min | 30 min | 1 h | 2 h | 3 h | 4 h | end |
|---|---|---|---|---|---|---|---|
| before | 221 MB | 227 MB | 225 MB | 225 MB | 224 MB | 226 MB | 225 MB |
| **8 KiB** | 93 MB | 124 MB | 145 MB | 157 MB | 158 MB | 159 MB | **160 MB** |

The new one does climb, more than twofold from its first minutes, and is level after about two hours,
30 % below the old one. The 68 MB above is therefore not what it holds in the long run.

## Every kind of work for eight and a half hours (spec 0026, 2027-01-01)

Planned for twelve hours, **ended after 8 h 30 min**: measured from 09:42 to 18:04 local time. King ran
the coordinator (release build of `7bd35ca`), its database, 1,000 simulated devices of which 100 come
and go, 8 cheaters, and its own agent with Qwen4. Beside the public network a private one, as a
school's, did sixteen kinds of work and used the desktop app's own code for sign-in, chat and the
coding agent.

| Device | What it ran |
|---|---|
| King, i5-14600KF + RTX 4060 | all of the above; one browser window on the card |
| ThinkPad, Ryzen 7 7730U, Radeon Vega | agent, Qwen4 on the processor (on half its cores from 10:42); one browser window on the card |
| Home server | agent, processor, half power, beside the live site |
| MacBook, M1 Max, from 10:06 | agent, Qwen4 from 10:27; one Chrome window |
| Office PC, i3-4170 (2014), Windows 11, from 12:12 | agent 0.1.2, processor, from another network |

**Work.** 2,577 jobs done, **none failed**, 2 unfinished when it was ended (below); 46,081 units from
3,823 device identities. Of the 255 timed public jobs and the 1,705 pieces of work in the school, **no
answer was wrong**. Median times in the school: speech 25 s, code 56 s, a team of agents 50 s, a chat
answer 2 s, a sequence search 10 s, the rest under 5 s. The app's work was right 93 times of 94: once the
model said that a tool it had been given did not exist.

| Criterion | Result |
|---|---|
| Twelve hours | **Fail**: ended after 8 h 30 min |
| Every job done, known answers right | **Pass** for all that ran to the end |
| Cheaters banned, nobody else | **Pass**: all 8; 76,874 honeypot checks answered right, 16 wrong |
| No overdue lease, no unit waiting 30 min | **Pass** |
| Coordinator's memory after the first hour | **Fail, about +70 %**: 612 MB after an hour, 1,013 MB at 13:40, 1,050 MB at the end. The script had said −7.6 %: it counted only resident memory, and King had swapped the rest out |
| Agents' memory after the first hour | no growth seen: King −12 %, ThinkPad −7 %, server +1 %, MacBook +1 %, resident memory only; office PC 116–120 MB |
| Job time, last hour against the second (p95) | **Pass**: 5.3 s against 4.9 s |
| Database bytes per unit | **Pass**: 36.3 KB against 36.2 KB |

Hottest sensors: King's processor 89 °C and card 58 °C, the ThinkPad's processor 101 °C and graphics
90 °C, the server's processor 55 °C.

**Why it ended early.** At 18:02:58 a game was started on King. Its card was then nearly full, and 43 s
later its graphics driver stopped answering (it fits a fault reported against NVIDIA's 620
series when the card's memory runs out). Nothing that used the card could go on or be stopped, and King had to be restarted.
The coordinator, the database and the other computers kept working; jobs were done until the test was
ended.

**What it showed, and what was fixed.**

- The model's server on King hung while loading. The agent waited ten minutes for it, kept a chat answer
  all that time and did not notice that anything was wrong. An agent now waits four minutes at most,
  stops waiting as soon as the work is called off, gives the work to another computer, and when the
  server cannot even be stopped says so and gives all work for the model back at once. Pictures too,
  but for the saying so.
- The other unfinished job waited for a second device to check one of its parts; the only other one with
  a graphics card was King. That is as meant (spec 0018): the console says so, and the owner may take the
  result without the check.
- The script lost its readings with the driver, since it waited for `nvidia-smi`. It now counts swapped
  memory, gives each reading a time limit, and does not pass a run that was stopped early.

**What disturbed it.** From 13:04 to 13:08 a side test without a processor limit overloaded King; one code
job took 167 s and nothing failed. The coordinator ran with glibc's default pools, not the two it has in
production, and without the smaller read buffer above. The memory
check was repeated with both that evening (next section).

## The coordinator's memory with every kind of work (2027-01-01, evening)

The run above failed its memory check with the old read buffer and glibc's default pools. This one
repeats the work with both as they are now: 8 KiB, and two pools as in production. It ran on the home
server (Xeon E5-1620, 8 threads, 32 GB) beside the live site, 3 h 24 min, 18:59 to 22:24 local time:
1,000 simulated devices of which 100 come and go, 8 cheaters, the private network with its sixteen
kinds of work, the server's own agent (processor, half power), and from 19:16 the ThinkPad with Qwen4
on its processor and two browser windows. Resident and swapped memory:

| | 10 min | 27 min | 30 min | 1 h | 1 h 10 | 2 h | 3 h | end |
|---|---|---|---|---|---|---|---|---|
| Coordinator | 391 MB | **425 MB**, its most | 337 MB | 385 MB | 394 MB | 395 MB | 395 MB | **395 MB** |
| Server's agent | 403 MB | 411 MB | 411 MB | 413 MB | 414 MB | 416 MB | 417 MB | 417 MB |
| Units decided | 482 | 1,370 | 1,612 | 4,102 | 4,986 | 9,038 | 13,983 | 16,012 |

From minute 67 to the end, 2 h 16 min, the coordinator's readings stay within 0.2 MB, while the units
decided more than tripled. After the first hour it grew **2.4 %** (limit 10 %), the agent 0.8 %. It is
a different computer with fewer real devices than in the run above, so the two sizes, 395 MB and
1,050 MB, are not a like-for-like comparison, and 3.4 hours are not twelve.

| Criterion | Result |
|---|---|
| Public jobs done, known answers right | **Pass**: 102 of 102 |
| The school's work right | **Fail**: 525 of 527. Both in minute 15, both from setting up the test: a sound file had not been copied to the server, and a chat was asked before the only computer with the model had joined |
| Cheaters banned, nobody else | **Pass**: all 8 |
| No overdue lease, no unit waiting 30 min | **Pass** |
| Job time, last hour against the second (p95) | **Pass**: 47.6 s against 59.0 s |
| Database bytes per unit | **Pass**: 36.8 KB against 37.2 KB |

Processor 73 °C at most, graphics card 72 °C.

**What it also showed: a slow first half hour.** The criteria leave the first hour out. In its first 30
minutes the coordinator waited more than two seconds for one of its 20 database connections 50,827
times, up to 20 s, and the query that looks for late units to hand out a second time was logged as
slow, 1.0–1.7 s, 434 times. The public jobs of that time took 19 s in the median, those after it 2 s
(the same five templates; 15 jobs against 87). After minute 30 there were 349 such waits, all in one
minute, 20:47, and no slow query. Nothing failed through it.

**The cause, and the fix.** A device that finds nothing to do asks for a second copy of a late unit,
every two seconds. For each unit out for over ten seconds that query worked out the job's usual time
again, from 64 finished units. PostgreSQL avoids the repetition by itself once it has statistics on
the tables, which a new database does not have; and it takes many late units at once, so slow devices.
The steps are now in a fixed order: the usual time once per job, then only the units that are due.

One look, with 300 units late but none due (`many_late_units_are_looked_through_cheaply`):

| | New database | With statistics |
|---|---|---|
| before | 13,825 pages, 28 ms | 52 pages, 0.4 ms |
| **after** | **971 pages, 1.0 ms** | 71 pages, 0.7 ms |

Then trials on the home server, each with a new database, 1,000 new devices and a job every 30 s. The
simulated devices really compute, on the same processor as the coordinator, unless said otherwise:

| Two minutes | Waits over 2 s for a connection | The query's time in all |
|---|---|---|
| before, devices on another computer | 0 | 6 s |
| before | 1,782 | 6 s |
| before, devices slowed (the lowest processor priority) | **10,923** | 117 s |
| **after**, devices slowed the same way | **0** | 11 s |

One trial each. The second row shows that the test itself had a part in it: the devices took about 6 of
the server's 8 threads, which real ones do not. The endurance test now prints the number of such
waits. The long run has not been repeated with the fix.
