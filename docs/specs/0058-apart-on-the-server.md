# 0058 — Рояк apart from everything else on the server

Status: built (27 December 2026)

## Problem

The server is a computer at home that runs other things too, and sits on the home network. Our
containers run with every privilege Docker gives by default, with no limits, on one network from which
each of them can reach the internet, the home network and every open port of the server. A hole in the
site or in the proxy would then be a way into the home.

## What

1. **Networks by need.** `data`: the database, the coordinator and the backups. `inside`: the
   coordinator, the site and the proxy. Both are internal: no way out, not even to the server's own
   address. Only the proxy is also on `edge`, where its ports are published; from there it can answer
   whoever asks, but not start a conversation with the home network or the internet (no address
   translation outwards). The site cannot reach the database at all.
   Their addresses are fixed, a quarter each of `10.77.71.0/24` (`SWARM_NET`): Docker's own choice
   comes from about thirty ranges, and the home server's other services had used them all.
2. **No privileges.** Every container drops all of Linux's special rights and gets back only the few
   its start needs; none can gain new ones; the coordinator, the site, the proxy, the database and the
   backups run on a read-only file system, with their data folders and a small `/tmp`.
3. **Limits.** Memory and number of processes for each, so that Рояк cannot take the server down for
   the others.
4. **Newer images at every deploy.** `just deploy` takes the current base images, so security fixes in
   them arrive with it; the nightly scan (spec 0056) says when one is needed.

## Left to the owner

- **The proxy can still reach the server's own open ports** (the other services on it). Only the
  server's firewall can stop that, and changing it needs the administrator password:
  `sudo ufw deny in on swarm-edge`.
- A user of its own on the server for Рояк: whoever may run Docker is as good as administrator there,
  so a second user with Docker would separate nothing. Rootless Docker would, and is a bigger move of
  a live server: after the competition.

Ubuntu's automatic security updates are already on. The site is watched from outside once a day
([spec 0041](0041-live-check.md)).

## Acceptance criteria

1. From the coordinator, the site, the database and the backups: no connection to the internet, to an
   address on the home network, or to the server itself. From the site: none to the database.
2. From the proxy: no connection to the internet or to the home network.
3. Every container has no privileges beyond its list, and writes only to its data.
4. The site, sign-in, a job by a real device, the nightly backup and `just restore-drill` all work.
5. The other services on the server are untouched: the same containers run before and after.

## How it is verified

`scripts/apart-check.sh` tries the connections of 1 and 2 and reads the settings of 3 on a running
stack. It runs in CI on the server stack that the encrypted-traffic check starts, and by hand after a
deploy (`just apart-check`).
