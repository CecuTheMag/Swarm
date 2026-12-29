# 0071: computers with numbers

Status: built (29 December 2026)

## Problem

Every computer with the app was listed as „Сървър“. With three of them in a room a teacher
could not say which one is on pause, or walk to the one that needs something.

## What

1. **A number.** A computer with the app that joins a private network gets the next number
   there: „Компютър 1“, „Компютър 2“. It keeps the number for good: after a restart, a new
   version, a pause. A removed computer's number is not given to another.
2. **A name wins.** A name somebody typed, or the one a school computer brings (spec 0051),
   is shown instead. When the typed name is deleted, the number shows again.
3. **On the computer too.** The app and its local page say which number or name the computer
   has, so it can be found in the room. They learn it when they connect (`welcome` carries
   `number` and `name`); an older app ignores both.
4. Everywhere the computer is listed: „Устройства“, the computer room, occupancy, health,
   a team's work, and the record of changes.

## Not covered

- Browsers get no number: a phone that visits once would use one up.
- The public network gives no numbers and is told no names.
- The computer's local address and its own name are not sent (school computers' names are, as
  before).

## Verified by

`crates/coordinator/tests/networks.rs` (`computers_with_the_app_are_numbered`,
`computers_that_join_at_once_get_different_numbers`), `web/src/lib/device-name.spec.ts`,
the agent's status page test.
