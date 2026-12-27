# 0056 — Attacked at every change

Status: built (27 December 2026)

## Problem

Who may do what is checked one address at a time, by the test of whoever wrote it. An address
added tomorrow without a check would be found by nobody. And what devices send, the only thing a
stranger may send freely, has never been thrown at the server as rubbish.

## What

1. **Every address, by everyone who must not use it.** A test reads the server's own list of
   addresses (`/api/openapi.json`) and has for each one the least that may use it: anyone, a
   signed-in person, a viewer, an administrator or the owner of the network, an administrator of the
   platform. Then it calls every address as each of those below that: nobody, a person outside the
   network, a viewer, the owner of another network, that network's API key, a made-up key. All must be
   refused, no answer may hold anything of the network's, and the database must be the same after.
   An address missing from the table fails the test.
2. **Another network's things under one's own address.** The owner of network B asks for the job,
   school, device, key, program and team of network A under B's address: all "not found".
3. **From another site.** Every changing address with a signed-in person's cookie and a foreign
   `Origin`: refused.
4. **Files and sizes.** Paths that climb out of a folder, in every spelling, at every address that
   serves files; bodies over the limit; names over the length.
5. **What devices send.** Rubbish made from what is right: a real message, job or result with one
   to three places spoiled (a number at its edge, a text of the wrong length or with a zero in it, a
   field gone or doubled, a nesting of a hundred). It goes to the checks of every kind of job, to the
   check of programs, to every address, and to a live server by many connections at once, while
   honest devices must still finish a job rightly. The server may refuse, but not panic, log an error
   of its own, take long, or keep more than it needs. A small number at every change; each night many
   more, with a new seed.
6. **Dependencies and images.** Known holes in Rust and npm packages already fail a nightly run;
   the same for the container images (`scripts/scan-images.sh`) and for a secret committed by
   mistake, in any commit. The scanners are pinned by content and run apart from what they scan.
   Public images are rebuilt only at their own pace, so ours are made from them with the packages'
   fixes added at every deploy; Caddy and Tailscale, which strangers' requests reach, are built from
   their releases with the current Go (`deploy/proxy`, `deploy/tunnel`), and the site's image has no
   package managers. What does not reach us is listed one by one, with the reason
   (`deploy/grype.yaml`, `.cargo/audit.toml`, `.gitleaksignore`).

Why not coverage-guided fuzzing (`cargo fuzz`): everything a device sends is JSON read into types by
serde, so nearly all random bytes stop there and never reach our code. Spoiling what is right reaches
the checks behind it, needs no nightly compiler, and runs with all the other tests.

## Left out

- Flooding from many addresses: that is for the network in front of the server, not our code. What
  one address can do is limited and tested (specs 0011, 0052).
- Attacks on the live server: only our own copy is attacked.

## Acceptance criteria

1. The attack run is part of the coordinator's tests, so CI fails when an address lets someone in.
2. Removing the check from any one handler makes it fail (tried on five of different kinds).
3. Rubbish from devices runs in CI at every change, and nightly much more of it with a new seed that
   is written in the log, so that a night that found something can be repeated.
4. The image scan and the secret scan pass with nothing high or critical that has a fix.
5. Every hole found on the way is fixed with a test that fails without the fix, and written below.

## How it is verified

By itself, and by criterion 2.

Criterion 2, tried on: a job's page (`networks::get_job`), saving a school as a viewer
(`schools::save`), making a key with a key (`networks::create_api_key`), the platform's accounts
(`accounts::admin_accounts`) and the live events of a network (`ws::network_live`). Each was caught.

## What it found

All fixed in the same change, or in the one before it (the first two).

| Hole | What it allowed |
| --- | --- |
| An API key could make keys and invite administrators | Whoever got a key kept the network after the key was revoked |
| Members saw each other's e-mails | More personal data than anyone needed |
| A network's live events took a connection from another site's page | That page could watch the network of a signed-in visitor whose browser sends the cookie along |
| Up to 24 MB was read before asking who sends it | A stranger could fill the server's memory cheaply |
| Removing someone who is not a member answered "done" | Nothing, but it was not true |
| A device could describe itself with megabytes of text | All of it was kept, and sent to everyone watching the network |
| The same hour twice in one message of telemetry | The device's own connection broke, and its units went back to the queue |
| Two counts of minutes that overflow when added | An impossible hour passed the check and broke on the database's own |
| A zero character in what a device sends | A database error; an honest result with one was lost, and is now kept with a mark instead |
| A public job failed once strangers gave one unit back 8 times, or sent 5 different answers to it (first night with 40 000) | A few connections, without an account, ended anyone's job in the public network |
