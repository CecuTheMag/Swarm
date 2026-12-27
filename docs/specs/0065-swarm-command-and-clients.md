# 0065 — The `swarm` command, two clients and a C header

Status: built

## Problem

A key (spec 0010) and the API's description (spec 0019) are enough for a developer with patience: they must find the
network's id, encode bytes in base64, ask again and again whether the job is done and take the results apart. A
program for the devices can be written only in Rust without reading how one is called.

## What

- **`swarm.py`**: one file, Python 3.9 or later, nothing to install. A module (`from swarm import Swarm`) and the
  `swarm` command: `login`, `status`, `jobs`, `run`, `program`, `search`, `ask`, `wait`, `result`, `stop`.
- **`swarm-client.js`**: one module for Node 20 or later, Deno and Bun, the same operations. Not for a web page: a
  key in a page is a key given away.
- Both are **made from the API's description**: every operation of a network that a key may do is a method, written
  by a test of the coordinator from `ApiDoc`. The test fails when a file differs from the description, and rewrites
  it. By hand are only the connection and what takes several calls: run and wait, upload a program and decode its
  outputs, a search, a question to a model.
- `GET /api/key`: the network a key belongs to, so that address and key are all one needs.
- **`swarm.h`**: a program in C, without a standard library; the example counts primes, as the one in Rust.
- The site serves the three (`/clients/`), and the network's page „API“ shows a first job of a few lines with the
  site's own address.

## Rules

- The key goes only to the address given: redirects are not followed, and plain HTTP is refused except to this
  computer. The command keeps it in a file only its user can read, or takes it from `SWARM_KEY`; it is typed without
  being shown, never given as an argument.
- What only reads is tried again after a lost connection, 429, 502, 503 or 504; what starts something is not, so
  that no job starts twice.
- A job that fails raises an error with the server's words.

## Acceptance criteria

1. From an address and a key to a first result in at most 10 lines, in both languages.
2. The examples in the repository run in CI against a real coordinator and device, and their results are checked.
3. A changed API without changed clients fails CI.
4. The C example passes the checks of an upload and gives the known count of primes.

## How it is verified

`crates/coordinator/tests/clients.rs` (1, 2, the rules), `openapi.rs` tests (3), CI's example programs (4).
