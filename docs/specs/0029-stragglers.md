# 0029 — Stragglers

Status: spec (13 December 2026)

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

**A late result where nothing is compared.** Templates without a quorum (code written by
a model, chat requests) have no right answer to compare with: a late result there is
recorded as `superseded` and changes nobody's standing. Before, it was compared with the
accepted one, so an honest slow device that wrote another working program counted as
wrong.

Not in this spec: telling the slow device to stop (the protocol has no such message; its
copy finishes and is discarded), and backups for one-unit jobs, whose pace is unknown.

## Acceptance criteria

1. A unit held by a device much slower than the job's pace gets a backup copy on an idle
   device, which decides it; the job finishes without waiting for the slow device.
2. No backup before the thresholds, none for a job with pending units, never more than
   one per unit, never to a device that does not fit or already holds a copy.
3. A late result of a unit without a quorum is `superseded` and leaves the device's
   standing unchanged; a late wrong result of a verified unit still counts against it.

## How it is verified

Coordinator tests with simulated devices of different speeds (criteria 1–3); the next
MBPP run with the ThinkPad among the writers, in `docs/measurements.md`.
