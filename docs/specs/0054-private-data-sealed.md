# 0054 — Private data sealed in the database

Status: built (27 December 2026). Builds layer L5 of [0023](0023-secure-connections.md).

## Problem

Traffic and backups are encrypted, but inside the database everything lies open: a school's
teachers and classes, what people asked a model and what it answered, recordings of voices,
the keys of authenticator apps. Whoever copies the database's files, finds a forgotten dump
or makes the server run one query of theirs reads it all.

## What

- **Sealed** (AES-256-GCM): the inputs, parts, results and copies of results of every job a
  private network computes; schools; the files jobs refer to (sound, a school's tables,
  sequence databases); uploaded programs; stored pictures; the goal, tests, plan and module of
  a team's work; the keys of authenticator apps.
- **Left open**, because the server must search by it or it says nothing alone: accounts
  (name, email), names of networks, schools, computers and programs, times, counts, which
  model a job used, hashes of files, a timetable's edits (numbers of lessons and hours, which
  mean nothing without the school), what went wrong with a job or a device. Jobs on the public
  network are open: any volunteer's browser computes them.
- **The key** (`SWARM_DATA_KEY`) is in the server's settings, never in the database or the
  repository. `just deploy` makes one on the server the first time and never prints it. Each
  value is sealed with a key of its own, derived from it and a random salt.
- **The key is backed up with the data and apart from it:** beside every dump lies its key,
  encrypted, as the dump is, to the owner's age key, which is not on the server. Restoring
  needs nothing the owner did not need before.
- **Several keys** may be given, separated by commas: the first seals, all open. After a new
  one is put first, everything is sealed again in the background; then the old one may go.
- **Logs hold no content**: a device's or a parser's reason for a refusal is written without
  what it quotes.
- **A database without its key is refused at start**, with the reason, rather than served
  with errors.
- What is there already is sealed in the background after the first start with a key, and read
  back before the open copy is replaced.

## What it does not do

The key is on the server, so whoever takes over the running server reads the data as the
server does. PostgreSQL's own files keep old open copies until it reuses their space.

## Acceptance criteria

1. After a job of every kind that carries private data, a school, a recording, a program, a
   picture and a second step, a text dump of the database holds none of the marked words.
2. Everything reads back the same through the API; the whole test suite runs with sealing on.
3. An older database is sealed in the background, and serves requests meanwhile.
4. The wrong key, or none, stops the start with a clear message; a new first key takes over.
5. The restore drill opens the sealed data of a real backup.
6. Handing out and taking in work is not measurably slower (docs/measurements.md).

## How it is verified

- 1 to 4: `crates/coordinator/tests/sealed.rs` puts a marked word into a school, a timetable
  search, a chat and its answer, a recording, a program and a team's work, looks for it in
  every table before and after, then changes the keys; pictures are looked for in
  `tests/networks.rs`, the authenticator's key in `tests/accounts.rs`. All coordinator tests
  run with a key.
- 5: `scripts/restore-drill-test.sh` (in CI) dumps a sealed database with the server's own
  script, brings it back with the key beside it, and sees a dump without that key refused.
- 6: the same job with and without a key, docs/measurements.md.
