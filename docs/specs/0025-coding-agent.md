# 0025 — A coding agent on the swarm

Status: in progress (10 December 2026)

## Problem

Spec 0017 runs language models that answer questions: text, checked by two devices
giving the same text. Useful, but small. What people want from a model today is an
**agent**: it writes a program, runs it, reads what went wrong, fixes it, and stops when
the program works. A school, a team or a volunteer network has the machines to do that
for many tasks at once, and a capable open model fits on one strong PC (a 30 B
mixture-of-experts model on an RTX 4060 PC or a 32 GB MacBook). What it lacks is a way
to run such an agent on its own devices **and know the result is right**.

For code, "right" has an objective answer: the tests pass. That is the check this spec
builds on, instead of comparing model output.

## What

A template `code` (version 1). A job is a list of programming tasks in Python, each with
a statement, **visible tests** (the agent may run them) and **hidden tests** (it never
sees them). Each task goes through two kinds of units.

**1. Write (on a device with the model).** One unit per task, for an agent that holds the
job's model. The agent loops, at most `rounds` times (default 6):
1. asks the model, with the task statement and, after the first round, the failing
   tests' output, for a whole `solution.py`;
2. runs the visible tests on it in the sandbox;
3. stops when they all pass, otherwise goes on.

The unit's output: the final `solution.py`, the rounds used, the visible tests' results
as the device saw them, and the transcript's length (not its text: prompts and answers
stay on the device unless the job asks for them).

