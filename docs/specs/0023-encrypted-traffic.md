# 0023 — Encrypted traffic

Status: planned (stage 2, December 2026)

## Why

The jury asked that all traffic into and out of the devices be encrypted. The honest
state today is **partly encrypted, nothing enforced, nothing end to end**. This spec
makes encryption a rule the system enforces, not a property of how one deployment
happens to be wired, and says plainly what it can and cannot protect.

## What is encrypted today (checked 7 December 2026)

| Path | State |
|---|---|
| Browser → public site (`https://swarmrelay.duckdns.org`) | TLS and WSS, terminated by the host's Caddy with a Let's Encrypt certificate (`deploy/front-proxy.caddy`) |
| Host Caddy → Рояк's proxy (`192.168.88.220:7780`) | **Plain HTTP** across the home LAN |
| Рояк's proxy → coordinator (`coordinator:7700`) | **Plain HTTP** inside Docker (`deploy/Caddyfile`) |
| Coordinator → PostgreSQL | Not configured for TLS (`DATABASE_SSL: "false"` in `compose.yaml`) |
| Data at rest: database, model files | **Not encrypted** by us |
| Backups (`deploy/backup/backup.sh`) | **Not encrypted** by us |
| LAN demo and lab mode (`http://<laptop>:7780`) | **Plain HTTP** (docs/tests/lab-session.md, Plan B) |
| Browser CSP | allows `ws:` as well as `wss:` (spec 0016) |
| Worker identity | `Hello` carries a self-chosen `client_id`; anyone who learns one can speak as that device |
| `sim-worker` | accepts `ws://` |

Cookies are already `Secure` when the request arrived over HTTPS, and HSTS is sent.

## Threats this spec addresses

| # | Threat | Protected by |
|---|---|---|
| T1 | Someone on the school or public Wi-Fi reads or changes traffic | L1, L3 |
| T2 | Someone on the host's LAN, or a compromised neighbour container, reads the hops behind the edge | L2 |
| T3 | A fake server pretends to be the coordinator to agents | L3 |
| T4 | A stolen database file or backup exposes school data | L5, L6 |
| T5 | A volunteer sees data of units that are not theirs | L5 (units go only to the leased device) |
| T6 | Another device uses a device's `client_id` and its reputation | L4 |
| T7 | Traffic between devices themselves (model splitting, lab node) is read or injected | L7 |
| T8 | Someone swaps a model, update or engine in transit | L8 |

## What it cannot do (said up front)

- **The coordinator sees the plain data of a job it runs.** It must, to verify results and
  to build units. End-to-end encryption between the submitter and the volunteer would
  blind the coordinator to what it is checking. So "encrypted" here means in transit
  everywhere and at rest on the server, **not** "the server cannot read your data".
- **A volunteer's device sees the units it computes.** It has to, to compute them.
  Sensitive school data therefore belongs on a network of the school's own devices
  (spec 0010), not on the public one. The page and the documents say so.
- Encryption does not stop a cheating device; verification (spec 0004) does.

## Design

### L1. TLS at the edge, enforced

- Caddy accepts TLS 1.3 only (`protocols tls1.3`), with the default modern ciphers.
- HSTS with `includeSubDomains` once the project has a domain of its own (preload is not
  possible on a `duckdns.org` name). Until then, HSTS as today.
- Production builds of the page drop `ws:` and `http:` from the CSP; they stay only for
  `localhost` development.
- Cookies are `Secure` always in production, not only when the proxy header says HTTPS.

### L2. TLS on every internal hop

- The coordinator terminates TLS itself (`rustls`) with a certificate from a private CA
  created at deploy time (`coordinator tls-init`, so no manual `openssl`). Рояк's proxy
  trusts that CA and connects with verification on.
- The coordinator **refuses to serve plain HTTP on a non-loopback address** unless
  `SWARM_ALLOW_PLAINTEXT=1`, logged as a warning, never set in the server's compose file.
  Same idea as the fail-closed public network in spec 0016.
- The hop from the host's Caddy to Рояк's proxy (`192.168.88.220:7780`): the proxy listens
  on HTTPS with the same CA, and `front-proxy.caddy` trusts it. The host's own Caddy is
  another project's; the change is the block we paste into it.
- PostgreSQL: `sslmode=verify-full` with the same CA.
- Lab mode keeps its Let's Encrypt name by DNS challenge (spec 0009), so the LAN hop is
  HTTPS too. A bare-IP LAN demo gets a self-signed fallback with a visible warning and
  is marked "demo only".

### L3. Native agent and `sim-worker`: TLS only, verified

- `wss://` only in release builds; a `ws://` URL is an error unless the host is loopback.
- Certificate validation cannot be turned off by any flag.
- Optional **pinning** of the coordinator's public-key hash for private networks and lab
  nodes, set at install from the join link, so even a mis-issued public certificate does
  not work. Public network: normal validation against public roots.

