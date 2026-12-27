# 0055 — What is kept about people, said plainly

Status: built (27 December 2026); the school has yet to read the page and the consent form

## Problem

A school that lets teachers upload recordings of lessons, or a timetable with their names, must be
able to read what happens to them, in Bulgarian and without a lawyer. Nothing says it today. And a
person can delete their account but not see what is kept about them.

## What

1. **„Поверителност“** (`/privacy`), linked at the foot of every page, where one asks for an
   account, where a recording is uploaded and where a device joins. In plain words: what is kept,
   for what, how long, who sees it, what a helping device sees, what stays in one's own browser,
   how to get and delete it. Every period on the page is the one in the code; a test compares them.
2. **„Изтегли моите данни“** in „Моят профил“: one file (`GET /api/me/export`, JSON) with
   everything the server ties to the person: the account, networks and roles, where it is open,
   requests and invitations sent to their address, and what they did or was done to them in the
   journals. Never the password's hash, the authenticator's key or other people's names.
3. **Consent for a recording of a lesson.** Voices of pupils are personal data, and pupils are
   minors. The page and the recording's page give a text for the parents' (or, from 14 years, also
   the pupil's) consent as a Word file with blanks for the school, the class, the purpose and the
   period. It is a draft for the school to approve: we do not decide for it. Before the first upload
   the page asks whether those who are heard have agreed.
   The bundled example needs no answer.
4. **Addresses only for those who need them.** Members of a network see each other's names; the
   e-mails only its administrators and the platform's. Our proxy's log of failures no longer
   holds the visitor's address, headers or the page.
5. **Kept no longer than said.** What has a period goes hourly, not when someone next happens to
   ask: requests for access after 30 days, ended sessions, used-up links for a password, the
   journals' lines after a year.

## Left out

- A file with everything of a network: its schools, transcripts and results are each downloaded
  where they are shown.
- Invitations that ran out are not removed by themselves: that needs the owner's word, as it
  deletes from the live database.

## Acceptance criteria

1. The page is reachable without an account, in Bulgarian and English, passes the accessibility
   checks, and names every period the code has.
2. The file holds everything the database ties to a person: a test goes through every column that
   refers to an account, so a new one must be added to the file or named as left out.
3. The file never holds another person's name or e-mail, a hash or a key, and nobody gets another's.
4. A recording cannot be uploaded before the question about consent is answered.
5. What is past its period is gone within an hour, and nothing else.

## How it is verified

Coordinator tests for 2, 3 and 5; Vitest for the periods and the Word file; browser tests for 1, 4
and the download.
