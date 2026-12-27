# 0023 — Encrypted traffic

Status: build order step 1 (server side: L1, L2, L6 and the plaintext refusal) built
and deployed 8 December 2026; L3–L8 planned (stage 2, December 2026). See "Built" at the end.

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

**L4 as built (10 December): binding to the origin, not to the TLS session.** The TLS
exporter cannot work here: browsers have no API for it, and in production Caddy ends
the device's TLS, so the coordinator's own TLS session is with Caddy. The proof is bound
the way WebAuthn binds its assertions instead:

- `hello` carries `key`: the device's P-256 public key, uncompressed (65 bytes,
  base64url). The coordinator answers `challenge` with a fresh 32-byte nonce; the device
  answers `proof`: an ECDSA P-256 SHA-256 signature (`r‖s`, 64 bytes, WebCrypto's form)
  over `swarm-device-proof-v1\n<host>\n<nonce>`, where `<host>` is the host (and a
  non-default port) the device connected to. The coordinator checks it against the
  connection's own `Host` header, or one of its own public hosts (`SWARM_PUBLIC_HOSTS`):
  the Caddy in front of the server passes its upstream's address as `Host`, which the
  first deploy found (every keyed device was refused through the public address until
  this was added).
- A proof replayed on another connection fails (another nonce). A device lured to a
  fake coordinator that relays the challenge signs the fake host, which the real
  coordinator refuses. Only then does `welcome` follow.
- Identity: a new device's id is derived from its key (`protocol::device_id`: the first
  16 bytes of the key's SHA-256 as a version-8 UUID), so nobody can claim it without the
  key. A device that already has an id (its reputation) sends it with its key once, and
  the coordinator binds the two on the first valid proof; from then on that id needs that
  key. A hello without a key is refused for an id bound to a key, or for a key-derived
  id; for any other id it still works, for the one release the migration allows.
- Keys: the agent keeps a PKCS#8 file (`0600`) in its state directory; the browser a
  non-extractable WebCrypto key in IndexedDB (a fresh key for the visit where IndexedDB
  is unavailable).

Checked: a protocol test of the ids and the signed message (the same vector in the
browser's tests); a coordinator test of a keyed simulated worker computing under its
key's id, and of refusals: a proof for another host, a proof from another connection, a
non-signature, work asked for before the proof, someone else's key-derived id, a
key-derived id without a key, and an id from before keys used without its key or with
another key once bound; agent tests of the key file (kept, `0600`, an earlier id kept);
browser tests of the hello's key and a proof verified with WebCrypto. Real runs on this
Mac against the development coordinator: Node running the browser's own key code
(welcomed; refused when signing another host); Chromium's worker page twice, once with
an id from before keys (bound to its new key, the same after a reload) and once as a new
browser (a key-derived id, the same after a reload); and the agent, new (a key-derived
id) and from before keys (its id bound to the key).

### L5. Private data inside the coordinator

**Built 27 December 2026: [0054](0054-private-data-sealed.md)**, for everything of a private
network rather than for jobs marked private, with a key per value.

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

**L3 and L8 as built (27 December):** in [spec 0057](0057-a-taken-over-server.md), with a hostile
server and bad certificates tried against the real agent. Pinning the certificate's key is left out,
with the reason there.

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

## Built (8 December 2026): step 1, the server side

What changed, and what it does not cover yet.

- **Plaintext refusal.** Without `SWARM_TLS_CERT` and `SWARM_TLS_KEY` the coordinator
  starts only on a loopback address; on any other it exits with the reason, unless
  `SWARM_ALLOW_PLAINTEXT=1` (logged as a warning). Its default address is now
  `127.0.0.1:7700`; development and the browser tests already used loopback.
- **Coordinator TLS.** With them it serves HTTPS and WSS itself, TLS 1.3 only, through
  `rustls` (ring at first; aws-lc-rs since 9 December, below); handshakes run in their own tasks with a 10 s limit, so one stalled
  client holds up no other. Session cookies are then always `Secure`. The chaos panel's
  cheaters connect over WSS to `localhost` and trust `SWARM_TLS_CA`.
- **`coordinator tls-init DIR [--owner UID:GID] NAME=HOST,... ...`** keeps a private CA
  (ECDSA P-256, ten years, may sign only leaf certificates) and issues every named
  certificate anew at each run (two years), keys mode 600 and given to the user the
  service runs as. In `compose.server.yaml` it is the one-shot `tls-init` service that
  every other waits for, writing to the `tls` volume.
- **Every hop of the server stack** is TLS 1.3 with those certificates, verified against
  the CA: Swarm's proxy (`https://:443`, published on `SWARM_PORT`) to the coordinator
  and to the site (a small HTTPS server around adapter-node's handler,
  `web/tls-server.js`), the coordinator and the backups to PostgreSQL
  (`sslmode=verify-full`; `pg_hba.conf` rejects any connection from the network
  without TLS). The proxy's plain port is published on `127.0.0.1` only
  (`SWARM_LOCAL_PORT`, 7781), for a Funnel or a browser on the same machine.
- **Edge (L1).** `front-proxy.caddy` accepts TLS 1.3 only and reaches Swarm's proxy over
  HTTPS, trusting the CA from a file (`just tls-ca`) and checking the name `proxy`.
  **(owner)** Paste the new block into the host's Caddy when deploying, at the same time:
  the old block speaks plain HTTP to a port that no longer does.
- **Production CSP** drops `ws:`: `connect-src 'self' wss:` in the built site;
  development keeps `ws:`.
- **Backups (L6).** Dumps are piped through `age` to `SWARM_BACKUP_RECIPIENT`, so no plain
  dump is written; `just deploy` stops until `just backup-key` has put the owner's public
  key on the server. `just backup-check` sends the private key over ssh's standard input;
  the check refuses a dump that is not encrypted.

Deployed 8 December 2026. Acceptance 2 (`testssl.sh`: TLS 1.3 only, no weak suites)
and 7 (no measurable loss of throughput with internal TLS) are measured in
[measurements.md](../measurements.md#encrypted-traffic-spec-0023); 1 and 4 are checked
by tests and on a test stack (above). Left from step 1: HSTS `includeSubDomains` (needs
our own domain); the Funnel container (`--profile public`) reaches the proxy over HTTPS
without checking its certificate (`https+insecure`), as Tailscale cannot be given our
CA. The capture (acceptance 4) runs in CI since 18 December: `scripts/capture-check.sh`
(`just capture-check`) starts the server stack, captures inside the proxy, the
coordinator, the site and PostgreSQL, sends a job, an API key and a cookie with random
marker values through the public port, and fails if any marker is in a capture; a
marker sent to the plain loopback port must be found, or the capture is not trusted.

## Decided (9 December 2026): aws-lc-rs, post-quantum key exchange inside

rustls 0.23.48 deprecated its *ring* provider ("no support for post-quantum
algorithms"), which stopped CI (`clippy -D warnings`) on the dependency update. Two
ways out: keep ring behind a narrow `#[allow(deprecated)]`, or move to rustls's
aws-lc-rs provider. **Moved to aws-lc-rs.**

- **It was already built.** reqwest's `rustls` feature pulls aws-lc-rs in, so every
  build (the coordinator's image, the agent on Windows, macOS and both Linux
  architectures, the packages) already compiled aws-lc-sys's C next to ring. The move
  adds no C build anywhere; it removes ring. A clean release build of the agent and
  the coordinator took the same time (93 s both ways on the dev laptop) and both
  binaries are about 0.5 MB smaller. The hybrid key exchange adds about 30–60 µs to a
  handshake, once per connection ([measurements](../measurements.md#encrypted-traffic-spec-0023)).
- **Post-quantum key exchange on every hop we terminate.** The coordinator, the
  workers' client (`sim-worker`, the agent) and the coordinator's database client
  (sqlx, now `tls-rustls-aws-lc-rs`) offer and prefer the hybrid X25519MLKEM768
  (rustls feature `prefer-post-quantum`, set explicitly: rustls 0.23.46 needs it, newer
  versions do it anyway). A client without it still gets X25519; TLS 1.2 is still
  refused. The proxy (Caddy 2.11, Go) and the site (Node 24, OpenSSL 3.5) already
  offer it, so those hops become post-quantum with the coordinator's change.
- **PostgreSQL** offers only classical groups by default (`ssl_groups` =
  `X25519:prime256v1`); `compose.server.yaml` now sets
  `ssl_groups=X25519MLKEM768:X25519:prime256v1`. Takes effect at the next deploy.
- ring is gone from the dependency graph (`cargo tree -i ring` prints nothing), so
  rustls has one provider again; the worker still names it when it installs the
  process default, so a dependency that switches ring back on cannot make it ambiguous.
- Keeping ring with an allow was rejected: it would keep a deprecated, classical-only
  provider in a spec whose point is encryption that holds up, to save a build step
  that every build already pays.

Checked by `tls::tests::prefers_post_quantum_key_exchange` (the workers' own client
gets X25519MLKEM768 from the coordinator, a classical client X25519),
`refuses_tls_12`, and `tests/tls.rs`; by hand, `openssl s_client -groups` against the
coordinator, the site's Node and PostgreSQL with and without `ssl_groups`, and the
coordinator starting against a PostgreSQL that allows nothing but X25519MLKEM768.