### L4. Device identity

- Each agent and browser has a keypair (ECDSA P-256: the one algorithm every browser's
  WebCrypto supports). The agent keeps it in the OS keystore or a `0600` file; the
  browser in IndexedDB as a non-extractable key.
- After `Hello`, the coordinator sends a nonce; the device answers with a signature over
  the nonce **bound to the TLS session** (an exporter value, RFC 9266 style), so a proof
  cannot be replayed on another connection. The device id becomes a hash of its public
  key, replacing the self-chosen `client_id`. Reputation is kept under it.
- This stops impersonation (T6). It does not stop one person making many keys; that is
  the existing reputation and honeypot machinery's job.
- Migration: old browsers without a key keep working under the old id for one release,
  with the lower trust they already have.

### L5. Private data inside the coordinator

- Job inputs and results that are marked private (school data, AI prompts and answers,
  uploaded programs) are encrypted in the database with an AEAD (XChaCha20-Poly1305 or
  AES-256-GCM from RustCrypto), one key per job, wrapped by a master key from the
  server's environment, never from the repository.
- Units go only to the leased device, over its TLS channel; a lease that ends stops the
  access.
- Logs never contain job content.

### L6. Backups

- `backup.sh` encrypts with `age` to a public key; the private key lives with the owner,
  off the server. `restore-check.sh` restores with the private key as part of its check.

### L7. Traffic between devices

Not built yet, but the rule is fixed here so it is not forgotten when model splitting
(spec 0017, revised) and the lab node (spec 0009) are built:

- **No unauthenticated peer port, ever.** Device-to-device links use mutually
  authenticated TLS (each side proves its device key, L4), with certificates issued by the
  coordinator or the lab node for the network.
- llama.cpp's RPC server is, by its own documentation as I recall it, meant for trusted
  networks only (**to verify against the pinned version**). The agent therefore runs it
  bound to loopback and forwards it through our own mutual-TLS tunnel, never exposing it.

### L8. What devices download and run

Models are already pinned by SHA-256 (spec 0017); updates are signed (spec 0022); engines
will be pinned the same way. Transport encryption is the second line here, the hash and
signature the first.

## Performance

I expect this to cost very little, but it is a claim until measured.

- A WebSocket is one long connection: TLS 1.3 costs one extra round trip when it opens,
  then nothing per message beyond the cipher.
- Modern CPUs encrypt at far more than the lab's peak traffic (about 4.6 MB/s for 30 PCs,
  spec 0009). Old CPUs without AES instructions use ChaCha20-Poly1305, which is fast in
  software; the agent prefers it there.
- For model splitting the per-hop message is small (activations of a few tens of KB); the
  cipher cost per hop should be microseconds against a network round trip of
  milliseconds.
- The one real cost is **operations**: certificates, a private CA, and keys to keep.

**Measure, do not assume.** The load test of spec 0006 runs with L2 on and off; the lab's
oldest PC runs the agent with each cipher. Results go in `docs/measurements.md`. Bar: no
more than 5 % lost throughput on the load test, otherwise investigate before shipping.

## Acceptance criteria

1. Plain `http://`/`ws://` to a production coordinator on a non-loopback address fails
   (refused or closed); with the override it starts and logs a warning.
2. `testssl.sh` or `sslscan` against the public site reports TLS 1.3 only and no weak
   suites.
3. The agent refuses `ws://`, an expired certificate, a wrong host name, a self-signed
   certificate and a pin mismatch, each with a clear error.
4. A packet capture of an agent running a job against the compose stack shows no
   plaintext job parameters or results on any link: edge, proxy to coordinator,
   coordinator to database.
5. A database dump and a backup of a private job contain no plaintext marker string that
   was in the job; the restore check recovers it with the owner's key.
6. A `Hello` without a valid proof is rejected once proofs are required; a proof from
   another connection fails (channel binding).
7. Throughput on the load test with internal TLS is within 5 % of without.

## How it is verified

- Coordinator tests for the plaintext refusal, the proof exchange and replay, and the
  encrypted-at-rest round trip.
- Agent tests against local servers with deliberately bad certificates.
- A CI job that starts the compose stack, runs an agent through a job under `tcpdump`,
  and greps the capture for a marker string put in the job. This is also the demo for the
  jury: the capture, shown.
- The performance run above.

## Build order

1. Quick wins on the server, before the agent: L1, L2, L6, and the plaintext refusal.
2. With the agent (spec 0022): L3 and L4.
3. L5 for private jobs.
4. L7 with model splitting and the lab node.

## Owner needs

A domain of our own (HSTS, a clean certificate story), an `age` key pair kept off the
server, and access to the host's Caddy to paste the updated block.
