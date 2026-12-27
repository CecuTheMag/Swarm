# 0066 — What a job took, and coding with one click

Status: built; the ready goals are solved on the real model (`docs/measurements.md`)

## Problem

A finished job says what it found and not what that took: how long it ran, how much the computers worked, which
computer did what. A team of coding computers (spec 0035) starts from an empty field, which asks for a goal and tests
in Python before one has seen what it does; its result can be read on the page and not given to anyone.

## What

- **`GET /api/networks/{id}/jobs/{job}/effort`** and **`…/teams/{run}/effort`**: when the first part was given out
  and the last came in; the computers' working time together; how many answers came for how many parts; and per
  computer its answers and time. Measured, from what every answer already carries: nothing is estimated. Test
  questions the coordinator asks to catch cheaters are left out. A job whose parts were thinned out (spec 0060) says
  that it no longer knows.
- **„Какво отне“** under every job of the console and every team run, while it runs and after. When parts were
  computed more than once it says why. There is no price: nobody pays. The working time is the cost.
- **Names of computers** only for a network's own jobs in it. For the public network, their number alone.
- **Three ready goals** for a coding team: one press fills the goal and its tests and starts. Before that the page
  says whether the network's computers can, and how long earlier runs took.
- **A report of a run**: `solution.py` as a file, and a Word document with the goal, the verdict, who wrote and who
  checked each part, the tests that fail, what it took, and the module.

## Acceptance criteria

1. The working time and the answers equal the sum over the devices' own; an outsider gets 404; the public network's
   volunteers are not named.
2. Every ready goal's tests pass on a right solution and fail on an empty one.
3. The card is on every kind of job's page and passes the accessibility checks.
4. A ready goal starts with one press; the report downloads.

## How it is verified

Coordinator tests (1), Vitest with Python (2), Playwright (3, 4).
