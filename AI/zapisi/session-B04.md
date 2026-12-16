# Сесия Б04 — Desktop агент + tray

**Сесия:** `king/d1adfe83` (07.12.2026) → `mac/f9d01da7` (08-15.12.2026)
**Spec:** 0022, 0030, 0031, 0032
**Commit SHA-ове:** `ab9d451`, `ea74944`, `19f5e4f`, `ae76542`, `f8a152a`

## Задача

Desktop приложение за компютрите в кабинета — не браузър, а native app. Трябва да:
1. Инсталира без admin права (MSI per-user, .deb/.rpm)
2. Работи като service (launchd, systemd, Windows task)
3. Изчислява когато компютърът е idle
4. Поддържа AI модели (Qwen4 на RTX)
5. Има coding agent интерфейс

## Вход

След второто място на НЕТИТ, журито иска: „приложение за компютрите, не само браузър."

## Разговор (обобщение)

### Етап 1: Agent structure (08.12.2026)

Spec 0022: Native agent.

**Архитектура:** `worker-core` + `Engine` trait. sim-worker и agent-ът се различават само в изчислението на единица. Loop-ът работи с `JoinSet` за паралелно изчисление. Heartbeat-ите покриват units, които все още се изчисляват.

**Slots:** 8 max (protocol `MAX_LEASES_PER_WORKER`). Power = duty cycle per slot. π units take GPU if free, else CPU core (same bits).

**Pinned by hash:** Old agents refuse units if kernels changed — shows as failing, not computing stale.

### Етап 2: Service management (08.12.2026)

**macOS:** launchd agent `swarm-agent` — Background priority, Nice 19. `launchctl bootstrap` waits for launchd to let go before install.

**Linux:** systemd user unit — `Nice=19` + `IOSchedulingClass=idle`. Starts with session. `loginctl enable-linger` for boot start.

**Windows:** Task Scheduler — `InteractiveToken`, `RestartOnFailure 3×`, priority 7.

**Uninstall:** `swarm-agent uninstall` — removes service, state dir, executable. MSI custom action.

### Етап 3: Idle detection (08-10.12.2026)

**macOS:** `user-idle` — no input for `--idle-minutes` AND other programs <10% CPU (whole CPU minus agent's own, via sysinfo).

**Windows:** QUNS state — „QuietUserNotificationState" from WinRT.

**Linux:** logind `IdleHint` via `loginctl`. If can't read: computes at low priority, warns once.

**Full-screen detection:** macOS display-sleep assertion (covers windowed video, games, calls). Windows QUNS. Linux idle inhibitor. Risk: film stutters GPU — idle rule alone would let GPU start.

### Етап 4: Tray icon (10.12.2026)

**Decision:** Separate `swarm-tray` binary over status page. Tauri means WebKitGTK for 6 menu items — tray uses `tao` event loop + `ksni` (Linux). No GTK dependency.

**Power as live setting:** `Options.power: Option<Arc<AtomicU32>>`, `POST /power`, kept in `<state>/power`. Saved value wins over `--power` across restarts.

### Етап 5: Desktop app (14.12.2026)

Spec 0030: Tauri 2 + Svelte. Reuses web/src/app.css, Icon, Logo through `$web` alias.

**App talks to agent:** Only through `127.0.0.1:7710` API. Rust HTTP client. No CORS opened.

**Coding agent in app:** `coder.ts` (TS), tools in Rust (workspace.rs). Paths confined to project folders (canonicalize + link check). Commands via /bin/sh, 120s limit, 64KB output, stoppable. Undo keeps before-text per file, index-based.

**Modes:** Питай (asks before write), Редакции (commands only), Авто.

## Проверка

- Rust: 319+ tests, clippy clean
- Packages: .deb/.rpm (x86_64 + aarch64), macOS universal .pkg, Windows per-user .msi
- CI: Linux x86_64 + arm64, Windows per-user install/remove, macOS pkg build
- Real model: 51 tests pass, 8 tests pass in 51s on real Qwen4 model

## Бележки

- **No protocol version bump for telemetry:** Coordinator rejects other versions — browsers would disconnect. Telemetry is optional extra message.
- **Only with `--join`:** Volunteer home usage patterns never reach server.
- **Report defaults:** 08-15, school days, last 14 days, network timezone. Any member can see it.
- **WiX pinned at 5.0.2:** v6+ carries Open Source Maintenance Fee EULA.
