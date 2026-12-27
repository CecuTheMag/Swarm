#!/bin/sh
# Proves the latest dump restores: checks it is encrypted, decrypts it with the owner's
# age key (read from standard input, never stored on the server: `just backup-check`
# sends it), loads it into a scratch database next to the live one and compares the row
# counts of the main tables. The live database is only read.
set -eu
set -o pipefail
DUMP="${1:-/backups/latest.dump.age}"
[ -f "$DUMP" ] || { echo "no dump at $DUMP" >&2; exit 1; }
# Every age file starts with this line; a plain pg_dump starts with PGDMP.
[ "$(head -c 21 "$DUMP")" = "age-encryption.org/v1" ] \
  || { echo "$DUMP is not encrypted with age" >&2; exit 1; }

SCRATCH=swarm_restore_check
IDENTITY=$(mktemp)
cleanup() {
  rm -f "$IDENTITY"
  dropdb --if-exists "$SCRATCH"
}
trap cleanup EXIT
chmod 600 "$IDENTITY"
cat > "$IDENTITY"
[ -s "$IDENTITY" ] || { echo "send the age key on standard input (just backup-check)" >&2; exit 1; }

# The key the private data in it is sealed with (spec 0054) lies beside it.
if [ -n "${SWARM_DATA_KEY:-}" ]; then
  [ "$(age --decrypt --identity "$IDENTITY" "$(readlink -f "$DUMP" | sed 's/\.dump\.age$/.key.age/')")" = "$SWARM_DATA_KEY" ] \
    || { echo "the data key beside $DUMP is not this server's" >&2; exit 1; }
  echo "data key: saved beside the dump"
fi

dropdb --if-exists "$SCRATCH"
createdb "$SCRATCH"
age --decrypt --identity "$IDENTITY" "$DUMP" | pg_restore --no-owner --dbname="$SCRATCH"

status=0
for table in accounts networks devices jobs units schools; do
  live=$(psql -Atc "SELECT count(*) FROM $table")
  restored=$(psql -d "$SCRATCH" -Atc "SELECT count(*) FROM $table")
  echo "$table: live $live, restored $restored"
  # Rows come and go after the dump, but a table with data must not restore empty.
  if [ "$live" -gt 0 ] && [ "$restored" -eq 0 ]; then status=1; fi
done
[ "$status" -eq 0 ] && echo "restore check: OK ($DUMP)" || echo "restore check: FAILED" >&2
exit "$status"
