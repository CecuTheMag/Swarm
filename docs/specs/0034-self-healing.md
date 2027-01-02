# 0034 — A swarm that heals itself

Status: built (15 December 2026); measured on a MacBook, King and the ThinkPad with the real model (docs/measurements.md)

## Problem

A lab of thirty computers has thirty ways to go wrong: a graphics driver that fails its
kernels after an update, a model that no longer fits in graphics memory because a game
is open, a Python runtime download cut in half, a full disk, a new version of the agent
that does not start. Today the agent logs the error and keeps failing; somebody has to
walk to the computer, read the log and fix it. In a school nobody does, and the
computer quietly stops helping.

## What

Four layers, each working without the next.

1. **Fixed rules (no model).** The agent checks itself every minute and repairs what it
   recognises, with a fixed list of safe actions that touch only its own files and
   processes:

   | Check | Recognised symptom | Action |
   |---|---|---|
   | `gpu` | 3 GPU failures in 10 minutes | `gpu_off`: compute on the CPU until the next start (each failed GPU unit is retried on the CPU at once) |
   | `model` | llama-server out of memory | `model_less_memory`: half the context, then no layers on the GPU |
   | `model` | llama-server stopped or does not load | `model_restart` |
   | `python` | the runtime is missing or broken | `python_refetch`: delete it and fetch it again, checked by its hash |
   | `disk` | under 1 GiB free where the agent keeps its state | `free_space`: the agent's own logs and leftover downloads |
   | `connection` | no connection for 3 minutes while allowed to compute | `reconnect` at once |
   | `update` | the new version failed to start 3 times | `roll_back` to the version kept beside it |

   After every action the same check runs again: an incident is *healed* only if it then
   passes.

   A model's server that hangs in the graphics driver cannot be killed. A load takes four
   minutes at most; the killed server gets five seconds to end. If it does not, the agent
   starts no other while it is there, every unit for the model goes to another device at
   once, and the symptom asks the person to restart the computer: no rule applies.

   The browser does the same with a GPU that is lost (its driver restarted, the computer's
   memory ran out): the page closes its connection, so its units go to other devices at
   once, and starts its compute engine anew after 10 seconds, then a minute, then five.
   Lost once more, it computes on the CPU until the next start; half an hour without a loss
   starts the count over. Nobody has to reload the page (`web/e2e/gpu-loss.e2e.ts` ends
   Chromium's GPU process).

   A device that says it cannot compute a job (`unfit`, spec 0017) gets none of its units
   on that connection. So once the model or Python is healed the agent connects again, and
   the job it gave up comes back to it.

2. **Local model as the diagnostician.** When no rule recognises the symptom, or the
   rule's action did not heal it, and this computer has a working model, the agent
   writes a report and asks it. The report holds the check, the symptom, the actions
   already tried and the last lines of the relevant log, with secrets removed (keys,
   tokens, passwords, e-mail addresses, home folders). The model answers in JSON: the
   likely cause, one action **from the check's allowed list** (or `none`), and an
   explanation in Bulgarian for the person. An action outside the list, or an answer that
   is not that JSON, is ignored. The model never writes commands.

3. **Peer diagnosis through the swarm.** A computer without a working model sends the
   same report to the coordinator over its existing connection (`diagnose`). The
   coordinator makes it a chat job (spec 0027) of the device's network, preferring a
   device other than the one asking, waits up to two minutes, checks the answer exactly
   as in layer 2 and sends it back (`advice`). The computer applies the action and runs
   the check again. Only in private networks, whose devices belong to one school or
   team: on the public network they are strangers. A device asks at most six times an
   hour, one question at a time, and the report is limited in size.

4. **The lab's health.** Every incident, healed or not, goes to the coordinator
   (`incident`) and is kept 30 days (not the public network's, as with telemetry). The
   network's console shows the incidents of the last day, which ones healed, by which
   layer and how fast, and *patterns*: the same
   symptom on three or more computers within an hour ("6 computers: the GPU fails since
   09:12"). An administrator can ask the swarm's model for a short summary of the day in
   Bulgarian, again as a chat job of the network.

The desktop app and the agent's status page show this computer's incidents.

## Rules that keep it safe

- The action list is fixed in the code; no layer can add to it.
- Actions touch only the agent's own state folder, its own processes and its own
  settings for this run. No command of the system, no file of the user.
- Everything a model said and everything done is in the incident record.
- Reports leave the computer only to its own coordinator, over TLS, after redaction.
- A protocol that only adds optional messages: old agents and old coordinators keep
  working (`welcome.heal` says the coordinator takes them).

## Not in this spec

Fixing the operating system or drivers; actions on another computer's behalf; a model
choosing actions without the list.

## Acceptance criteria

1. Each rule of layer 1 heals its symptom in a test, and the incident says so.
2. A model's answer with an action outside the allowed list, or not JSON, is rejected.
3. A device asks the coordinator, another device's model answers, the advice comes back
   and is applied (tested end to end with a stand-in model).
4. Incidents are stored; three devices with the same symptom within an hour make a pattern.
5. Redaction removes keys, tokens, passwords, e-mail addresses and the user's name.
6. An older coordinator (no `heal` in `welcome`) gets no new messages from a new agent.

## How it is verified

Unit tests of the rules, the redaction, the parsing of answers and the rollback decision.
Coordinator tests with real PostgreSQL: storing incidents, patterns, peer diagnosis with a
stand-in device. Runs on King and the ThinkPad with real faults: the GPU turned off, the
Python runtime damaged, the model given too large a context. Times in
docs/measurements.md.
