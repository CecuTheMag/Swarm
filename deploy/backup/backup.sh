#!/bin/sh
# Nightly dumps of the database (run by the `backup` service in compose.server.yaml).
# One custom-format dump a day in /backups, encrypted with age to the owner's public key
# (BACKUP_AGE_RECIPIENT) as it is written, so no plain copy ever touches the disk
# (spec 0023); the private key stays with the owner, off the server. Each is written to a
# temporary name first so a dump cut off half-way never looks finished; dumps older than
# BACKUP_KEEP_DAYS go.
set -eu
set -o pipefail
KEEP="${BACKUP_KEEP_DAYS:-14}"
HOUR="${BACKUP_HOUR:-3}"
RECIPIENT="${BACKUP_AGE_RECIPIENT:?BACKUP_AGE_RECIPIENT: the owner's age public key}"

# A recipient age cannot use would make every night's dump fail; say so at once.
echo | age --encrypt --recipient "$RECIPIENT" >/dev/null \
  || { echo "backup: BACKUP_AGE_RECIPIENT is not an age public key" >&2; exit 1; }

dump() {
  name="/backups/swarm-$(date -u +%Y-%m-%dT%H%M).dump.age"
  if pg_dump --format=custom --compress=6 \
    | age --encrypt --recipient "$RECIPIENT" --output "$name.part"; then
    mv "$name.part" "$name"
    ln -sf "$(basename "$name")" /backups/latest.dump.age
    echo "backup: $name ($(du -h "$name" | cut -f1))"
  else
    rm -f "$name.part"
    echo "backup: pg_dump or age failed" >&2
  fi
  # Unencrypted dumps from before spec 0023 age out the same way.
  find /backups -name 'swarm-*.dump*' -mtime +"$KEEP" -delete
}

# One at start, so a fresh deploy has a dump at once; then every night at HOUR (UTC).
dump
while true; do
  now=$(date -u +%s)
  next=$(date -u -d "@$(( (now / 86400) * 86400 + HOUR * 3600 ))" +%s)
  [ "$next" -le "$now" ] && next=$(( next + 86400 ))
  sleep $(( next - now ))
  dump
done
