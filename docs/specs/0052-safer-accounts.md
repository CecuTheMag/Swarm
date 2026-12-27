# 0052 — Safer accounts

Status: built (27 December 2026)

## Problem

A password is all that stands between a stranger and a school's network: its recordings,
timetables and computers. For the platform's administrator it is all that stands before
every account. People reuse passwords, and a stolen one works from anywhere until somebody
notices, which nobody can: the account does not say where it is signed in.

## What

### 1. A second step at sign-in

- „Моят профил“ offers a code from an authenticator app (TOTP, RFC 6238: six digits, 30
  seconds, SHA-1, what every such app understands). A QR code drawn in the browser, or the
  key to type in. It is on only after a code from the app was accepted.
- Ten recovery codes are shown once, each good for one sign-in, kept only as hashes.
- At sign-in the code is asked for after the right password, on the same page. The answer
  to a wrong password stays the same whether the account has a second step or not.
- A code works once: the coordinator remembers the last period used. One period before and
  after is accepted, for clocks a little off. Wrong codes count as wrong passwords do.
- Switching it on ends the account's other sessions, which were opened with a password alone.
- Switching it off, or making new recovery codes, needs the password and a code.
- **Platform administrators must have it.** Without it they sign in and use their own
  networks, but everything under „Администрация“ answers that the second step comes first,
  with the way to it. Nobody is locked out by the update.
- A lost phone and no recovery codes: a platform administrator switches the second step off
  for an account, which also ends its sessions. For the last administrator there is a
  command on the server. A new password by link does not switch it off.
- API keys are not affected: they belong to a network, not to a person.

### 2. Where the account is open

- „Моят профил“ lists the open sessions: the browser and system in words, since when, when
  last used, which one is this. Each can be ended, or all the others at once (there already).
- No addresses and no places are kept: they would say more about people than the list needs.

### 3. A block is lifted with the lie that caused it

Known answers check devices (spec 0004). When a device is blocked for cheating, answers it
had agreed on may have been used to check others. So a block also:

- takes the answers of the blocked device out of use as known ones, and takes back the
  failed checks that rested on them, both of which already happen;
- does so for devices blocked earlier too, and unblocks those that would not have been
  blocked without those checks.

## Not in this spec

Passkeys, signing in with Microsoft or Google (undecided), encryption inside the database
(L5, its own spec; until then the authenticator keys are as safe as the database), a log of
administrators' actions (its own spec).

## Acceptance criteria

1. With the second step on, the right password alone opens no session, and says that a code
   is needed; a wrong password says what it always says.
2. A code opens one session, and not a second one; a recovery code works once.
3. Guessing codes is stopped as guessing passwords is.
4. An administrator without the second step gets no answer from any `/api/admin` address
   but the one that says so; with it, everything as before.
5. An ended session stops working at once, and nobody sees or ends another person's.
6. After a password change or a password link, only the sessions that should remain do.
7. A device blocked only through known answers of a cheater works again once the cheater is
   caught; one with failures of its own stays blocked.
8. All of it with the keyboard, on a phone and in both languages.

## How it is verified

- Unit tests with the RFC's own test vectors; clocks a period off; a repeated period.
- Coordinator tests for 1 to 7, and every `/api/admin` route tried without the second step.
- Playwright: switching it on, signing in with it and with a recovery code, ending a session.
