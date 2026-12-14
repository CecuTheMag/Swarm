# 0031 — Accounts and jobs in the app

Status: built (14 December 2026)

## Problem

The desktop app (spec 0030) lends the computer, but a teacher or a team still needs the
website to do anything with their network: sign in, see their networks, start a job and
watch it. Two windows for one product.

## What

**Sign-in.** The app signs in with the same accounts as the site (spec 0010): email and
password, to the coordinator the agent uses (the public deployment by default). The app's
Rust side is the HTTP client: it sends the site's own `Origin`, which the coordinator's
CSRF check asks of changes made on a session, and keeps the session token in the
system's credential store (Keychain, Windows Credential Manager, Secret Service), never in
the web view or a plain file. Signing out ends the session on the coordinator too.

**Networks.** A signed-in person sees their networks with their role, picks one, and sees
its devices online. „Включи този компютър“ joins this computer's agent to that network
(an install with its join code).

**Jobs.** For the chosen network: the jobs with their state and progress, refreshed every
two seconds; a job's result (the picture of a render, the estimate of π, the answers of
a language model, the scores of written code); cancel. New jobs from the app: π, a
picture (path tracing), a neural-network sweep, questions for a language model, code
written by a model and checked with tests, Python tests. Timetables, sequence alignment
and programs need files the site's forms already handle: the app opens the site there.
Who may start or cancel follows the roles: admins and owners.

**Chat with a session.** `/v1/chat/completions` and `/v1/models` also take a session
with the network named in an `x-swarm-network` header, for an admin or owner of a
private network, under the same CSRF rule as the rest of the API. Keys still work as
before. (Spec 0032 builds on this.)

## Not in this spec

Creating networks, inviting members, editing rules and schools: the site's console.

## Acceptance criteria

1. Signing in with a wrong password says so; with the right one the app shows the
   account and its networks; the session survives a restart of the app; signing out
   forgets it here and on the coordinator.
2. An admin starts a π job and a picture from the app and watches them finish; the
   picture shows in the app.
3. A viewer sees jobs but cannot start or cancel one.
4. A chat request with a session and `x-swarm-network` is answered for an admin of a
   private network; refused without the header, for a viewer, for the public network,
   and from another site's `Origin`.

## How it is verified

Coordinator tests for criterion 4 beside the existing chat tests; app unit tests for the
job forms and results; a run on this Mac against a local coordinator with sim-workers.
