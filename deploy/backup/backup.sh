#!/bin/sh
# Nightly dumps of the database (run by the `backup` service in compose.server.yaml).
# One custom-format dump a day in /backups, encrypted with age to the owner's public key
# (BACKUP_AGE_RECIPIENT) as it is written, so no plain copy ever touches the disk
# (spec 0023); the private key stays with the owner, off the server. Each is written to a
# temporary name first so a dump cut off half-way never looks finished. The newest
# BACKUP_KEEP_COUNT stay, and none longer than BACKUP_KEEP_DAYS, which the privacy page
# promises. Beside each lies the key its private data is sealed with
# (SWARM_DATA_KEY, spec 0054), encrypted the same way: without it the dump is of no use.
set -eu
set -o pipefail
KEEP="${BACKUP_KEEP_DAYS:-7}"
COUNT="${BACKUP_KEEP_COUNT:-4}"
HOUR="${BACKUP_HOUR:-3}"
RECIPIENT="${BACKUP_AGE_RECIPIENT:?BACKUP_AGE_RECIPIENT: the owner's age public key}"

# A recipient age cannot use would make every night's dump fail; say so at once.
echo | age --encrypt --recipient "$RECIPIENT" >/dev/null \
  || { echo "backup: BACKUP_AGE_RECIPIENT is not an age public key" >&2; exit 1; }

# PostgreSQL accepting connections, waiting up to ten minutes. After the server starts,
# Docker brings the containers back by their restart policy, not in compose's order: the
# first dump used to come before the database and fail, and on a server that is off at
# night that was the only one of the day.
ready() {
  i=0
  until pg_isready --quiet; do
    i=$((i + 1))
    [ "$i" -ge 120 ] && return 1
    sleep 5
  done
}

dump() {
  ready || { echo "backup: PostgreSQL did not accept connections for ten minutes" >&2; return 0; }
  name="/backups/swarm-$(date -u +%Y-%m-%dT%H%M).dump.age"
  key="${name%.dump.age}.key.age"
  if [ -n "${SWARM_DATA_KEY:-}" ]; then
    printf '%s\n' "$SWARM_DATA_KEY" | age --encrypt --recipient "$RECIPIENT" --output "$key"
  fi
  if pg_dump --format=custom --compress=6 \
    | age --encrypt --recipient "$RECIPIENT" --output "$name.part"; then
    mv "$name.part" "$name"
    ln -sf "$(basename "$name")" /backups/latest.dump.age
    if [ -n "${SWARM_DATA_KEY:-}" ]; then ln -sf "$(basename "$key")" /backups/latest.key.age; fi
    echo "backup: $name ($(du -h "$name" | cut -f1))"
    # Only after a good dump: a night that fails never costs an older one.
    ls -t /backups/swarm-*.dump.age | tail -n +"$((COUNT + 1))" | while read -r old; do
      rm -f "$old" "${old%.dump.age}.key.age"
    done
  else
    rm -f "$name.part"
    # The key may belong to a good dump of the same minute.
    [ -e "$name" ] || rm -f "$key"
    echo "backup: pg_dump or age failed" >&2
  fi
  # Unencrypted dumps from before spec 0023 age out the same way.
  find /backups \( -name 'swarm-*.dump*' -o -name 'swarm-*.key.age' \) -mtime +"$KEEP" -delete
}

# A dump cut off by a restart (a deploy, the server going down) is of no use.
rm -f /backups/*.part

# A new version may change the tables at its first start, and a dump holds them all: it would
# keep the site down until it ends. So the first waits until the coordinator answers, ten
# minutes at most (BACKUP_WAIT, in tries of five seconds); a backup is wanted even when it
# never does.
i=0
until nc -z -w 2 "${COORDINATOR_HOST:-coordinator}" 7700 2>/dev/null || [ "$i" -ge "${BACKUP_WAIT:-120}" ]; do
  i=$((i + 1))
  sleep 5
done

# One at start, so a fresh deploy has a dump at once; then every night at HOUR (UTC).
dump
while true; do
  now=$(date -u +%s)
  next=$(date -u -d "@$(( (now / 86400) * 86400 + HOUR * 3600 ))" +%s)
  [ "$next" -le "$now" ] && next=$(( next + 86400 ))
  sleep $(( next - now ))
  dump
done
