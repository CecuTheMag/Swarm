# 0042 — The public address is one setting

Status: implemented; waiting for the new domain's name

## Problem

The site is to move from `swarmrelay.duckdns.org` to a domain of its own. The site itself
does not care: its links, invitations and QR codes are made of whatever address the visitor
is on. But the address was also written into the native agent and the desktop app, the
coordinator's accepted names, the Caddy block, the scripts, the daily check, the
documentation and a QR picture. A place missed in a move breaks quietly: devices whose key
is signed for a name the server does not accept are refused.

And the old name cannot be dropped: agents already installed connect to it, and printed QR
codes hold it.

## What

`deploy/public-address`: the address, then the former ones that still work.

- `just public-address` prints it; `just public-address NAME` writes NAME everywhere:
  the agent's and the app's default server, `SWARM_PUBLIC_HOSTS`, the Caddy block,
  the scripts, the links of the documentation and the README's QR picture. The former name
  stays accepted: devices keep working on it, people who open it are taken to the new one.
- `node scripts/public-address.mjs check` fails when a place disagrees; CI runs it.
- Not touched: specs and measurements (they say what was true then), the desktop app's
  identifier `org.swarmrelay.desktop` (with another the system would forget its sign-in),
  and `docs/competition`, unless `--competition` is given.
- [docs/public-address.md](../public-address.md): the order of the move, with what only the
  owner can do.

## Acceptance (`scripts/public-address.test.mjs`)

- The repository agrees with its setting.
- On a copy: a move reaches every place, both names are accepted, competition and history
  stay as they were, and moving back gives the same files.
- A place that names another address is found; a URL, a path or a bare word is refused.
