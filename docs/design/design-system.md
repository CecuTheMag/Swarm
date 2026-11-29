# Design system

How the Рояк web app looks and moves. Everything lives in `web/src/app.css` (tokens and
components) and `web/src/lib/ui/` (logo, icons, motion); pages only lay these out.

## Principles

- **For people without a technical background.** One obvious action per screen, plain
  Bulgarian, the same word for the same thing everywhere („части“ for units of work,
  „устройство“ for any device, „Включи се“ to join, „Спри“ to stop).
- **A hive, at night.** Warm propolis black (or beeswax paper in the light theme), one
  brand colour — honey — and the hexagon as the only shape motif: cells, marks, dots,
  status, the loading spinner. Large editorial type.
- **Alive, never busy.** The page reacts to the visitor (light under the pointer, waves,
  sparks) and shows real activity as it happens; nothing invents activity, and nothing
  costs frames while nothing changes.
- **Glass with a purpose.** Frosted panels only where something floats over moving
  content; solid surfaces where blur is missing or the user asks for less transparency.
- **Motion that settles.** Ease-outs for arrivals; a gentle spring only for small
  playful objects (the mark, the tab bar's light, a sealed cell). All of it stops for
  `prefers-reduced-motion`.

## Redesign „Нощен кошер“ (2026-11-29)

Supersedes, where they conflict, the brief of 2026-11-23 below („no gradient text“,
„no springs“, „kickers removed“, Inter, system-only theme).

**Themes.** Every colour token is a `light-dark()` pair; `:root` follows the system,
`[data-theme]` on `<html>` (the header's switch, stored as `swarm-theme` and applied by
`app.html` before the first paint) forces one, `.theme-dark` forces dark for the
projector. Canvas code resolves tokens through a probe element (`resolveColor` in
`#lib/ui/theme.svelte.ts`) because `getPropertyValue` returns the unresolved pair.

**Type.** Geologica Variable for headings and interface (`SHRP` 60–100 gives
hexagon-cut terminals; with `lang="bg"` it uses Bulgarian letterforms), Literata italic
for one accent word per heading (`.serif`, sometimes `.honey-text`), JetBrains Mono
for labels, kickers (`.eyebrow`: numbered „01 — …“ on the home page), table heads and
instrument readouts. The hero title is sized to its column (`min(4.35rem, 10.4cqi)`)
so „Суперкомпютър“ never breaks.

**Shell.** `HiveBackdrop` (CSS only: comb hairlines, a lantern and honey-lit comb under
the mouse, a slow drift on touch screens, scroll parallax, grain; a click on empty page
or a `swarm:pulse` event sends a wave). Header: glass pill that tightens on scroll, a
pill gliding under the hovered link, a honey thread showing scroll progress (scroll-
driven animation where supported), the theme switch. Footer: statement, columns,
giant outlined wordmark. Phone tab bar: a pool of light gliding to the current tab, a
patrolling honey ring around the raised cell, light haptics on Android.

**Home.** Instrument panel around the live field (corner marks, live clock, legend);
the coordinator is the queen cell in the middle and each returned result flies to it
as a spark; hover names the device kind and its parts, a click sends a wave. Rolling
counters (`Num.svelte`), a honey line through the steps, a small working picture per
use (the π card shows the estimate its own seeded points give), a verdict log that
plays when seen, a rosette of the organisation features, the lab clock for schools.

**Worker.** The control is a hexagon cell. Working, it fills with honey one tenth per
accepted part; ten seal a cell in „Вашата пита“. Waves from the cell are throttled
(2.5 s, 0.8 s for a sealed cell) so a fast device does not keep the page repainting.
The orbit of six bees turns as one compositor layer at one speed.

**Secrets** (`#lib/ui/secrets.svelte.ts`, `Bees.svelte`, `Toasts.svelte`): six hidden
delights, none of which changes what the site does — the Konami code, typed „bzz“/
„жжж“/„рояк“/„swarm“, seven taps on the mark, the honeyed cell in the footer's comb, any
404 page, holding the footer wordmark or the tab bar's cell. Progress is kept per
browser; all six make the mark glow. Keys are ignored inside fields.

**Motion rules now.** Continuous animation only on `transform`, `opacity` or a
registered custom property, and only where it shows something live or is small and
decorative (the shimmer across the hive, the ring in the tab bar); the canvases (hive,
bees) draw only while something changes. Reduced motion: no backdrop drift or waves,
no sparks, no shimmer, no bees, counters show their value at once.

## Refinement brief (2026-11-23)

The same product, finished more carefully. Nothing here replaces the look; it removes
what does not explain something and makes what is left exact.

**Stays.** Honey amber as the only brand colour, the neutral surfaces, frosted glass, the
ambient light and the faint honeycomb, Inter Variable, light and dark following the
system, `.theme-dark` for the projector, every token name, every route, all copy and
terms („части“, „устройство“, „Включи се“, „Спри“), the protection defaults of spec 0007.

**Refined.**

- *Depth: three levels, one rule each.* Page (background, ambient light). Card: a solid
  surface with a hairline border and a small shadow, for content that sits on the page.
  Glass: blur, highlight and the larger shadow, only for layers that float over moving
  content (the sticky header, the phone menu, the hero's live field). Cards no longer
  blur: it explained nothing and cost the GPU on the worker page, where it matters
  most. The worker's console is a card too: its ring turns, and blur behind moving
  content would be redrawn every frame.
- *Type.* Tracking no tighter than −0.04 em; heading sizes step clearly (display, 2xl,
  xl, lg); every counter uses tabular numerals so live numbers do not jitter; numbers
  are written the Bulgarian way (`5,6`, `1 000`).
- *Colour.* Amber and neutrals carry the interface; red, green and blue appear only for
  status. Device kinds on the projector and the home field are told apart by amber
  weight (solid, light, neutral), not by extra hues. No gradient text.
- *Home page.* The section kickers above headings go: the headings carry themselves.
  Fewer boxes: the three steps read as a sequence, the organisation features as a
  list; cards stay for the three kinds of work. Icon tiles become small inline icons.
  Cards that are not links no longer lift on hover.
- *The honeycomb is live.* The hero's field shows the real network from the live
  dashboard stream: a cell appears when a device joins, lights when that device
  returns finished work, dims when it has been idle for ten seconds, fades out when it
  leaves and turns red if it is caught cheating. Empty cells are room for more. No
  invented activity: with no devices the field is empty and says so.
- *Browser surfaces.* Focus ring, caret, selection and scrollbars take the palette; the
  focus ring meets 3:1 against the page in both themes.

**Motion rules.**

1. Every motion explains feedback, state or continuity. Nothing loops unless it shows
   that work is happening right now.
2. Curves settle: `--ease` (strong ease-out) for arrivals and feedback, `--ease-in-out`
   for things moving on screen. No overshoot anywhere: no springs that bounce, no
   scale past 1.
3. Durations: press 120–160 ms, state changes `--fast`/`--base`, entrances `--slow`.
   Exits are faster than entrances. Reveal on scroll moves 12 px, not 24.
4. Only `transform` and `opacity` animate continuously (they run on the compositor).
   Width, shadows and colours may transition once on a state change, never in a loop.
5. The live field is the one authored moment, on the home page only. It draws to one
   canvas, at most 30 frames per second, only while something is changing, and stops
   when the tab is hidden or the field is off screen. Its frame cost is measured.
6. The worker page stays light while a device computes: no canvas, no blur behind
   moving content, and its two loops (the turning ring, the live dot) run on the
   compositor.
7. `prefers-reduced-motion`: the same information, static. The field draws each state
   directly (active cells full, idle cells dim) without flashes or fades; the ring
   shows its arc without turning; reveals are off.

**Per page.**

| Page | Changes |
|---|---|
| Home (`/`) | Live field in the hero; solid accent instead of gradient text; kickers removed; steps as a sequence, features as a list; inline icons; Bulgarian number format |
| Worker (`/worker`) | Cards solid; ring turns on the compositor; consent text one step larger; counters tabular |
| Login, invite | Shared focus, field and card refinements only |
| Projector (`/render/…`, `…/live`) | Swarm map without bounce or glyph icons, amber-weight device kinds, tabular counters; still fits 1920×1080 and 1600×900 |
| Console (`/app/…`) | Inherits the token, card and focus refinements |

## Phone experience: „Рояк в джоба“ (2026-11-23)

On a phone Рояк is an app, not a shrunken website. Below 761 px the same routes, copy
and data take native forms; from 761 px up nothing changes.

**Why.** The phone page was a 12-screen document (8 000 px at 320 px): text stacked in
one rhythm, the live swarm squeezed into a card, navigation behind a hamburger. Judges
and volunteers meet Рояк on a phone first, from a QR code.

**The idea.** The swarm is the screen. The phone shows the network itself, edge to
edge, and one thumb-reach action: join it. Everything else is a gesture away, not a
scroll away.

**Shell.**
- *Tab bar* at the bottom, floating over content (glass: it is a layer over moving
  content), clear of the home indicator: Начало · **Включи се** · Вход (Конзола when
  signed in). The middle tab is a raised amber hexagon with the power glyph, the
  product's one action, where the thumb rests. The top bar keeps only the mark.
- No hamburger, no footer on phones; the footer's links live in a list at the end of
  the home page.
- Large titles: each page opens with its title at display size, left aligned, like a
  native screen.

**Patterns, chosen per content, not one rhythm for all.**
- *Full-bleed live field* — the home hero: the honeycomb fills the first screen, with
  the live device count large over it.
- *Swipe rails* (scroll-snap, the next card peeking) for sequences and sets meant to be
  browsed: the measured figures, the three steps, the three kinds of work.
- *Grouped lists* (inset, hairline-separated rows, like system settings) for options
  and facts: the worker's settings and figures, organisation features, „Още“ links.
- *Expanding rows* (`<details>`) where the title is enough at a glance and the
  explanation is there on a tap: the six safety promises.
- *Switches* instead of checkboxes for on/off settings.

**Motion.** Press feedback on every tappable row and tab (scale 0.97, `--press`).
Rails scroll natively (momentum, snap); nothing animates on its own. Expanding rows
open with the browser's native disclosure. Reduced motion changes nothing here
because nothing here moves by itself.

**Constraints kept.** All copy and terms, every number from measurements or live state,
the 44 px targets and 16 px inputs, focus rings, landmarks, the worker page's light
weight (no blur behind the ring, no canvas), no horizontal page scroll (rails scroll
inside themselves).

## Tokens

| Group | Tokens | Notes |
|---|---|---|
| Brand | `--brand`, `--brand-strong`, `--brand-ink`, `--brand-soft`, `--on-brand` | Fills carry `--on-brand` text; amber text uses `--brand-ink` (5.8:1 on light) |
| Neutrals | `--bg`, `--bg-elevated`, `--text`, `--muted`, `--faint`, `--border`, `--border-strong` | `--faint` is the smallest allowed contrast for text (≥ 4.5:1) |
| Glass | `--glass`, `--glass-strong`, `--glass-border`, `--glass-highlight`, `--glass-blur` | |
| Semantic | `--ok`, `--bad`, `--info` and their `-soft` fills, `--on-bad` | |
| Type | `--font` (Geologica Variable), `--font-serif` (Literata italic), `--font-mono` (JetBrains Mono), `--text-xs` … `--text-display` | Self-hosted, Cyrillic. Body 17 px; display up to −0.045 em; `.tnum` for counters |
| Space | `--s-1` … `--s-10` (4 px steps), `--gutter`, `--page` | |
| Shape | `--radius-sm` 10, `--radius` 16, `--radius-lg` 22, `--radius-xl` 30, `--pill`, `--hex` (clip path) | |
| Comb | `--comb-line`, `--comb-lit`, `--brand-glow`, `--brand-deep`, `--fill`, `--fill-strong`, `--surface-2` | Backdrop lines, lit cells, glows, neutral fills |
| Depth | `--shadow-sm`, `--shadow`, `--shadow-lg` | |
| Motion | `--ease`, `--ease-in-out`, `--spring`; `--press` 120, `--fast` 160, `--base` 280, `--slow` 560, `--slower` 900 ms | `--press` is for press feedback; `--spring` only for small playful objects |

### Value changes (2026-11-23)

| Token or rule | Was | Now | Why |
|---|---|---|---|
| `--text-display` | `clamp(2.4rem, 0.8rem + 4vw, 4.4rem)` | `clamp(2.125rem, 1rem + 3.4vw, 4rem)` | „Суперкомпютър“ broke mid-word in the hero column; now fits from 320 px up |
| Display tracking | −0.045 em | −0.04 em | Tracking floor |
| `--press` | — | 120 ms | New: press feedback is quicker than a state change |
| Focus ring | 3 px `--brand-strong` | 2 px `--brand-ink` | `--brand-strong` was 2.7:1 against the light page; `--brand-ink` is above 5:1 in both themes |
| Field focus border | `--brand` | `--brand-ink` | Same 3:1 rule for the focused field's edge |
| `.card` | glass (blur, translucent) | `--bg-elevated`, `--border`, `--shadow-sm` | Depth levels: blur only where something floats over moving content |
| Button glow | `0 6px 18px -8px` at 0.7 | `0 4px 14px -6px` at 0.55 | Quieter; the fill carries the action |
| Reveal on scroll | 24 px, `--slower` | 12 px, `--slow` | Settles sooner, travels less |
| Live dot pulse | animated `box-shadow` | `::after` ring, `transform` + `opacity` | Runs on the compositor |
| Device kinds (projector, network card) | amber, blue `#4f9be8`, violet `#9b8fe0` | amber solid, amber light with amber edge, neutral | One brand colour; hues are for status |

Light and dark follow the system unless the visitor picks one in the header;
`.theme-dark` forces dark (the projector page).

## Components

| Class | Variants | States and rules |
|---|---|---|
| `button`, `.button` | default (amber), `.secondary` (glass), `.ghost`, `.danger`; `.sm`, `.lg` | hover, press (scale 0.97), focus ring, disabled; ≥ 44 px tall on touch screens |
| `.segmented` | — | selected item (`aria-pressed`/`aria-checked`) is a dark pill, ≥ 3:1 against the track |
| `.glass` | — | frosted layer, only over moving content (header, phone menu, home hero) |
| `.card` | `.spot` | solid surface with hairline border and small shadow; padded. `.spot` (with `use:spotlights` on a parent): a honey border and glow follow the pointer |
| `input`, `select`, `label` | — | 16 px text (no zoom on iPhone), `--brand-ink` focus edge with amber halo; labels wrap their field |
| `.notice` | info, `.warn`, `.bad`, `.ok` | icon + one sentence: what happened and what happens next |
| `.badge` | `.live`, `.ok`, `.bad` | with `.dot` (`.pulse` for live) |
| `.stat` | — | `.value` + `.label` |
| `.progress` | — | eases to its new width |
| `.eyebrow`, `.page-head` | — | mono label with a hexagon before it; page title and lead |
| `.mono`, `.serif`, `.honey-text` | — | instrument text; one accent word per heading; honey running through an accent word |

## Motion

- Sections fade up on first view: `use:reveal={delay}` (`#lib/ui/reveal.ts`); hidden
  only when JavaScript runs (`html.js`), so nothing is lost without it.
- Pages cross-fade (View Transitions) where supported.
- The worker's ring turns while the device takes part, at one speed (1.8 s a turn; a
  running animation's duration is never changed, or the angle would jump), as a whole
  SVG layer on the compositor. Computing shows as a longer arc. The page keeps saying
  „Помагате в момента“ through gaps under 3 s (an empty queue answers "ask again in
  2 s"), so it does not flicker between jobs. Before the device joins nothing on the
  page moves (the start button's halo is still), and the status line keeps its height.
- A returned result lights its cell in amber with an ink edge for 560 ms, on the home
  field and the projector's map alike; never a white flash, which reads as leaving.
- The home hero's live field (`#lib/ui/LiveHive.svelte`, model in `hive-field.ts`): see
  the refinement brief above. Measured in docs/measurements.md.
- Hover effects apply only with `(hover: hover)`; cards that are not links do not move.

## Accessibility (checked 2026-11-03)

- Contrast ≥ 4.5:1 for text in both themes, including on glass and the projector's
  alarm; large display text ≥ 3:1.
- Visible focus ring on every control, keeping the control's shape; „Към съдържанието“
  skip link first in tab order.
- Landmarks: header navigation, main content, footer. Decorative SVG is hidden from
  screen readers; status changes on the worker page are announced politely.
- No page scrolls sideways from 320 px up; the projector page fits 1920×1080 and
  1600×900 without scrolling.
