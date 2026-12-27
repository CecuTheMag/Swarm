# 0002 — Lease limits

Status: implemented

## Problem

Spec 0001 returned a unit to the queue only when its worker disconnected. Three cases
stayed open:

1. A worker that stays connected and keeps sending heartbeats but never finishes (a
   GPU hung inside a tab) holds its unit forever.
2. Leases of a coordinator that crashed or restarted are never released: nobody is left
   to notice their workers leaving.
3. A unit that breaks every worker that tries it is handed out forever.

## Design

- **Expiry.** A lease expires `lease_ttl` (60 s) after it was issued or last renewed by a
  heartbeat.
- **Maximum lifetime.** Heartbeats renew a lease to `min(now + lease_ttl, issued_at +
  max_lease_duration)`; `max_lease_duration` is 10 minutes, far above any unit's
  expected run time (spec: 10–30 s).
- **Reaper.** Every `reap_interval` (5 s) each coordinator releases expired leases
  (`FOR UPDATE SKIP LOCKED`, so several coordinators can reap at once). Late results for
  a released lease are stale and not counted.
- **Release reasons.** Every released lease records why: `disconnected`, `failed`
  (the worker reported an error), `invalid` (the output failed validation) or `expired`.
- **Releases.** A unit counts how often its leases ended without a result. At
  `max_releases` (8) the unit fails and so does its job, with an error naming the unit
  and the last reason, once the other devices had their chance (below). Only releases count, not leases: with redundant execution (0004)
  a healthy unit is leased several times. The job's remaining units stop being
  handed out, and results still in flight become stale.
- **The others go first.** One broken (or hostile) device used to be able to take the
  same unit eight times within a second and end somebody's job. Now a device that gave a
  unit back does not get it again for a minute while another connected device that could
  compute it has never had it. And a unit at `max_releases` is given up only when no such
  device is left, or `give_up_after` (10 minutes) after it was first given back, so a
  device that is connected but never takes work cannot hold a job open for ever.
  "Could compute it" means: active, not paused, not banned, a graphics card big enough
  for the job, what the job needs installed, and the job not marked unfit there.
  A network with a single device behaves as before.
- **Strangers do not decide.** Anyone may connect devices to the public network, so there the eight
  must come from proven devices (20 right results, spec 0004). What only unproven ones gave back
  waits for others, for up to a day; each of them gets the same unit once a minute at most, also
  alone. A network of one's own behaves as above. Found by the nightly rubbish (spec 0056).
- **Said plainly.** The console turns the stored error into a sentence for people
  (`web/src/lib/console/job-error.ts`); the English original stays in the API and logs.

## Tests

- Database: heartbeats renew only their own active leases and never past the maximum
  lifetime; expired leases are reaped with reason `expired` and their late results
  ignored; a unit released too often fails its job, stops further claims and makes
  in-flight results stale; one device failing a unit over and over does not end the job
  while a healthy one is connected; when every device failed it, when ten minutes passed,
  or when the other device's graphics card is too small, the job does end.
- End to end, with the reaper running: a worker that keeps sending heartbeats but never
  answers loses its unit to a healthy worker, which completes the job; the hung
  worker's late result is rejected.
