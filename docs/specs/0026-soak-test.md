# 0026 — Twelve hours without a break

Status: spec (11 December 2026)

## Problem

Every number so far was measured in minutes: the lab's 70 s render, MBPP's 39 minutes,
a load test of 1,000 devices for a few minutes. A lab lent overnight, the public server
and a defense day run for hours. What only shows over hours is untested: memory that
grows a little with every unit, leases that never expire, reputations that drift until
an honest device is banned, a database that grows faster than the work, a job that
waits forever.

## What

One run of **12 hours**, on the owner's machines, with every kind of device and job at
once, sampled every minute.

**Coordinator.** A release build on King (`~/swarm-test`, its own PostgreSQL database
`swarm_soak`), as in production: two results per unit, honeypots and reputation on,
TLS off (loopback and SSH tunnels only).

**Devices.**

| Device | Where | Runs |
|---|---|---|
| Native agent, GPU (RTX 4060) | King | every template; `code` with the model |
| Native agent, GPU (Radeon Vega) | ThinkPad | every template but `code` |
| Native agent, CPU, half power | home server | every template but `code` |
| Native agent 0.1.1, CPU (a school-class PC: i3-4170 from 2014, 4 GB, Windows 11) | office PC | every template but `code` |
| Native agent, GPU (M1 Max) | MacBook, plugged in | every template; `code` with the model |
| Chromium, headless (WebAssembly) | ThinkPad, two tabs | browser templates |
| 100 simulated devices that come and go (each connects for 5 to 30 minutes, then reconnects) | home server | every template but `code` |
| 5 cheaters (each its own made-up results) and 3 colluders (the same made-up result) | home server | as above |

**Work.** Every 2 minutes a job, in turn: π (64 units), a small render, a neural sweep,
a sequence search (10 *B. subtilis* proteins against 4,403 of *E. coli*), Python tests
(MBPP's reference solutions for 20 tasks), code by the model (5 MBPP tasks), a timetable
of the 40-class example school. About 360 jobs. Each result with a known answer is
checked: π against the reference count, the search's best hits, the Python tests' solved
count (MBPP's own solutions: all pass but three known ones).

**Sampled every minute** (`scripts/soak.py`, into two CSV files): the coordinator's memory,
CPU and open files (it must hold at most half of what it may); PostgreSQL's size and connections; leases active and leases older than their
maximum life; units decided; jobs queued, running, done and failed, and each finished
job's time; clients banned (simulated cheaters against everyone else); each agent's
memory, over SSH.

**The repetition, with 1,000 devices (December 2026).** `scripts/soak-run.sh` sets up one machine
by itself: the database, the coordinator, 900 simulated devices that stay and 100 that come and go,
5 cheaters and 3 colluders, two browser tabs and the machine's own agent writing code with the
model. A second computer's agent joins over TLS 1.3 (`scripts/soak-front.mjs`). The same work and
the same criteria.

## Acceptance criteria

1. Twelve hours without restarting any component.
2. Every job finishes; every result with a known answer is right.
3. Every injected cheater and colluder is banned; no honest device is.
4. After the first hour, the coordinator's and each agent's memory grow by less than 10 %
   over the remaining eleven.
5. No lease lives past its maximum; no unit waits more than 30 minutes while devices are
   idle.
6. Jobs of the last hour take at most 25 % longer at the 95th percentile than those of
   the second hour.
7. The database grows in proportion to the work: bytes per decided unit in the last hour
   within 25 % of the second hour's.

**Every kind of work (January 2027).** With `SCHOOL`, the run has a second, private network, as
a school would: real agents that hold the large model, and browser windows on graphics cards.
`scripts/soak-school.py` keeps four lanes of work going there: computing (π, a picture, training,
alignment, a timetable with an edit), the large model (a chat answer, code, many texts, a team), the
browsers' models (speech with a correction, short texts) and the rest (a program, Python tests,
pictures, an agent's tool call, the console's pages). What can be known is checked: π, the
program's outputs, the tests solved, a sum, the capital of France. The pictures come from
simulated devices that sketch (spec 0028). Its criterion: every piece of work done and right.
Beside it, `scripts/soak-app.mjs` uses the desktop app's own code: its sign-in and streamed chat,
and its coding agent, which has to repair a small project until the project's tests pass.

**Tools.** `scripts/soak-jobs.py DIR` writes the jobs, with the known answers (π's exact
count from `kernels`' `pi-expect`, the Python tests' solved count); `scripts/soak-browsers.mjs`
keeps headless Chromium tabs computing; `scripts/soak.py` drives and samples the run, and
also records each device's hottest CPU and GPU sensor (Linux), for the heat of a
12-hour run.

## How it is verified

The run itself: `scripts/soak.py` prints a pass or fail per criterion at the end. Memory counts
what the system swapped out; a run stopped early, or with more than ten minutes without readings,
does not pass (`scripts/soak_test.py`). The CSV files and the summary go into `docs/measurements.md`. A two-minute dry run on one
machine checks the script before the real one.

## Not in this spec

Phones (the owner's to add if they want), the lab itself (a run of its own, with the idle
telemetry of spec 0022), power measurements.
