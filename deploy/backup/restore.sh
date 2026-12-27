#!/bin/sh
# Puts a dump in place of the server's database (docs/restore.md, `just restore`). The age
# key comes on standard input and is never stored on the server. Nothing is deleted: the
# database that was there stays under another name, printed at the end. Stop the
# coordinator first; a database in use cannot be renamed.
set -eu
set -o pipefail
DUMP="${1:-/backups/latest.dump.age}"
LIVE="${PGDATABASE:?}"
NEW="${LIVE}_restoring"
OLD="${LIVE}_before_$(date -u +%Y%m%d%H%M%S)"
[ -f "$DUMP" ] || { echo "no dump at $DUMP" >&2; exit 1; }

IDENTITY=$(mktemp)
trap 'rm -f "$IDENTITY"' EXIT
chmod 600 "$IDENTITY"
cat > "$IDENTITY"
[ -s "$IDENTITY" ] || { echo "send the age key on standard input (just restore)" >&2; exit 1; }

used=$(psql -d postgres -Atc "SELECT count(*) FROM pg_stat_activity WHERE datname = '$LIVE'")
[ "$used" -eq 0 ] || { echo "$LIVE is in use: stop the coordinator first" >&2; exit 1; }

dropdb --if-exists "$NEW"
# The coordinator's own user, where there is one (postgres/roles.sh), owns what is restored.
owner=$(psql -d postgres -Atc "SELECT rolname FROM pg_roles WHERE rolname = 'swarm_app'")
owner=${owner:-$PGUSER}
createdb --owner="$owner" "$NEW"
age --decrypt --identity "$IDENTITY" "$DUMP" \
  | pg_restore --exit-on-error --no-owner --role="$owner" --dbname="$NEW" \
  || { dropdb "$NEW"; echo "the dump did not restore; $LIVE is untouched" >&2; exit 1; }
# Both names change or neither does.
psql -q -d postgres -v ON_ERROR_STOP=1 --single-transaction \
  -c "ALTER DATABASE \"$LIVE\" RENAME TO \"$OLD\"" \
  -c "ALTER DATABASE \"$NEW\" RENAME TO \"$LIVE\""
echo "restored $(basename "$(readlink -f "$DUMP")"); the database before it is kept as $OLD"
