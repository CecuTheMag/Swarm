# 0035 — One agent made of many computers

Status: built 19 December 2026, run on the real model 26 December; layer 3 of spec 0027

## Problem

Layers 1 and 2 of spec 0027 make Рояк the model and the test bench of one harness on one
computer. A room of computers can do more than serve one agent faster: it can **be** one
agent whose parts work at the same time. A goal too big for one model's attention in one
go ("a module that parses, validates and summarises timetables") is split into parts,
the parts are written on different computers at once, each is checked by others, and the
whole is put together and tested again. Nobody has to trust any single computer: tests
decide at every step.

## What

A **team run** in a private network: a goal in words, a model of the catalog, and
optionally the tests the finished module must pass. The coordinator runs it in phases,
each phase an ordinary job of the network (so the console shows each one):

1. **Plan.** A `chat` unit on one device that holds the model: it splits the goal into 2
   to 6 parts. Each part names its functions, what it does, the parts it uses, `tests`
   (seen by the part's writer) and `checks` (seen only by the checkers, so a writer cannot
   tune its code to them). An answer that is not a valid plan (not JSON, unknown parts
   used, a cycle, a part without tests) is asked for again once, with the reason.
2. **Write**, in waves. Parts that use no other part form the first wave; a part comes in
   the wave after the last part it uses. A wave is one `code` job (spec 0025): its
   parts are written at the same time on as many of the network's writers, each writer
   running the part's tests while it works. A part that uses others gets their accepted
   code with the instruction to keep it unchanged. The code job's follow-up `pytest` job
   checks every part with its tests and checks on two sandboxes. A part that fails its
   checks is written once more, with the failures, before the next wave.
3. **Merge.** The parts' code in wave order, each top-level function, class and import
   kept once (its first, checked version), each part headed by a comment naming it.
4. **Test the whole.** A `pytest` job of the merged module against the run's tests (or,
   without them, every part's tests and checks together), on at least two sandboxes.
5. **Repair**, once, when the whole fails: a `code` job of one task, the merged module
   and the failing tests' messages, "return the whole module fixed"; the result is tested
   the same way and kept if it passes more tests.

**The answer:** the module; whether it passes every test; per part its functions, the
computer that wrote it, the computers that checked it and its tests passed; the whole's
tests; how many computers took part.

**Where it starts.**
- `POST /api/networks/{id}/teams` `{"model", "goal", "tests"?}` (the network's admins and
  API keys, as jobs); `GET /api/networks/{id}/teams`, `GET …/teams/{run}`,
  `POST …/teams/{run}/cancel`, which cancels the phase's job (and so its devices stop).
- MCP (spec 0027, layer 2): the tool `build_module` `{"goal", "tests"?}` starts a run with
  a model the network's devices hold and waits for it (at most 15 minutes).
- The console: the network's team runs, each with its phases, parts, computers and module.

**Limits.** Goal 4 KB, tests 32 KB, 6 parts, each part's statement within spec 0025's
limit. Private networks only: the goal goes to the network's own computers. Runs are kept
in the database; a run in progress when the coordinator stops is failed when it starts
again (its phase jobs are not resumed).

## Acceptance criteria

1. A goal whose plan has two independent parts and one using both runs in two waves; the
   two independent parts are written on two different computers at once.
2. A part that uses another receives the other's accepted code; the merged module has
   each function once.
3. An invalid plan is asked for again once, with the reason; a second invalid plan fails
   the run with it.
4. A part that fails its checks is rewritten once with the failures.
5. When the whole fails its tests, one repair is tried, and the better module is kept.
6. The answer names, per part, the computer that wrote it and the two that checked it.
7. Cancelling a run cancels its phase's job; the public network and outsiders are
   refused.
8. A real run on the owner's machines with the real model: the module passes the goal's
   tests, parts written on more than one computer (`docs/measurements.md`). *(26 December:
   four parts written on King and the ThinkPad, checked on three computers, 217 s.)*

## How it is verified

Coordinator tests with simulated devices: writers that answer from a table, a planner
that answers from a table, sandboxes where CPython for WASI is available (criteria 1–7);
the merge and plan checks as unit tests; the real run on King, the ThinkPad and the
MacBook (criterion 8).

## Not in this spec

Languages other than Python, files other than one module, plans that change while
writing, more than one repair, a split model (spec 0017) as the planner.
