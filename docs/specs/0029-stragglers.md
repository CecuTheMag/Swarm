# 0029 — Stragglers

Status: backup copies built 13 December 2026; stopping copies nobody needs, 18 December 2026

## Problem

A job is done when its last unit is. On a mixed network the last units often sit on the
slowest device: in MBPP with three writers (12 December) the ThinkPad wrote a unit in a
median 60.9 s against 5.6 s on the MacBook, and every unit it held near the end delayed
the whole job. Devices that finished their share wait with nothing to do.

## What

**Backup copies.** A device that finds no pending unit in its network may get a copy of
a unit already out on another device, when:
- the unit's job is running and has no pending units left (it is in its tail);
- the unit has been out longer than three times the job's median unit time, and at
  least `straggler_after` (10 s);
- the job's pace is known: at least three of its units have been timed;
- no backup is out for it yet: no more copies out than the unit needs;
- the device fits the unit as for any claim (capabilities, model, GPU memory, unfit
  jobs, programs) and holds no copy of it.

The first results decide the unit as always; the slow copy, when it comes, is late.

Every idle device asks this every two seconds, so one look must stay cheap whatever the database
knows about its tables (January 2027): the job's median is worked out once per job, and only units
late enough by it are looked at further. A test counts the pages read.

**A late result where nothing is compared.** Templates without a quorum (code written by
a model, chat requests) have no right answer to compare with: a late result there is
recorded as `superseded` and changes nobody's standing. Before, it was compared with the
accepted one, so an honest slow device that wrote another working program counted as
wrong.

Not in this spec: backups for one-unit jobs, whose pace is unknown.

## Stopping copies nobody needs (18 December 2026)

Once a backup decides a unit, the slow device's copy is of no use, yet it kept computing
to the end: a minute of a writer's GPU in MBPP, the whole answer of a chat whose harness
had hung up. The same holds for every copy still out when its job ends early (stopped
by its owner, a chat whose caller left, a unit that failed the job).

**`cancel`.** A new coordinator message, `{"type": "cancel", "lease_id": …}`: the device
stops computing that unit if it can, sends nothing for it, and asks for the next unit.
- A device opts in with `"cancels": true` in `hello`. Browsers and agents that do not
  send it (pages still open from before, older agents) are never sent `cancel` and keep
  today's behaviour, so the protocol version stays.
- The coordinator sends it for every open lease, other than a known-answer copy, of a
  unit that was just decided, and of every unit of a job that just ended without
  finishing (stopped, failed, a chat whose caller left).
- Before sending, the session releases the lease with the reason `cancelled`, only if
  the unit is still decided or failed (a ban may have reopened it meanwhile; then the
  copy is wanted again and is not cancelled). A cancelled lease charges the unit no try
  and the device no standing.
- A result that crosses the `cancel` on the wire is acknowledged as not accepted and
  ignored, like any result of a lease no longer held.
- Late results of cancelled copies are no longer compared with the accepted one, so a
  wrong late result of a cheater goes uncounted there; honeypots still catch it.
- The native agent stops at once where its engines already stop when the session ends:
  π, the path tracer, the neural sweep and the alignment on the GPU or the CPU, and code
  written by a model; a chat answer stops reading from `llama-server`, which ends the
  generation. A browser drops the unit if it has not started it, and otherwise throws
  the result away when it is done (a browser unit lasts seconds).

## Acceptance criteria (stopping)

4. When a backup decides a unit, the slow device that opted in gets `cancel` for its
   copy, stops, and takes new work; its lease is released as `cancelled` and its
   standing is unchanged.
5. Stopping a job sends `cancel` for each of its copies still out to devices that opted
   in, and to no other device.
6. A result sent after `cancel` is acknowledged as not accepted and changes nothing.
7. A unit reopened by a ban is never cancelled.

## Acceptance criteria

1. A unit held by a device much slower than the job's pace gets a backup copy on an idle
   device, which decides it; the job finishes without waiting for the slow device.
2. No backup before the thresholds, none for a job with pending units, never more than
   one per unit, never to a device that does not fit or already holds a copy.
3. A late result of a unit without a quorum is `superseded` and leaves the device's
   standing unchanged; a late wrong result of a verified unit still counts against it.

## How it is verified

Coordinator tests with simulated devices of different speeds (criteria 1–3), end-to-end
tests with a raw WebSocket device and `sim-worker` (criteria 4–6), a database test
(criterion 7), the browser session's unit tests; the next
MBPP run with the ThinkPad among the writers, in `docs/measurements.md`.