**2. Check (on two other devices).** When a write unit is accepted, the coordinator adds
a check unit for it: the solution and **all** the tests, hidden ones included. A check
needs only the sandbox, not the model, so any agent can take it, but never the device
that wrote the solution. Its output: each test's pass or fail. Two checks must agree
exactly (spec 0004's quorum; the sandbox is deterministic, see below). A task is solved
when every test passes in the agreed check.

**The coordinator never runs this code** (spec 0012's promise stands): it only compares
results.

**Why this is enough to trust.** A device that claims a pass it did not get is caught by
the check, which reruns everything elsewhere. A device that returns made-up checks
disagrees with the honest one. A model that overfits the visible tests fails the hidden
ones, which only checkers see. Text that "looks right" counts for nothing; only tests do.

**The sandbox.** CPython 3.15 compiled to WebAssembly (WASI preview 1, Brett Cannon's
builds of CPython for WASI, pinned by SHA-256), run by wasmtime inside the agent:
- no network (WASI preview 1 has no sockets) and no file outside one throwaway folder
  per run, holding `solution.py` and the tests; the standard library is mounted read-only;
- memory capped (256 MB), CPU work capped by fuel (20·10⁹ units: 10 to 30 million
  steps of a Python loop, about 1.5 s on an M1 Max; the same work on every machine, so
  a slower one takes longer but stops at the same point), output capped (64 KB);
- deterministic: the clock and the random generator given to the program are fixed, so
  two checkers get the same results. A test that depends on real time or randomness
  fails on both alike.

**The model.** The job names a model from a catalog (as spec 0017's): its GGUF file's
name, size and SHA-256. An agent offers to write only if it has that file (the owner
points it at it: `swarm-agent install --model FILE`, checked against the catalog's hash
once and remembered) and llama.cpp's `llama-server` (pinned release, run by the agent on
this computer's loopback only, on the GPU when it has one). The coordinator gives write
units only to agents that declared the job's model in `hello`. First in the catalog:
Qwen3-Coder-30B-A3B-Instruct (Apache-2.0) at Q4_K_M.

**Tasks.** Each task: `id`, `statement`, `entry` (the function to write), `visible`
(Python test source), `hidden` (Python test source). Tests are plain functions named
`test_*` with `assert`s; a small runner in the sandbox calls each and records pass, fail
(with the assertion's message, cut to 2 KB) or error. At most 500 tasks per job, 64 KB
of tests per task.

**Result.** Per task: solved or not, the rounds used, the tests passed out of all, and
the solution (shown in the console with its test results). Totals: tasks solved, and the
share solved at the first round.

**Console.** A „Програмиране с ИИ“ job form (the model, a file of tasks in JSONL or a
built-in example set), and a result page: each task with its solution and test table.

## Phases

1. **Sandbox** (`crates/sandbox`): the WASI runner with its limits and a test runner;
   deterministic; tested against escapes (files, network, time, memory, fuel).
2. **Check units** end to end: a job of tasks *with given solutions* (no model yet), two
   simulated and real agents checking them, the quorum, the result. This alone is useful
   ("run these tests on the swarm") and tests the whole path without a model. Built as
   its own template, `pytest` (below); phase 3's write units add their checks as its
   units.
3. **Write units**: the agent runs `llama-server` with the owner's model and the loop.
4. **Measure** (done 10 December: 385 of 500 solved, 767 tasks an hour on two writers;
   [measurements](../measurements.md#mbpp-on-four-machines-2026-12-10)): a public task set (MBPP, CC BY 4.0, its 500 test problems; hidden tests
   are MBPP's own, the visible ones the first assert of each) on King's RTX 4060 and the
   MacBook, solved share and tasks per hour, in `docs/measurements.md`.

## Check units: the `pytest` template (phase 2)

- **Params:** `{"tasks": [{"id", "solution", "tests"}]}`, at most 500 tasks, 64 KB per
  source. One unit per task, carrying it whole. **Output:** each test's name, outcome
  (`pass`, `fail`, `error`, `not_run`) and message, and how the run ended (`exited`,
  `out_of_time`, `out_of_memory`, `trapped`). Two outputs agree only if equal.
  **Result:** per task the tests passed out of all, solved (all passed, the run
  ended normally) and the outcomes; the number solved.
- **Pin:** `templates/pytest/runtime.json`: CPython's build and its SHA-256, the
  runner's SHA-256 (`templates/pytest/runner.py`) and the limits. The template's hash is
  this file's, so an agent with another runtime or other limits refuses the units.
- **Who gets the units.** A device says what else it can run in `hello`:
  `capabilities: ["python"]` once its sandbox is ready. A template may need one
  (`needs`, stored with the job); a unit that needs it goes only to devices that have
  it, honeypots included. Running others' code is consent, as for a network's programs
  (spec 0012): on the public network only devices that accept community work
  (`--no-community` refuses both). `--no-python` turns the sandbox off.
- **The runtime on the agent.** Fetched once into the state folder from the
  coordinator (`/runtimes/<zip>`, `SWARM_RUNTIMES`), else from the pinned release,
  checked against the pinned SHA-256 and unpacked without leaving its folder; compiled
  code cached there. The agent loads it in the background and reconnects to offer
  Python when it is ready.

## Write units: the `code` template (phase 3)

- **Params:** `{"model", "tasks": [{"id", "statement", "visible", "hidden"}], "rounds"}`
  (rounds 1 to 8, default 4). One write unit per task: the model's id, the task's id,
  statement and **visible** tests, and the rounds. The hidden tests never leave the
  coordinator until the checks.
- **Who writes:** a device that declared `model:<id>` in `hello`: it holds the model's
  files (checked against the catalog's hashes once and remembered) and `llama-server`,
  and its sandbox is ready. At most two write units per device at a time (llama-server
  runs two slots); a write unit is never a honeypot.
- **One device per write.** A model's text differs between GPUs, so two writes cannot
  be compared; the write's quorum is 1 whatever the network's. Trust comes from the
  checks: when the `code` job finishes, the coordinator creates a `pytest` job in the
  same network with each solution against its visible **and** hidden tests, with the
  network's quorum, and records its id in the `code` job's result. A device may check
  a solution it wrote: it gains nothing, as the other checkers outvote a false pass and
  the solution is fixed by then. (This replaces "never the device that wrote it" above.)
- **The loop on the agent:** llama-server on 127.0.0.1, started on the first write unit
  and stopped after two idle minutes. Each round asks for the whole `solution.py`
  (a fenced `python` block), runs the visible tests in the sandbox and, while some
  fail, sends their messages back. A unit stops early when the visible tests pass, its
  session ends, or after 8 minutes (leases last at most 10), returning the best
  solution so far: the one that passed the most visible tests.
- **Output:** the solution, the rounds used, the visible tests' outcomes as the device
  saw them (shown, not trusted), and the tokens generated.
- **Pin:** `templates/code/catalog.json`: the models (files, sizes, SHA-256) and the
  prompt. First model: Qwen4-35B-A3B (Apache-2.0, Unsloth's UD-IQ2_XXS GGUF, two files,
  23 GB) — the owner's copy; the coder model on the owner's disk is MLX-only, which
  llama.cpp cannot load.

## llama-server as a runtime (phase 5)

Today a computer that writes code needs a recent llama-server of its own (`--llama-server`;
Homebrew's 0.9.0 cannot load Qwen4). llama.cpp (MIT) publishes builds for every
platform with SHA-256 digests, so the agent fetches one the way it fetches CPython:

- `templates/code/catalog.json` gains `llama_server`: one pinned llama.cpp build (`bNNNNN`)
  and, per platform, its archive's name, size and SHA-256: macOS arm64 (Metal), macOS x64,
  Windows x64 and Linux x64 with Vulkan (one build for NVIDIA, AMD and Intel graphics).
  The build is pinned only after it loads the catalog's models on all four, measured.
- With `--model` and without `--llama-server`, the agent fetches its platform's archive
  from the coordinator (`/runtimes/`), else from llama.cpp's release, checks the hash,
  unpacks it into the state folder (paths that leave it refused, as for CPython) and runs
  `llama-server` from there. `--llama-server` still wins, for a build of one's own.
- The catalog's hash pins the build too: an agent with another catalog refuses the units.
- Acceptance: a fresh agent with only `--model` writes and checks a task on macOS, Linux
  and Windows; a tampered archive is refused; the archive is fetched once.

**As built (19 December 2026).**
- Pinned: build `b13171`, the one that loaded Qwen4 on the ThinkPad (Vulkan) on 13
  December. Five archives, each with its size and the SHA-256 GitHub publishes for it:
  macOS arm64 (Metal), Linux x64 and arm64 (Vulkan), Windows x64 and arm64 (Vulkan).
  llama.cpp no longer builds for Intel Macs: there the agent keeps using a
  `llama-server` beside it or on the PATH, as before.
- Order: `--llama-server` if given; else the pinned build for this computer, fetched once
  into `runtimes/llama-<build>/` of the state folder; else (no pinned build for this
  computer) one beside the agent or on the PATH.
- Fetched from the coordinator's `/runtimes/<archive>` first, else llama.cpp's release.
  The download stops at the pinned size; a hash that differs is refused and nothing is
  installed. `scripts/fetch-llama-server.sh DIR` puts the five archives, checked, where
  the coordinator serves them.
- Unpacked into a temporary folder and moved into place whole, with a marker naming the
  program, so a half-unpacked build is never used. An entry whose path or link leaves
  the folder, a hard link or a device is refused. The archive's layout is not assumed:
  the program is the `llama-server` closest to the top.
- Checked by tests (an archive built in the test: fetched once, tampered refused, the
  fallback used, unsafe entries refused), and in CI on Linux, Windows and macOS arm64:
  the real pinned archive is fetched and `llama-server --version` runs. Loading the real
  model on each system is measured on the owner's machines.

## Acceptance criteria

1. The sandbox cannot read or write outside its folder, open a socket, read the real
   clock or exhaust memory or time; each is a test.
2. Two runs of the same tests on the same solution give identical results on macOS,
   Linux and Windows agents.
3. A job of given solutions is checked by two devices and the result lists every test.
4. A device claiming a pass that fails, or returning a made-up check, loses the quorum.
5. With the model, a job of tasks runs on the owner's GPU machines; measured solved share
   and throughput recorded.

## Not in this spec

Other languages (JavaScript next, through QuickJS in the same sandbox), whole
repositories and multi-file projects, the browser as a checker (the sandbox is native
first; a browser build of the same runner can follow), and splitting a model across
devices (spec 0017).
