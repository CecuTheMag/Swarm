# Тестване

Всичко по-долу се пуска от GitHub Actions при всяко качване (`.github/workflows/`).

| Какво | Команда | Брой към 31.12.2026 |
|---|---|---|
| Rust: модулни, свойствени и пълни сценарии със симулирани устройства и измамници | `cargo nextest run --workspace` | около 700 |
| Уеб: модулни тестове (Vitest) | `cd web && pnpm test:unit --run` | 307 |
| Браузър, от край до край (Playwright: Chromium с и без WebGPU, Firefox, WebKit) | `just e2e` | 280 |
| Статични проверки | `just check` | — |

Тестовете на координатора искат PostgreSQL (`docker compose up -d`). Тестовете на затворената
среда искат CPython за WebAssembly (`scripts/fetch-python-wasi.sh`, после
`SWARM_PYTHON_WASI=<папка>`); без него се пропускат.

Кой тест какво доказва: [tests/automated-suites.md](tests/automated-suites.md). Изпитвания на
истински компютри и телефони: [tests/](tests/). Измерени числа и метод:
[measurements.md](measurements.md). Още проверки: натоварване с `sim-worker`, отказ на части от
системата (`faults.yml`), шифрован трафик (`encrypted.yml`), живия сайт (`live.yml`),
възстановяване от резервно копие (`backups.yml`).
