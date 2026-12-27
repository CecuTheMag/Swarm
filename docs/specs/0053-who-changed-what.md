# 0053 — Who changed what

Status: built (27 December 2026)

## Problem

A network has several administrators, and keys that act for programs. When a computer is
gone, a school's timetable is deleted or a rule is different, nobody can tell who did it, or
whether it was one of them at all. After a stolen password that is the first question.

## What

- The coordinator keeps a journal of what administrators do in each network: who (an account
  or an API key, by its name), when, what, and to whom or what.
- **In a network:** its rules (which of them) and join code; invitations, who joined, roles,
  who was removed or left; keys made and revoked; computers approved and removed; jobs
  stopped, deleted or accepted without a second check; schools made, changed and deleted;
  programs added and offered to everyone.
- **On the platform:** invitations, password links, second steps taken away, features
  switched, programs decided on, requests dismissed, networks deleted.
- A tab „Промени“ for the network's administrators and owners, and a page of
  „Администрация“ for the platform's. Newest first, in whole sentences, more on request.
  (Not „Дневник“: to a teacher that is the class register.)
- Nobody can change or delete an entry through the site or the API.
- **People stay in charge of their data.** Entries point to accounts and do not copy names:
  after an account is deleted they say „изтрит профил“. An invitation's email address is not
  written down. Entries go after a year, or with their network.
- Repeated changes of the same thing by the same person within ten minutes are one entry: a
  school is saved many times while it is being edited.

## Not in this spec

What members only look at; jobs started (the list of jobs shows them); sign-ins (spec 0052).

## Acceptance criteria

1. Every address that changes a network, or acts as the platform's administrator, either
   leaves an entry or is on a list, in the tests, of those that need none, with the reason.
2. A viewer, another network and another network's key cannot read a network's journal.
3. An entry by a key names the key. After an account is deleted, its name is nowhere in the
   journal.
4. The tab reads well with the keyboard, on a phone and in both languages.

## How it is verified

- Coordinator tests for 1 to 3; the list of addresses comes from the API's own description.
- Playwright for the tab.
