# 0068: pages usable in two seconds on a phone

People open Рояк on their own phones. A page that is slow there is closed, and pages grow
heavier one small change at a time.

## What

1. **A budget that a test holds.** `web/e2e/speed.e2e.ts` opens the twelve main pages as a
   mid-range phone does: Chromium with its processor slowed four times (two on GitHub's slower
   runners), 9 Mbit/s and 85 ms, nothing kept from before. A page fails if
   - its largest content is not shown, or it is still busy, 2 s after it was opened (twice in
     a row: a busy machine is slow once, a slow page every time);
   - its scripts, styles and fonts weigh more than the page's limit, compressed;
   - its content moves while it loads (layout shift over 0.1).
2. **Lighter fonts.** Only the axes the design uses are fetched: weight and sharpness for the
   text, weight for the serif accents.
3. **The job form in parts.** It was one file of 1,399 lines. Each kind of job is now a
   component in `web/src/lib/console/job-forms/`, fetched when the kind is chosen; what was typed
   stays when another kind is looked at. The advanced settings show only on kinds that have any:
   before, sequences, Python tests and code showed a picture's width and height.

## Not covered

A real phone: the slowed processor stands for one. `docs/tests/` has the list to try by hand.

## Verified by

`e2e/speed.e2e.ts` in CI (the `cpu` project), the tests that start jobs from the form
(`console`, `sweep`, `quorum`, `ai`, `programs`, `speech`, `timetables`), and the numbers in
`docs/measurements.md`.
