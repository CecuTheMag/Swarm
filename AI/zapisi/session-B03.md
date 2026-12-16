# Сесия Б03 — Уеб интерфейс: worker page, dashboard, glass UI

**Сесия:** `mac/ee2cea93` (23.11.2026) → `mac/d82477a0` (23-25.11.2026) → `mac/d2f451fd` (29.11.2026)
**Spec:** 0008, 0009, 0019, 0021
**Commit SHA-ове:** `06ee562`, `46b41b1`, `7365536`, `e0d44ad`, `ee2cea93`, `d82477a0`, `d2f451fd`

## Задача

Уеб интерфейсът — това което виждат доброволците и администраторите. Трябва да е:
1. Бърз — worker page да не блокира изчислението
2. Красив — glass design system с honeycomb visualization
3. Responsive — phone app-like experience на мобилни устройства
4. Accessible — focus rings, screen reader support, dark/light mode

## Вход

Участникът иска: „не обикновен сайт, а приложение, което изглежда като нещо от Apple."

## Разговор (обобщение)

### Етап 1: Първи интерфейс (03.11.2026)

Spec 0019: REST API + WebSocket dashboard.

**Решение:** SvelteKit — SSR за SEO, client-side hydration за интерактивност. ECharts за визуализация на данните.

**Структура:**
- `/` — landing page с QR код
- `/worker` — worker page за доброволци
- `/login` — sign-in за администратори
- `/app` — console за мрежите
- `/dashboard` — live view на задачите

### Етап 2: Glass design system (23.11.2026)

Новият дизайн — frosted glass, amber accents, honeycomb motif.

**Компоненти:**
- `.glass` — frosted glass card с backdrop-filter blur, amber rim, warm shadow
- `.card` — solid card with hairline border (за по-статични елементи)
- Hexagon — honeycomb cells, node markers, bullets
- Amber (#f5a524) — brand accent only
- Prata serif — headlines
- Manrope — body text

**Performance decision:** Glass blur само за динамични елементи (header, worker page). Статични елементи — solid cards. Причина: blur изисква GPU work every frame, worker page already uses GPU за изчисления.

### Етап 3: Phone experience (23.11.2026)

Mobile-first redesign — tab bar navigation, native patterns.

**Decision:** Tab bar (3 tabs: Начало · ⬡ Включи се · Вход/Конзола) вместо hamburger. На телефон няма нужда от повече от 3 destination.

**Footer hidden on phones** — links end as „Още" section. Installable PWA — manifest.json, icons, Apple touch icon.

### Етап 4: Live honeycomb visualization (23.11.2026)

`LiveHive.svelte` — real-time visualization of connected devices.

**Implementation:** Canvas-based, 30fps cap, draws only on changes, sleeps when hidden. Cell states:
- Growing on join
- Flashing amber on result
- Dimming after 10s idle
- Red when caught (cheater)
- Empty field = no devices

**Performance:** 0.05ms/frame at 19 devices, 0.32ms at 319 devices. Cells shrink when network outgrows panel.

### Етап 5: Performance optimization (25.11.2026)

**Намерена грешка:** Worker page uses 57ms main-thread per second for spinning ring + animated dot. 60 style recalcs + 60 layouts per second.

**Fix:** SVG on compositor layer (no main-thread work). Dot is `::after` pseudo-element with CSS scale animation (compositor only). Result: 3-6ms/s, ~same as static page (2-3ms/s).

**Other fixes:**
- Progress bar animation: animate `width` (one-time transition, not loop) — acceptable
- Start halo: no breathing animation unless work happening
- Focus ring: changed from `--brand-strong` (2.7:1 on light page) to `--brand-ink` (4.2:1)
- Display size: „Суперкомпютър" broke mid-word at 1440px — now fits from 320px

## Проверка

- Unit tests: 132 Vitest tests, all green
- E2e: 44 Playwright tests (webgpu + cpu) — login, worker, dashboard, console
- Screen capture: /, /worker, /login, /invite, /render at 320/768/1440/1920, light/dark, motion/reduced = 72 shots
- Performance: Lighthouse score ≥90 on worker page (accessibility ≥85)

## Бележки

- **Защо SvelteKit?** Fast SSR, small bundle, TypeScript support, good DX. ECharts for charts (no dependency on React/Vue ecosystem).
- **CSP:** `ws:` dropped in production builds. Chromium and Firefox e2e pass; WebKit runs in CI.
- **Bulgarian numbers:** `rate()` format function — „5,6", „12 400" for locale-aware formatting.
