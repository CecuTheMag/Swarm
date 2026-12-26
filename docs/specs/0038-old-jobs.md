# 0038 — Old jobs: put away, or deleted

Status: implemented

## Problem

A network's list of jobs only grew. The live network had 75 jobs in December, 29 of them
red or stopped, and nothing could be done about any of them. The list also showed only the
newest 50, with no way to the older ones. And a job that ended because of a fault said so in
the server's own English („unit 3 was given out 8 times without a result“).

Of those 29, 27 were stopped by their organiser on purpose. Two really failed, in October
and November, each from a fault fixed the same day (results over the message limit; model
files the coordinator could not read). What was still there, one broken device ending a job
on its own, is fixed in spec 0002.

## What

- **Put away.** An admin puts a finished job away: it leaves the lists (console, live view,
  app, API) and keeps everything it computed. „Скрити задачи“ shows them, and each can go
  back. One button puts away all stopped and failed jobs of the list.
- **Delete.** From the hidden ones, an owner deletes a job for good: its results, pictures, answers and
  edits, and the stored inputs (a school, a sequence database) that no other job uses.
  Asked twice, since nothing brings it back but a backup. Code written by a model takes the
  job that ran its tests with it. An API key acts as an admin, so it cannot delete.
- **Older ones.** „Покажи по-стари“ lists the next 50.
- **In plain words.** The console says why a job failed in one Bulgarian sentence, with what
  to do about it.

Only finished jobs: a running one is stopped first. A job that a team's unfinished work
(spec 0035) is made of cannot be deleted before that work ends. A job a network runs on the
public network is that network's, not the public one's, to put away or delete.

What stays after a deletion: devices' own counts of parts computed, and bans. Known answers
(spec 0004) are drawn from finished jobs, so a network that deletes all of them starts
again without any; agreement between devices is not affected.

## API

- `PATCH /api/networks/{id}/jobs/{job}` `{"hidden": true}` (admin) → the job; 409 while it
  runs.
- `DELETE /api/networks/{id}/jobs/{job}` (owner) → 204; 409 while it runs.
- `GET /api/networks/{id}/jobs?hidden=true&until={created_at}`: 50 at a time, newest first.
- Live views get `job_removed`.

## Acceptance

- Roles, both states of a running job, paging, what a deletion takes and leaves, and the
  shared input that must stay: `crates/coordinator/tests/networks.rs`.
- An outsider sees nothing and a viewer changes nothing: the route sweep of spec 0010.
- In a browser: put away, find it, bring it back, delete it: `web/e2e/old-jobs.e2e.ts`.
