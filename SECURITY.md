# Security policy

Рояк (Swarm) runs code on other people's devices and checks what they send back, so
security reports are welcome and taken seriously.

## Reporting a vulnerability

**Please do not open a public issue for a vulnerability.**

- Preferred: [report it privately on GitHub](https://github.com/CecuTheMag/Swarm/security/advisories/new).
- Or email **magcecu@gmail.com** with "Swarm security" in the subject.

Include what you found, how to reproduce it (a request, a message, a job, a script), which
version or commit, and what an attacker gains. A proof of concept against a local
instance is ideal.

Please do not test against the public server (`swarmrelay.duckdns.org`) in ways that
disturb its other users: no floods, no data you do not own. Run your own coordinator
instead (see the [README](README.md)); it takes a few minutes.

## What to expect

This is a small project with one maintainer, so these are intentions, not a contract:

- an acknowledgement within 7 days;
- a first assessment (accepted, needs more information, or not a vulnerability) within 14 days;
- a fix or a mitigation as soon as it can be made safely, and credit to you in the release
  notes if you want it.

## Scope

In scope: the coordinator (`crates/coordinator`), the worker protocol, the verification
and reputation logic, accounts and sessions, the web app (`web/`), the program sandbox
(`crates/programs`), and the deployment files in `deploy/`.

Of particular interest:

- a way to get a wrong result accepted without being caught (see
  [spec 0004](docs/specs/0004-verification.md));
- running code on a device that was not approved, or escaping the program sandbox
  ([spec 0012](docs/specs/0012-programs.md));
- reading or changing another network's jobs, devices or data;
- authentication, session and API key flaws, and denial of service of the coordinator by
  a single client.

Out of scope: findings that need physical access to a device, volunteers' own devices
being slow or going offline, social engineering, and automated scanner output without a
demonstrated impact.

## Known limits

The [threat model](docs/competition/threat-model.md) lists the protections and, honestly,
what is not solved. Transport encryption between the coordinator's components, encryption
at rest and device keys are planned in
[spec 0023](docs/specs/0023-encrypted-traffic.md) and are **not yet in place**; the public
site itself is served over HTTPS.

## Supported versions

Only the latest release and the `main` branch receive fixes.

## Dependencies

[`cargo audit`](https://github.com/rustsec/rustsec) and `pnpm audit` run on every push and
every night ([workflow](.github/workflows/audit.yml)), and fixes for advisories are
released as soon as they are published.
