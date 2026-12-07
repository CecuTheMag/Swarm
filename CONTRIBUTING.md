# Contributing to Рояк (Swarm)

Thank you for looking. Рояк is a volunteer supercomputer made of browsers (and, soon, a
native agent), built for schools. Contributions of all sizes are welcome: a bug report, a
fixed typo in the Bulgarian text, a new kernel, a test.

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). To report a
security problem, follow [SECURITY.md](SECURITY.md) instead of opening an issue.

## Before you start

- **Bugs:** open an issue with the steps to reproduce. For anything involving a device,
  say which browser and operating system.
- **Features:** open an issue first, or read the [roadmap](docs/roadmap.md) and the
  [specs](docs/specs/). Every feature has a short spec (what, acceptance criteria, how it is
  verified) before code; a change that arrives with the spec is the easiest to review.
- **Small fixes** (typos, docs, an obvious bug) can go straight to a pull request.

## Set up

You need Docker, Rust (the version is pinned in `rust-toolchain.toml`), Node with
[pnpm](https://pnpm.io), and [`just`](https://github.com/casey/just).

```bash
cp .env.example .env
docker compose up -d      # PostgreSQL and Redis
just coordinator          # the coordinator, port 7700
just web                  # the site, port 7701
just sim 4                # four simulated devices, to have something to compute
```

Development ports are all in the 77xx range so they do not collide with other projects:
coordinator 7700, web 7701, PostgreSQL 7732, Redis 7779.

WebGPU needs a secure context. `localhost` counts; a phone on your network does not, so
see [docs/tests/lab-session.md](docs/tests/lab-session.md) for sharing a dev server over
HTTPS.

## Before you open a pull request

```bash
just check
```

runs what CI runs: `cargo fmt --check`, `cargo clippy -- -D warnings`, the Rust tests
(many use a real PostgreSQL, which `docker compose up -d` provides), and in `web/` the
type check, lint and unit tests. Browser tests (Playwright, with and without WebGPU, Firefox
and WebKit) run with `just e2e`; see [docs/tests](docs/tests/).

Rules the project keeps:

- **Tests ship with the change.** Coordinator logic (leases, retries, verification) in
  particular gets tests in the same pull request.
- **Deterministic first.** Integer templates are compared exactly; float templates need an
  explicit tolerance or a statistical check, and the reason written down.
- **Known code only.** A device runs a kernel or model whose hash it has checked; do not add
  a path that runs whatever a job supplies.
- **No unverified claims.** A number in the docs comes from
  [docs/measurements.md](docs/measurements.md) with its method.
- **Generated files stay generated.** The TypeScript protocol bindings come from the Rust
  types (`ts-rs`); CI fails if they are out of date.
- `unsafe` code is forbidden in this workspace.

## Style

- Code, comments and identifiers are in **English**. User-facing text and the competition
  documents are in **Bulgarian**; keep that split.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org): `feat:`, `fix:`,
  `docs:`, `test:`, `chore:`, with a short imperative subject and, when the reason is not
  obvious, a body explaining why.
- Small, focused pull requests. `main` always builds and passes.

## Licence

Рояк is free software under the [GPL-3.0](LICENSE). By contributing you agree that your
contribution is licensed under the same terms.
