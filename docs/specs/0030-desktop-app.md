# 0030 — Рояк for the desktop

Status: spec (14 December 2026)

## Problem

A volunteer who lends a computer today gets a command line (`swarm-agent install`), a
menu-bar icon with five items and a plain status page at `127.0.0.1:7710`. That is enough
for a lab administrator with a terminal, not for a student, a teacher or a parent. They
cannot join a network without typing a command, cannot see what their computer did
yesterday, and cannot change when it computes without reinstalling.

## What

**An app, „Рояк“**, for macOS, Windows and Linux, built with Tauri 2: a native window
whose interface is a Svelte page in the system web view, with the site's design system
(docs/design/design-system.md). The agent stays what it is, a background service: the app
is its face and its controls. Closing the window does not stop the computing; quitting
the app does not either.

The app reaches the agent only through its local API on `127.0.0.1:7710` (already guarded
against other sites: the `Host` check and the `x-swarm-agent` header), and changes the
service only by running the installed `swarm-agent` with `install`/`uninstall`, as a
person would. Nothing in the agent trusts the app more than the status page.

### Screens

1. **Welcome** (no agent installed or running): what Рояк is in three lines; join the
   public network or a network by its code or join link (the code is checked against the
   coordinator, which answers with the network's name); when to compute (only when the
   computer is free / always) and how much; install. One button, no terminal.
2. **Overview**: what the computer does now in words (computing N units / waiting: why
   and until when / paused), a pause button, the power slider, the network's name, units
   computed today and accepted, the share of them accepted, the last units with their
   kind and time.
3. **Activity**: units and computing time per hour for the last 24 hours and per day for
   the last 30 days; totals since install.
4. **This computer**: processor, cores, memory, graphics card, which kinds of work it
   passes the checks for, the language model if one is set.
5. **Settings**: network (change by code), when (free / always, minutes before free),
   battery floor, processor only, metered connections, screen kept on, telemetry (only
   for a network), automatic updates. Applying reinstalls the service with the new
   options and says so; the pause and the power apply at once, as today.
6. **About**: version, an update waiting, links to the site and the documentation, and
   removal (uninstall, after a confirmation).

### What the agent adds

- **Recent units**: the worker keeps the last 50 finished units (kind, when, how long,
  accepted) in `Progress`.
- **Activity ledger**: units, accepted units and computing seconds per hour, in
  `activity.json` in the state directory, 30 days kept; totals since install.
- **`GET /status`** also says how the agent was started (its options, as `run` takes
  them), when it started, the computer (processor, cores, memory, system) and the recent
  units. **`GET /activity`** gives the ledger.

The tray icon stays as it is; its „status page“ item opens the app when it is installed.

## Not in this spec

Signing and notarising the app (no certificates yet), the app's own tray icon in place
of `swarm-tray`, choosing a language model from the app, a light/dark switch beyond the
system's.

## Acceptance criteria

1. With no agent installed, the welcome screen installs one on the public network or a
   network checked by its code, and the overview shows it connected.
2. The overview follows the agent live (within 2 s): computing, waiting with the reason,
   paused; pause and power act at once and survive a restart, as from the status page.
3. Activity shows units the agent finished, per hour and per day, kept across restarts.
4. Settings change the service's options; the overview shows the new ones after the
   restart.
5. Uninstall removes the service and the app returns to the welcome screen.
6. The local API keeps refusing other sites (tests as for the status page).

## How it is verified

- Agent: unit tests for the ledger (hours, days, pruning, totals, reload), the recent
  units ring and the extended status, beside the existing guard tests.
- App: Vitest for the view logic (hold reasons in words, activity series, option
  parsing), `pnpm check`, and a run on this Mac against the live coordinator: install from
  the welcome screen, compute, pause, change settings, uninstall.
