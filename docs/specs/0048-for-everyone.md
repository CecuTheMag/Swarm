# 0048: every page can be used by everyone

Status: implemented

Wave 2: "For everyone: WCAG 2.2 AA checked automatically on every page plus one pass with a screen
reader and keyboard only; phone layouts" and "Try before anything".

## What

- `e2e/everyone.e2e.ts` opens every page of the site, in the light theme at 1280 px and in the dark
  one at 390 px, and checks it against the automatic rules of WCAG 2.0, 2.1 and 2.2, levels A and
  AA (axe-core). No page may scroll sideways. The pages are listed from `src/routes`, so a new page
  that the test does not visit fails it.
- What a machine cannot judge (the order of focus, whether a name makes sense, what a screen
  reader says) is looked at by hand once and the findings are written below.
- „Опитай с пример“ for a recording too: the sentence the devices check their hearing with
  (spec 0036; FLEURS, CC BY 4.0), so nothing new is stored or downloaded.
- A recording's upload survives a minute without a connection.

## Accepted when

- The check reports nothing on any page.
- The three samples (school, recording, texts) start with one click.

## By hand

2026-12-27, Chromium. Ten pages were walked from the first Tab to the last at 1280 px and two at
375 px, noting at every stop what is focused, its name, whether the focus can be seen and whether
something covers it. What a screen reader is given (the accessibility tree) was read for the same
pages. It was not listened to with VoiceOver, NVDA or TalkBack.

The order is the order on the screen, every stop has a name that makes sense, the first Tab offers
„Към съдържанието“, and the keyboard is never caught. Found and fixed:

- The code for joining was a picture without a name.
- On a phone the focus could stop under the tab bar at the bottom.
- The large name at the bottom of the page covered two of its links.
- When a lesson was moved in the timetable by keyboard, the focus was lost with the cell's button
  and started from the top of the page. It now stays on the lesson, in its new place.
- On a phone the school's page scrolled sideways: a label only a screen reader hears made it as
  wide as its table. The automatic check had missed it, because it opened a school that was not
  there. It now opens a real one, and a page that says it has nothing to show fails the check.
