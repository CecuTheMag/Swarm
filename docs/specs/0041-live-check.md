# 0041 — The live site is checked the way people use it

Status: implemented; sign-ins and jobs run in CI once `JURY_ACCOUNTS` is set

## Problem

The nightly check fetched nine pages. It could not notice that a kind of job no longer
finished (in November language models failed for a day because their files were
unreadable), that a role had lost its rights, or that a class of computers could not
connect. And eleven of its twenty-nine runs failed in a month without anyone being told
what was wrong:

- five found the server switched off for the night;
- six were cut off in the middle: after 8 or 9 good answers, 13 to 19 seconds in, every
  new connection from that address timed out, while the server was up and well. Nothing on
  the server does that, so something in front of it (the router or the provider) takes
  repeated connections from one address for an attack. A school is one address.
  29 December 2026: the counters of the home router (a MikroTik behind the provider's own)
  narrowed it down. In three failed runs almost no new connection reached it while the
  check hung, and none of its rules dropped any: they are lost before it, at the provider's
  router or in its network.

## What

`crates/live-check` (`just live-check`, `.github/workflows/live.yml` daily), from outside:

1. the site answers; its pages, API description, totals and flags;
2. every file of every language and speech model is served in its full size, and those up
   to 4 MB are the catalog's to the byte;
3. every test account signs in, all four roles are among them, a viewer is refused a job;
4. in a private network made for the check: three devices join over WebSocket, and one
   small job of each kind is started as the site starts it and its result judged;
5. the network is deleted, and one left by an earlier run that was cut off;
6. thirty connections from one address within 12 seconds, and one more 10 seconds later.

| Kind | Judged by |
|---|---|
| π | the exact count |
| rendering | a PNG picture |
| neural networks | more than half right |
| timetable | recomputed here: no clash |
| sequence search | the gene is found where it was put |
| a network's program | the program's own outputs |
| Python tests | right code passes, wrong code does not |
| texts, speech, pictures, code, chat | everything but the model: **devices stand in for it** |

A machine in CI has no graphics card for a model, so the devices give known answers; what
is checked is the form, the queue, the comparison and the result's way back. Item 2 covers
the models' files. Written code is then really tested in the sandbox.

The stand-ins never leave their network: it does not lend its devices, they take no
community programs, and they are gone before the network is.

**Being told.** A failed run opens an issue assigned to the owner (GitHub sends an email
and a notification), adds to it while it lasts, and closes it once all is well. The
repository is public, so neither the log nor the issue holds an address or a password:
accounts are numbered and named by role.

**`JURY_ACCOUNTS`** is set by the owner with `just live-secret`, from the file
`just test-accounts` wrote. Until then the run warns that sign-ins and jobs are not checked.

## Acceptance (`crates/coordinator/tests/live_check.rs`)

- Against a real coordinator every kind of job and every role passes, and no job or network
  is left; every kind the coordinator knows is on the check's list.
- A wrong password, a missing role, missing model files and features switched off are each
  said, and a network left behind is deleted.
- Nothing printed names an account.
