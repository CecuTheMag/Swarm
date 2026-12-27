# 0063 — The same calculation with many settings

Status: built and measured (`docs/measurements.md`)

## Problem

A class that studies an epidemic, a pendulum or a magnet wants to see what happens when one thing changes.
That is the same calculation many times, which a network of computers does well. Today it takes a program
written in Rust and results saved as base64 (spec 0012): no teacher will do that.

## What

A short page in „Начало“, „Опит с много настройки“:

1. **Choose an experiment.** Five are ready, each with a sentence on what it shows and a filled-in table:
   epidemic (biology), pendulum, Brownian motion, magnet (physics; the Ising model), saving with an uncertain
   return (economics).
2. **The settings are a table**, one row for each run. „Попълни редица“ fills it by changing one setting from
   one value to another in equal steps. The table can be downloaded for Excel, filled in there and brought back.
3. **One button.** The results' page has a chart of any result against any setting, the course of a chosen run,
   the table, and a file for Excel.

**How it runs.** The five are one WebAssembly program, `crates/experiments`, that the site carries. The page puts it
among the network's programs (the same module twice is one program) and starts an ordinary program job, a row
to a part. So the coordinator does not change, every device that runs programs can take part, and results
are compared byte by byte as always. A row goes in as text, `ising;2.27;0;40;5000;1`, and comes out as JSON with the
row in it, so the results explain themselves.

Chance is drawn from the row itself: the same row gives the same result on any device. The setting „Номер на опита“
gives another draw.

**Not on the public network:** its programs need a review first (spec 0012), so the page is not offered there.

## Limits

At most 1 000 rows. Each setting has a least and a greatest value, and the product that makes a run long has a
limit, so that a run takes seconds and not minutes on a phone. The page says what is wrong, by row, before it
starts; the program checks the same and answers with a reason and not with a number.

## Acceptance criteria

1. Every experiment agrees with what is known, within the error of its size: a pendulum's period with the
   exact elliptic integral, the magnet's energy and magnetisation with Onsager's exact solution, an epidemic's
   final size with its equation, a Brownian particle with Stokes and Einstein, saving without risk with the
   sum of the series.
2. The module passes the check for uploads: no imports, a limit on memory.
3. The page's limits and the program's are the same (a test asks both).
4. A row out of limits, or an Excel file with a wrong cell, is named by its row before anything starts.
5. In every browser engine: an experiment is started from the page, a table goes out to Excel and back, and the
   results are drawn and downloaded.
6. The page works on a phone, by keyboard and with a screen reader; the English site has it in English.

## How it is verified

1: `cargo nextest run -p experiments`; 2: the same, with `crates/programs`; 3 and 4: Vitest with the built module; 5 and 6:
Playwright with axe.
