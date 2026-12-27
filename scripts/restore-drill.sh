#!/bin/bash
# The restore drill (spec 0040): brings the server's latest encrypted backup back to life
# on this machine, the way a dead server would be replaced, and says how long it took.
#
#   scripts/restore-drill.sh user@host        fetch the latest dump over ssh, restore it
#   scripts/restore-drill.sh FILE.dump.age    a dump already on this machine
#   BACKUP_KEY=FILE                           the age key (~/.config/swarm/backup.key)
#
# 1. fetches the dump, still encrypted;
# 2. decrypts it with the owner's key and restores it into a throwaway PostgreSQL that
#    only this machine can reach, stopping at the first error;
# 3. starts this checkout's coordinator on it (which brings an older database up to date)
#    and asks it for its health, its totals and its last finished job;
# 4. counts the rows of every table, next to the live database's when a host was given.
#
# The server is only read. The decrypted data lives in the throwaway database alone and
# is deleted at the end, also after a failure. Needs Docker, cargo and ssh.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
KEY=${BACKUP_KEY:-$HOME/.config/swarm/backup.key}
FROM=${1:?usage: restore-drill.sh user@host | FILE.dump.age}
NAME=swarm-restore-drill-$$
WORK=$(mktemp -d)
chmod 700 "$WORK"
coordinator=""

cleanup() {
	status=$?
	[ -z "$coordinator" ] || kill "$coordinator" 2>/dev/null || true
	docker rm -fv "$NAME" >/dev/null 2>&1 || true
	rm -rf "$WORK"
	[ $status = 0 ] || echo "restore drill: FAILED" >&2
	exit $status
}
trap cleanup EXIT
trap 'exit 130' INT TERM
fail() { echo "$*" >&2; exit 1; }

[ -s "$KEY" ] || fail "no age key at $KEY (set BACKUP_KEY)"

began=$SECONDS
step=$SECONDS
took() { echo "   $1 ($((SECONDS - step)) s)"; step=$SECONDS; }

echo "== building what a new server needs"
docker build -q -t swarm-restore-drill -f "$ROOT/deploy/backup.Dockerfile" "$ROOT/deploy" >/dev/null
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p coordinator
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
took "built"
built=$((SECONDS - began))

echo "== the dump"
server=""
if [ -f "$FROM" ]; then
	DUMP=$(cd "$(dirname "$FROM")" && pwd)/$(basename "$FROM")
	[ ! -f "${DUMP%.dump.age}.key.age" ] || cp "${DUMP%.dump.age}.key.age" "$WORK/data.key.age"
else
	server=$FROM
	DUMP="$WORK/latest.dump.age"
	# shellcheck disable=SC2029 # the path is the server's
	name=$(ssh "$server" 'basename "$(readlink -f ~/swarm-backups/latest.dump.age)"')
	ssh "$server" 'cat ~/swarm-backups/latest.dump.age' >"$DUMP"
	# The key its private data is sealed with (spec 0054); older dumps have none.
	# shellcheck disable=SC2029
	ssh "$server" "cat ~/swarm-backups/'${name%.dump.age}.key.age' 2>/dev/null || true" >"$WORK/data.key.age"
	echo "   $name"
fi
[ "$(head -c 21 "$DUMP")" = "age-encryption.org/v1" ] || fail "$FROM is not encrypted with age"
took "$(du -h "$DUMP" | cut -f1 | tr -d ' '), encrypted"

echo "== restoring into a throwaway PostgreSQL"
docker run -d --name "$NAME" -p 127.0.0.1::5432 \
	-e POSTGRES_USER=swarm -e POSTGRES_PASSWORD=swarm -e POSTGRES_DB=swarm \
	-v "$DUMP:/dump.age:ro" -v "$(cd "$(dirname "$KEY")" && pwd)/$(basename "$KEY"):/key:ro" \
	swarm-restore-drill >/dev/null
# Over TCP: while the image prepares the database it listens on the socket only.
for _ in $(seq 60); do
	docker exec "$NAME" pg_isready -q -h 127.0.0.1 -U swarm && break
	sleep 1
done
docker exec "$NAME" sh -c 'set -o pipefail
	age --decrypt --identity /key /dump.age \
	| pg_restore --exit-on-error --no-owner --username=swarm --dbname=swarm' \
	|| fail "the dump did not restore: a wrong key, a damaged file, or the error above"
