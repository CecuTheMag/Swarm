# 0057 — What a taken-over server can make a device do

Status: built (27 December 2026). Finishes L3 and L8 of [spec 0023](0023-encrypted-traffic.md).

## Problem

A person who installs the agent trusts us with their computer. If somebody takes over the server,
that trust must not pass to them. The plan asked for templates and models signed with a key that is
not on the server. Before building it, I read what an agent takes from the server today:

| What | Where it comes from | What fixes it |
| --- | --- | --- |
| Kernels, reference computations | Inside the agent | The unit names a hash; another one is refused |
| List of language and image models, with the hash of every file | Inside the agent | The same |
| llama-server, sd-server, Python | Downloaded | Hashes inside the agent |
| Updates | Downloaded | Signature by the owner's key, which is never on the server |
| Programs of the community | Downloaded | Run in a sandbox with no files, no network and a limit on work |
| Written code and its tests | In the unit | Run in the Python sandbox, the same limits |
| A unit's data (school, sequences) | Downloaded | Its hash is in the unit; it is only read |

So the agent, signed as a whole, already is the signed list. A second signature over the same things
would protect from nothing new and be one more key to lose. What is missing is proof, and limits: a
hostile server was never tried against the real agent.

## What

1. **A hostile server in the tests.** The real agent connects to a server that does what a taken-over
   one would: other kernels under known names, unknown kinds of job, programs and data that are not
   what their hash says, endless downloads, units of impossible size, messages out of order, an update
   signed with another key. The agent refuses each, says why, and takes the next honest unit.
2. **Limits where there were none.** A download is stopped at the largest size its kind may have. A
   unit whose size would fill the memory is refused before it is computed. A unit that makes the
   computation panic is a failed unit, not a stopped agent.
3. **Certificates (rest of L3).** Tests with the real client: self-signed, expired, for another name,
   from another authority, TLS 1.2 only. All refused, and no option turns the check off.
4. **Browsers, said plainly.** A page runs what the server sends, so a taken-over server can send
   browsers another page. Nothing we sign can change that. What holds is the browser's own wall: no
   files, no other sites, until the tab is closed. The guide says so, and that the installed program is
   the stronger choice.

## Left out

- **Pinning the certificate's key** for a private network. It protects from a certificate wrongly
  issued by a public authority, but makes every change of the domain or the certificate lock out all
  installed agents. The domain is about to change. Looked at again when it is settled.
- **The installers' own signature** for Windows and macOS: needs the owner's accounts (waiting for the
  owner's decision). Until then the first download trusts the server and HTTPS.

## Acceptance criteria

1. Every row of the table has a test in which a hostile server tries to change it and fails.
2. After each attempt the same agent computes an honest unit rightly.
3. No download can take more memory than its kind's limit.
4. The five bad certificates are refused, each with a message that says what is wrong.

## How it is verified

By the tests, in CI on Linux, macOS and Windows with the agent's others.

## What it found

Refused already, now with a test: other code under a known name, unknown kinds of job, files that are
not of their hash, an update signed by another key, a file other than the signed one, an older version
offered as new, every bad certificate.

Fixed here:

| Hole | What a hostile server could do |
| --- | --- |
| Downloads had no limit, and everything downloaded was kept | Fill the computer's memory |
| A unit's size was not checked by the agent | The same, with one tile of 60 000 × 60 000 |
| Units nobody asked for were accepted | The same, slowly, and a counter went below zero |
| Downloads followed a redirect | Send the computer to an address inside the owner's home, and learn from the error what answers there |
| The hash of a file could be a path | Ask another address of the same server; nothing gained, but not a hash |
| A later version of a kind of job was computed with the old code | Nothing; the answer was wrong for that version |
| TLS 1.2 was accepted | Nothing known; our server speaks only 1.3, so nothing else is needed |
| Downloads trusted the computer's own list of authorities, the connection ours | A program that reads this computer's traffic could change a download, which its hash would then refuse |
