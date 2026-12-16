# Сесия Б06 — Разписание и училищни данни

**Сесия:** `king/8ab0ff4e` (04-07.11.2026)
**Spec:** 0012, 0013, 0014
**Commit SHA-ове:** `c691682`, `8f25b05`, `46b41b1`, `e0d44ad`, `7365536`, `e081fbf`

## Задача

Училищно разписание — най-голямата практическа полза за училищата. 40 паралелки × 30 учители × 5 дни = 600+ часа, с hard rules (clashes) и soft rules (gaps, uneven days).

## Вход

След изпитването в училищния кабинет (04.11.2026) — 13 компютъра, Intel i3 2011-2012. Участникът вижда: „всички тези компютри чакат — нека разпънат разписанието."

## Разговор (обобщение)

### Етап 1: Timetable model (05.11.2026)

Spec 0013: Exact integer cost, greedy start + late acceptance hill climbing.

**Cost function:**
- Hard: clashes (100), unavailable (100)
- Soft: class gaps (10), late start (30), subject excess (50), teacher excess (20), teacher gaps (5), uneven days (20)

**Algorithm:** SplitMix64 PRNG for deterministic search. Portfolio L = 10/20/50/100 (measured, not guessed). Greedy start + hill climbing.

**Verification:** Coordinator recomputes cost from `output`. Lazy device can't claim better timetable than real.

### Етап 2: School data (06.11.2026)

Spec 0014: Schools stored per network, versioned.

**CSV import:** `;` or `,` by header line, BOM, quotes, CRLF. Bulgarian/English header aliases. Nothing imported unless every row reads. Bad rows listed by line.

**Checks:** Problems (no valid timetable possible: class/teacher/room hours exceed week) block search. Warnings (soft rules that can't be met) don't.

**Namesakes:** Example school named teacher 13 same as teacher 1. Timetable page picks by name → merged two people. Fix: unique names, case/space-insensitive check, index-based selection.

### Етап 3: Pinned lessons (06.11.2026)

Spec 0015: Pin lessons to specific slots.

**Design:** Pins live on the lesson (`pinned: [{day, period}]`), not on single hours. Hours of one lesson are interchangeable. „First k hours of lesson at these k slots" is what school needs to say.

**Moving a pin:** Hard rule (`pins_moved`) — not refusal. Device that moves pin can't win. Search never moves them.

**Cost in WASM:** `tt_prepare`, `tt_timetable`, `tt_score` — same Rust code in WASM as coordinator. No drift.

### Етап 4: Live cost editor (06.11.2026)

**Feature:** Pick an hour, see cost change before move. Each cell says „+70" or „+1 конфл.".

**Edit belongs to job:** `timetable_edits` table, versioned like school (409 edits with who saved). Coordinator recomputes cost.

**Pinning UX:** Hand-pinned hours get 📌 pin by default (keeps them in „Търси отново"). School-pinned hours get 🔒 (can't move).

## Проверка

- Property tests: 3000 cases per property in release build
- E2e: Browser tests in Chromium, Firefox, WebKit
- Real data: Example schools with 40 classes, 1240 weekly hours
- Determinism: Same input → same output on all devices

## Бележки

- **Why integer cost?** f64 `exp` differs between native libm and WebAssembly. Integer cost → exact comparison.
- **Portfolio sizing:** Measured on school data. L500-5000 bad at unit budgets. L10/20/50/100 optimal per measured constraints.
- **Search scope:** 2M iterations per unit on „Нормално" mode. Phone takes ~2-4s per unit.
