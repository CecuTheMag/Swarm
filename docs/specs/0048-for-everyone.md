# 0048: every page can be used by everyone

Status: in progress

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
