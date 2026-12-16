# Работните правила, зададени от участника на асистента

Това е файлът с инструкции, който асистентът Claude Code чете в началото на всяка сесия (`CLAUDE.md` в папката на проекта). Участникът го е написал и допълвал с асистента. Не е част от хранилището. Приложен е без промени.

---

# Рояк (Swarm) — working rules

Local-only file (excluded via .git/info/exclude). Never commit it.

## Project
- Volunteer browser supercomputer (WebGPU) for НОИТ, category "Разпределени приложения". Full spec: README.md.
- Solo developer + me. I write the code; the owner reviews every diff.
- First competition: ~1–2 months from 2026-10-27 (target: mid/late Dec 2026).
- Scope: the full README vision — no cutting scope. Build order is still thin end-to-end slice first, then widen.
- Real domain + TLS for demos (WebGPU requires a secure context; judges join from phones).

## Stack
- Coordinator: Rust (tokio, axum, sqlx/PostgreSQL, Redis), WebSocket for workers, REST + OpenAPI for jobs.
- Reference kernels: Rust crate shared by coordinator (honeypot answers, tests) and WASM fallback (wasm-bindgen).
- Worker: TypeScript, WebGPU + WGSL in Web Workers, WASM fallback.
- Frontend: SvelteKit + ECharts (worker page, live dashboard, portals/consoles).
- Ops: Docker, k3s, GitHub Actions, Prometheus/Grafana, Unleash, MinIO.
- Tests: cargo test (+ property tests), Vitest, Playwright (WebGPU Chromium), k6, headless simulated workers.
- License: GPL-3.0.

## Dev environment
- Ports (77xx; the owner's other projects occupy 3000-3002, 5173/5174, 5433, 6380, 8000, 8080, 9000):
  coordinator 7700 · web dev 7701 · postgres 7732 · redis 7779 · unleash 7742 · prometheus 7790 · grafana 7791.
- `docker compose up -d` (core) / `docker compose --profile ops up -d` (monitoring + flags).
- Rust: `cargo build`, `cargo nextest run`, `cargo clippy --workspace --all-targets -- -D warnings`.
- Web (`web/`): `pnpm dev`, `pnpm check`, `pnpm lint`, `pnpm test:unit --run`.
- Headless Chromium has WebGPU only with `--enable-unsafe-webgpu --enable-features=Vulkan` (SwiftShader) — usable for CI kernel tests.
- Object storage: MinIO's community edition is in maintenance mode; pick an alternative (e.g. Garage, SeaweedFS) when needed.

## How we work
0. **Autonomous mode (owner's explicit rule):** don't ask for approval on design and specs. Consult for every implementation or commit — decide, build, test and commit. Work must be done flawlessly: every change verified (tests, clippy, check, runtime) before commit. Only stop for things that truly need the owner (sudo, accounts, money, domain/DNS, physical devices).
   Explanations come later: log every notable decision and "things to explain" in `REVIEW.md` (local-only, excluded) so we can walk through it together.
1. Short spec in `docs/specs/` before each feature: what, acceptance criteria, how it's verified.
2. `main` is always runnable. Small focused commits with clear messages (conventional style: `feat:`, `fix:`, `chore:`, `docs:`, `test:`).
3. Commit freely. Push to `origin` (github.com/CecuTheMag/Swarm) after a slice is green.
4. Coordinator logic (leases, retries, verification) gets tests in the same change.
5. Deterministic templates first (integer PRNG → exact-match quorum); float templates use tolerance/statistical checks.
6. Measured numbers go in `docs/measurements.md`; no unverified claims in competition docs.
7. Code, comments and identifiers in English; competition documents in Bulgarian.
8. Before showing the repo officially: rewrite README (drop catalog meta: evaluation score, "winning angle", ../../EVALUATION.md link).
