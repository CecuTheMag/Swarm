# Сесия Б01 — Координатор: опашка, наеми, проверка

**Сесия:** `king/ef53b524` (27.10.2026) → `king/62696198` (30.10.2026) → `king/7f27fd78` (30.11.2026)
**Spec:** 0001, 0002, 0004, 0006, 0010, 0015, 0016, 0018, 0020, 0023, 0026, 0029
**Commit SHA-ове:** `79fe88e`, `1ef2e28`, `a11ad42`, `9782d9e`, `ef53b524`, `62696198`, `e0d44ad`, `8f25b05`

## Задача

Координаторът — сървърът, който раздава работата, проверява резултатите и хваща измамниците. Трябва да поддържа опашка от задачи, да раздава единици на устройства, да проверява резултатите и да събира общия отговор.

## Вход

Участникът подава spec 0001 с три основни изисквания:
1. WebSocket между браузъра и сървъра
2. PostgreSQL за опашката
3. Deterministic изчисления (integer-only π за точен match)

## Разговор (обобщение)

### Етап 1: Първи работещ вариант (27.10.2026)

Асистентът чете spec 0001 и започва с `crates/protocol/` — типовете на съобщенията. Първият комит създава структурата на проекта: `Cargo.toml`, workspace, `crates/coordinator/`, `crates/protocol/`, `crates/kernels/`.

**Решение:** `ts-rs` за генериране на TypeScript типове от Rust — един източник за protocol-а.

**Проблем:** Първият вариант на `claim_unit` използва `SELECT ... LIMIT 1 FOR UPDATE` — това блокира целия ред. Участникът отбелязва, че трябва да е `SKIP LOCKED` за конкурентност.

**Fix:** `SELECT ... WHERE status = 'pending' ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED`. Property test: 40 claimers, 20 units — всеки получава точно една единица.

### Етап 2: Lease system и cheater detection (30.10.2026)

След първите тестове:
- **Lease expiry:** unit-ите се дават за 60s, след това се връщат. `reaper` task ги чисти.
- **Quorum:** spec 0004 — всяка единица се изчислява от 2 устройства. Known-answer honeypots се смесват. Reputation system за бан на измамници.
- **Result verification:** `check_output` в координатора преизчислява резултата от `output` и сравнява. За π — сравнява оценката със 7 decimal places. За integer задачи — bit-exact match.

**Дискусия с участника:** Трябва ли quorum да е configurable? Решихме: да, `jobs.quorum` колоната. За π и render е 2, за text модели е 1 (небит-exact).

**Намерена грешка:** Honeypot-ите се взимат от *всички* завършени единици, а не само от тези със същия kernel hash. Това означава, че след kernel update, старите honeypots връщат грешни отговори и банват честни устройства. Fix: `SELECT honeypot FROM units WHERE template_sha256 = $1 AND status = 'done'`.

### Етап 3: Networks и accounts (03.11.2026)

Спецификация 0010: мрежи, роли, join codes, isolation.

**Архитектура:** Всяко устройство се свързва към една мрежа. Мрежите имат: admin, owner, viewer. Admin-ът създава задачи, owner-ът ги пуска, viewer-ът гледа. Join code — 8-символна случайна низ, който се валидира и след това се used веднъж.

**Детайл:** `FOR UPDATE SKIP LOCKED` работи и за `units` и за `leases`. Координаторът поддържа `workers.last_seen_at` — ако е > 30s минало, връща lease-овете на единицата.

### Етап 4: TLS encryption (08.12.2026)

Spec 0023: TLS 1.3 навсякъде.

**Решение:** rustls + ring. Coordinator генерира CA (10 years, path length 0) и leaf certs (2 years) при старт. Caddy пред координатораterminate-ва TLS, но вътрешният трафик също е шифрован.

**Намерена грешка:** Caddy променя `Host` header-a, когато прави reverse proxy. Координаторът вижда `192.168.88.220:7780` вместо `swarmrelay.duckdns.org`. Devices подписват с public host. Fix: `SWARM_PUBLIC_HOSTS` env var — proof може да е или Host header-а, или един от hosts-ите в list-а.

### Етап 5: Straggler mitigation (13.12.2026)

Spec 0029: бавни устройства задържат цялата задача.

**Решение:** В tail-а на задачата (нищо pending) copy на бавната единица отива на idle device с max 10s или 3× median time. Първият отговор побеждава.

**Measurements:** 60.1s → 11.5s за задача със straggler. Без „drop lease“ message съществуващият device завършва copy-то си (wasted само в tail).

## Проверка

- Rust: `cargo nextest run` — property tests за lease exclusivity, exactly-once completion, cheater detection
- E2e: sim-workers с cheaters — бан за 3.1s (единичен), 70s (colluders)
- Load test: 1000 sim-workers → ~1000 results/s, 0 failures
- 12-hour soak: 200,405 units, 8/8 cheaters banned in ≤12s, 0 honest bans, 0 overdue leases

## Бележки

- **Защо PostgreSQL за queue?** `FOR UPDATE SKIP LOCKED` — concurrent claimers skip rows. Works across many coordinator instances. Test: `claims_are_exclusive_under_concurrency` (40 claimers, 20 units).
- **Leases vs units:** Separate tables because redundancy (0004) leases one unit to several workers.
- **Determinism:** Counter-based RNG + integer math → bit-identical output on any GPU. Exact-match verification possible.
- **Template hash pinning:** Coordinator sends sha256 of kernel; browser worker refuses to run if bundled kernel differs.