took "restored"
umask 077
: >"$WORK/data.key"
if [ -s "$WORK/data.key.age" ]; then
	docker exec -i "$NAME" age --decrypt --identity /key <"$WORK/data.key.age" >"$WORK/data.key" \
		|| fail "the data key beside the dump could not be decrypted"
fi

echo "== starting the coordinator on it"
port=$(docker port "$NAME" 5432/tcp | head -1 | sed 's/.*://')
http=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
# From the scratch folder and with nothing inherited: this checkout's .env is for
# development and could add an account.
(cd "$WORK" && exec env -i PATH="$PATH" HOME="$WORK" RUST_LOG=warn \
	DATABASE_URL="postgres://swarm:swarm@127.0.0.1:$port/swarm" COORDINATOR_ADDR="127.0.0.1:$http" \
	sh -c 'SWARM_DATA_KEY=$(cat "$HOME/data.key") exec "$0"' "$TARGET/release/coordinator") \
	>"$WORK/coordinator.log" 2>&1 &
coordinator=$!
for _ in $(seq 300); do
	curl -sf -o /dev/null "http://127.0.0.1:$http/healthz" && break
	kill -0 "$coordinator" 2>/dev/null || { cat "$WORK/coordinator.log" >&2; fail "the coordinator stopped"; }
	sleep 1
done
curl -sf -o /dev/null "http://127.0.0.1:$http/healthz" || fail "the coordinator does not answer"
took "healthy"
ready=$((SECONDS - began - built))

echo "== what it knows"
sql() { docker exec -i "$NAME" psql -U swarm -d swarm -At -F ' ' "$@"; }
curl -sf -o /dev/null "http://127.0.0.1:$http/api/stats" || fail "/api/stats does not answer"
[ "$(sql -c 'SELECT count(*) FROM accounts')" -gt 0 ] || fail "no account was restored"
# It would not have started without the key that opens the sealed data.
[ ! -s "$WORK/data.key" ] || echo "   the key beside the dump opens its private data"
# The public network's id is fixed (migration 0005); its jobs are served without an account.
job=$(sql -c "SELECT id FROM jobs WHERE status = 'done'
	AND network_id = '00000000-0000-0000-0000-000000000001' ORDER BY finished_at DESC LIMIT 1")
if [ -n "$job" ]; then
	curl -sf "http://127.0.0.1:$http/api/jobs/$job" | grep -q '"status":"done"' \
		|| fail "the last finished public job, $job, is not served"
	echo "   the last finished public job is served: $job"
fi

COUNTS="SELECT table_name, (xpath('/row/c/text()', query_to_xml(
	format('SELECT count(*) AS c FROM %I', table_name), false, true, '')))[1]::text
	FROM information_schema.tables
	WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY 1"
sql -c "$COUNTS" >"$WORK/restored"
if [ -n "$server" ]; then
	# Rows come and go after the dump, but a table with data must not come back empty.
	printf '%s' "$COUNTS" | ssh "$server" 'cd ~/swarm && docker compose --env-file ~/swarm.env \
		-f deploy/compose.server.yaml exec -T -e PGOPTIONS="-c default_transaction_read_only=on" \
		postgres psql -U swarm -d swarm -At -F " "' >"$WORK/live"
	awk 'NR == FNR { live[$1] = $2; next }
		{ printf "   %-24s restored %9s   live %9s\n", $1, $2, ($1 in live) ? live[$1] : "-" }
		$2 == 0 && live[$1] > 0 { empty = empty " " $1 }
		END { if (empty) { print "came back empty:" empty > "/dev/stderr"; exit 1 } }' \
		"$WORK/live" "$WORK/restored"
	missing=$(awk 'NR == FNR { have[$1] = 1; next } !($1 in have) { print $1 }' "$WORK/restored" "$WORK/live")
	[ -z "$missing" ] || fail "tables missing from the backup: $missing"
else
	awk '{ printf "   %-24s restored %9s\n", $1, $2 }' "$WORK/restored"
fi

echo "restore drill: OK, from the encrypted dump to a working coordinator in $ready s (and $built s of building)"
