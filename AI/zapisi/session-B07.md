# Сесия Б07 — Тестове, натоварване и измервания

**Сесия:** `mac/01bbc5b2` (13.11.2026) → `mac/bc310da7` (28.11.2026) → `king/01ee6a57` (28.11.2026) → `mac/f9d01da7` (08-15.12.2026)
**Spec:** 0006, 0008, 0019, 0026
**Commit SHA-ове:** `e8d69d7`, `608378a`, `5e3ae4b`, `479e693`, `0ab70cf`, `ee91338`

## Задача

Тестова покривка и измервания — всичко, което влиза в документите, трябва да е измерено, не угадано.

## Вход

Spec 0026: 12-hour soak test. Jury-то иска доказателства: „изпитано ли е на истински компютри?"

## Разговор (обобщение)

### Етап 1: Load generator (30.10.2026)

Spec 0006: Load test with sim-worker, not k6.

**Decision:** sim-worker computes real results → verification stays on. `--connect-to` dials public relay IP while TLS uses host name. Needed because tailnet resolves to 100.x, skips Funnel.

**Measurements:**
- Coordinator: 508→841 results/s from 10 to 1000 workers. Ceiling = job row lock, not CPU.
- Funnel: median 534 KB/s vs 18.2 MB/s direct. 30 phones need ~2 MB/s tile uploads → Funnel can't carry demo.

**Honeypot bug:** Known answers from ANY finished job, sent with today's kernel hash. After kernel change, old honeypots return wrong answers → ban honest devices. Fix: `SELECT honeypot WHERE template_sha256 = $1`.

### Етап 2: CI reliability (06.11.2026)

**Browser job took an hour:** Ubuntu Azure package mirror stalled 35min. Fix: browsers cached by Playwright version, apt timeouts 20s with 5 retries, 15min cap on install step.

**Failed runs left nothing:** Upload pointed at `playwright-report` (CI reporter never writes). Fix: `test-results` with trace of each failure.

**Sign-in ~1s in test:** Debug build, Argon2 unoptimized (22× slower than release). Fix: Argon2 and Blake2 optimized in debug builds too → 45ms.

### Етап 3: 12-hour soak test (12.12.2026)

Spec 0026: 5 computers, 12 hours, continuous load.

**Results:**
- 200,405 units processed
- 359/360 tasks completed (1 failed: game took King's VRAM → agent reported failure → coordinator retried 8× → fixed: load failure = unfit)
- 8/8 cheaters banned in ≤12s
- 0 honest bans, 0 overdue leases
- Coordinator memory: +5MB/h under side-test load → found: list nobody cleaned → fixed, flat after
- Disk: 1.1GB render burst → switched to π

**Side test:** ThinkPad + office PC at 100% in private network. 411,732 units, 0 disagreements.

### Етап 4: Measurement standards (28.11.2026)

**Rule:** Числото влиза в документите само след реално измерване.

**Measuring tool:** `scripts/split-spike/measure.py` — llama-server HTTP API, 20 fixed prompts, greedy, 1/4/16 streams. Records tok/s, load time, every answer's tokens.

**Comparison:** `compare.py` gives share of tokens identical to reference, per prompt.

## Проверка

- Rust: 420+ tests (nextest), property tests, CI on every push
- Browser: 166 unit tests (Vitest) + e2e (Playwright) in 3 engines
- Load: 1000 sim-workers, ~1000 results/s
- Soak: 200k+ units, 12 hours, 8/8 cheaters caught
- All numbers in `docs/measurements.md` verified against source

## Бележки

- **Why cargo test vs nextest?** sqlx gives each test binary 20 connections total. Test with live coordinator holds up to 5 for 10-30s. With 20 threads, late tests wait >30s. Fix: `RUST_TEST_THREADS=4` in `.cargo/config.toml`. 19s vs 34s.
- **Pause tests:** Pause waits for unit in hand (spec 0007). Tests wait up to `UNIT_TIMEOUT` (60s).
- **CI regression from cedaadb:** Waiting inside session loop delayed close detection (render e2e). Fixed: parked requests in select!.
