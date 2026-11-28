# 0021 — Check it yourself

Status: implemented (a run on a phone over mobile data is still to be recorded)

## Problem

Рояк says every result is checked: two devices, known answers, reputation (spec 0004).
That is the coordinator's word. A visitor, a judge or a suspicious teacher has no way to
test it without trusting the same coordinator. The one claim a stranger can test on the
spot is the strongest one: an answer the coordinator accepted is **the answer**, and the
visitor's own device reproduces it.

## What

`/verify` (Провери сам), a page for anyone, no account:

1. The page asks for **one accepted unit** (`GET /api/audit/sample`).
2. The visitor's device recomputes it with the kernel in the page, on the GPU or the CPU,
   through the same compute worker real units use.
3. The page shows both answers side by side and says whether they are identical. „Друга
   част“ takes another unit; the page counts how many matched.

The coordinator's answer to the request:

| Field | Meaning |
|---|---|
| `job_id`, `unit_id` | which unit, for the record |
| `template`, `version`, `sha256` | the kernel that computed it; the browser's compute worker refuses to run if the hash differs from the kernel in the page |
| `params` | the unit's parameters, as the workers received them |
| `output` | the accepted answer |

## Which units

- Only **integer templates**, whose answers agree bit for bit on every device: π (`pi`)
  and neural network sweeps (`nn`). A float result (path tracer, language models) would
  need a tolerance, and a tolerance cannot say „identical“.
- Only the **public network's** jobs, never a job another network owns, and nothing with a
  school's data: timetables and programs are not offered.
- Only a **finished job** whose kernel hash equals the kernel the site ships today. A
  unit from an older kernel could not be reproduced by this page's kernel; honeypots
  already follow the same rule (spec 0004).
- A job is picked at random, then a unit of it by a random position, so one request is
  two small indexed queries, however many units there are. `Cache-Control: no-store`.
- No sample yet: **404**, which the page shows as „Още няма приета част“.

## What it proves, and what it does not

It proves that this unit's accepted answer is what an independent device computes: the
coordinator did not invent it, and the kernel the worker pins by hash is the kernel the
visitor runs. It does not prove that the coordinator did not pick a flattering unit: the
choice is random on the server. A visitor who suspects that presses „Друга част“ a few
times. It also says nothing about timetables, renders or programs, whose checks are the
coordinator's own re-scoring and tolerance (specs 0004, 0013).

## Acceptance criteria

1. With no finished job, `GET /api/audit/sample` is 404; with one, it is 200 with the
   accepted unit of a finished public job, and the answer equals the Rust reference
   kernel's for the returned parameters.
2. A job whose kernel hash is not the current one is never offered (404 when it is the
   only one).
3. `/verify` shows „същия отговор“ when the device's answer is identical, and a red
   „различават“ when any value differs (unit test on the comparison, down to one bit).
4. The page works on the GPU and on the CPU fallback, in every browser engine.
5. The route is in the OpenAPI description (the test that every route is documented).

## Verified by

`cargo nextest run` (`an_accepted_unit_can_be_fetched_and_recomputed`, the OpenAPI tests),
`pnpm test:unit` (`audit.spec.ts`), Playwright `e2e/verify.e2e.ts` (a worker finishes a
job, a visitor recomputes two units).
