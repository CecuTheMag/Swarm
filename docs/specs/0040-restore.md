# 0040 — A backup that is known to come back

Status: implemented; the drill with the real key is the owner's to run

## Problem

The server's database is dumped every night, encrypted to the owner's key (spec 0023), and
`just backup-check` loads a dump back next to the live database. That proves the file is
good. It does not prove that a dead server can be replaced, nor say how long it takes, and
there was no written or scripted way to put a dump in place of a database. The dumps also
exist only on the server itself.

## What

- `just restore-drill user@host`: on another machine (the owner's), fetches the latest
  dump, restores it into a throwaway PostgreSQL, starts the coordinator on it, checks that
  it is healthy and serves its last finished job, counts every table next to the live
  database, and prints the time. Everything decrypted is deleted at the end.
- `just restore user@host`: puts a dump in place of a server's database. The dump is loaded
  beside it first and the two change names in one transaction, so a wrong key or a damaged
  file leaves the server as it was, and the old database is kept.
- `just backup-fetch user@host`: copies the latest dump, still encrypted, to this machine
  and keeps the newest three.
- `docs/restore.md`: replacing a dead server, step by step.

The key stays on the owner's machine: `restore` sends it on standard input, and the drill
never sends it anywhere.

## Acceptance (`scripts/restore-drill-test.sh`, run by `.github/workflows/backups.yml`)

With a throwaway key and a real coordinator's database, dumped by the real nightly script:

- after a dump the newest four stay and the rest go with their keys, and a dump that fails
  removes none (`BACKUP_KEEP_COUNT`; none stays longer than `BACKUP_KEEP_DAYS` either);
- the drill brings back the account, the finished job and its units, and the job is served;
- another key, a dump cut short and a dump that is not encrypted are refused, and no
  database is left behind;
- `restore.sh` refuses a database in use, changes nothing with a wrong key, and otherwise
  brings the job back and keeps the old database.
