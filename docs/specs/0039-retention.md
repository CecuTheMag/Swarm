# 0039 — How long the parts of finished jobs are kept

Status: implemented; off in every network until its owner turns it on

## Problem

A finished job keeps every part it was put together from, for good. On the live server in
December that was 3.2 GB of a 3.3 GB database, nearly all of it the tiles of path-traced
pictures: two jobs of 499 MB, one of 394 MB. Every night's encrypted backup carries all of
it (1.8 GB), and nobody looks at a tile again once the picture is whole.

What the parts still serve for after a job: known answers that catch cheating devices (spec
0004), samples for the verify page, and putting a job together again when a cheater who
helped decide it is caught later. A few parts are enough for the first two; the third
matters for days, not years.

## What

A network's owner chooses, in „Правила“, how long all the parts of a finished job are kept:
for good (the default, for every network old and new) or 7, 30 or 90 days (the API takes 7
to 3650). Before anything is turned on the page says what the network takes and exactly how
many parts, of how many jobs, would go.

After that long, once an hour, a job is *thinned*, in one transaction:

| Job | Stays | Goes |
|---|---|---|
| path tracing, done | result, the finished picture (stored as PNG), 16 parts | other tiles |
| path tracing, stopped or failed | the picture as far as it got | all tiles |
| π, neural sweep, timetable, sequences, done | result, 16 parts | other parts |
| texts, speech, code, tests, pictures by a model, programs | everything: the parts are the answers | – |
| any other failed job | everything | – |

- 16 parts evenly spread over the job: every `kept_every`-th by number.
- A picture is stored and its parts counted before a tile is deleted: if it lacks a single
  accepted part, the job is left whole and the coordinator logs an error.
- A job with a part out as a known answer at that moment waits for the next hour.
- What is lost for good: the tiles' exact light values. The picture was only ever shown as
  8-bit PNG.

If a device is banned after a job it helped decide was thinned, the job cannot be computed
again: its result stays as it was, and the parts that device decided are deleted, so a wrong
one is never taken for a known answer. That is why a week is the least.

The deleted rows' space is used again by the database; the file on disk shrinks only with
`VACUUM FULL`. The nightly dump is smaller at once. Older backups still hold everything
until they are rotated out.

## API

- `PATCH /api/networks/{id}` `{"keep_units_days": 30}`, or `null` for good: owner only, so
  not with an API key.
- `GET /api/networks/{id}/storage?days=30` (admin): what the network's jobs take and what
  that setting would delete. Changes nothing.

## Acceptance (`crates/coordinator/tests/retention.rs`, `networks.rs`)

- Without the setting nothing goes. With it only jobs past the limit in that network, and
  the preview's numbers are what is deleted.
- A picture is the same to the byte before and after; results do not change.
- Known answers are found on every draw after thinning; a late ban leaves the result and
  removes the parts.
- An admin cannot turn it on; fewer than 7 days are refused.

## On the live server

Deployed switched off. It is turned on only by the owner, after seeing the preview's
numbers.
