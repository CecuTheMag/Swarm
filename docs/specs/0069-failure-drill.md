# 0069: what breaks while a job runs

The endurance test (spec 0026) has nothing break on purpose, and the live demo's tools
(spec 0008) break devices, not the server. A server loses power, its database restarts, its disk
fills, its network goes away: a job must survive each, and end with the right answer.

## What

`scripts/fault-drill.py` (`just fault-drill`) starts a database, a coordinator and 1,000
simulated devices of its own, computes a job of 10,000 parts undisturbed, then the same job
again once per failure, begun when a quarter is done:

1. the coordinator killed (`SIGKILL`), away for 5 s;
2. the database killed, away for 5 s;
3. every device's network silent for 45 s, longer than the coordinator waits for a device;
4. the database's disk full for 15 s, which also stops the database.

It fails unless each job ends with exactly the undisturbed answer and all its parts, the server
then counts exactly the devices that are there, and no honest device was banned.

The simulated devices come back when their connection is lost (`sim-worker --reconnect`), as
browsers and agents do.

## Found and fixed

A device that left while the database was away stayed "connected" in the database until the
next restart; a part that only it could compute would have waited for it. Such departures are now
kept and recorded as soon as the database takes them, and so are the devices' counts of done
parts, which were lost.

A program is started with 1,024 open files allowed, in Docker's containers too, and every device
is one: with a thousand the coordinator took no more connections and the site stopped answering
(found by the soak test's dry run, 28 December 2026; the live server had that limit). The
coordinator now raises it to what the system allows, and the drill starts it with fewer files than
devices.

## Verified by

The drill itself, weekly and on every change to it on GitHub with 200 devices (`Failure drill`),
`a_departure_the_database_missed_is_recorded_later` in `crates/coordinator/tests/e2e.rs`, and
the run in `docs/measurements.md`.

## Not covered

A disk that breaks rather than fills: that is what the backups are for (spec 0040).
