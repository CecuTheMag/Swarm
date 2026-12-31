#!/bin/bash
# Tests the backups end to end with a throwaway key and made-up data (spec 0040): the
# real nightly script dumps a real coordinator's database, scripts/restore-drill.sh
# brings it back, and a dump that cannot be trusted is refused. Touches no server and no
# key of the owner's. Needs Docker and cargo; run by .github/workflows/backups.yml.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
NET=swarm-drill-test-$$
WORK=$(mktemp -d)
coordinator=""
cleanup() {
	status=$?
	[ -z "$coordinator" ] || kill "$coordinator" 2>/dev/null || true
	docker rm -fv "$NET-db" "$NET-backup" "$NET-failing" >/dev/null 2>&1 || true
	docker network rm "$NET" >/dev/null 2>&1 || true
	# The dump belongs to the container's root on Linux.
	docker run --rm -v "$WORK:/work" swarm-restore-drill sh -c 'rm -rf /work/backups' >/dev/null 2>&1 || true
	rm -rf "$WORK"
	[ $status = 0 ] && echo "PASS" || echo "FAIL" >&2
	exit $status
}
trap cleanup EXIT

docker build -q -t swarm-restore-drill -f "$ROOT/deploy/backup.Dockerfile" "$ROOT/deploy" >/dev/null
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p coordinator -p sim-worker
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}

echo "== a coordinator with an account and a finished job"
DATA_KEY=$(openssl rand -base64 32)
docker network create "$NET" >/dev/null
docker run -d --name "$NET-db" --network "$NET" -p 127.0.0.1::5432 -e POSTGRES_USER=swarm \
	-e POSTGRES_PASSWORD=swarm -e POSTGRES_DB=swarm swarm-restore-drill >/dev/null
for _ in $(seq 60); do
	docker exec "$NET-db" pg_isready -q -h 127.0.0.1 -U swarm && break
	sleep 1
done
port=$(docker port "$NET-db" 5432/tcp | head -1 | sed 's/.*://')
http=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
(cd "$WORK" && exec env -i PATH="$PATH" HOME="$WORK" RUST_LOG=warn SWARM_OPEN_PUBLIC=1 \
	SWARM_REDUNDANCY=1 SWARM_DATA_KEY="$DATA_KEY" SWARM_BOOTSTRAP_ADMIN="drill@swarm.test:a throwaway password" \
	DATABASE_URL="postgres://swarm:swarm@127.0.0.1:$port/swarm" COORDINATOR_ADDR="127.0.0.1:$http" \
	"$TARGET/release/coordinator") &
coordinator=$!
for _ in $(seq 60); do curl -sf -o /dev/null "http://127.0.0.1:$http/healthz" && break; sleep 1; done
curl -sf -o /dev/null -H 'content-type: application/json' \
	-d '{"template":"pi","params":{"units":8,"samples_per_unit":100000,"seed":7}}' \
	"http://127.0.0.1:$http/api/jobs"
"$TARGET/release/sim-worker" --url "ws://127.0.0.1:$http/ws/worker" --workers 2 --exit-when-idle >/dev/null
job=$(docker exec "$NET-db" psql -U swarm -d swarm -Atc "SELECT id FROM jobs WHERE status = 'done'")
[ -n "$job" ] || { echo "the job did not finish"; exit 1; }

echo "== the nightly script's dump, to a throwaway key"
mkdir "$WORK/backups"
docker run --rm swarm-restore-drill age-keygen >"$WORK/key" 2>/dev/null
docker run --rm swarm-restore-drill age-keygen >"$WORK/other-key" 2>/dev/null
chmod 600 "$WORK/key" "$WORK/other-key"
for days in 1 2 3 4 5 9; do
	touch -d "$days days ago" "$WORK/backups/swarm-old$days.dump.age" "$WORK/backups/swarm-old$days.key.age"
done
docker run -d --name "$NET-backup" --network "$NET" -e BACKUP_WAIT=0 -v "$WORK/backups:/backups" \
	-v "$ROOT/deploy/backup:/scripts:ro" -e PGHOST="$NET-db" -e PGUSER=swarm -e PGPASSWORD=swarm \
	-e PGDATABASE=swarm -e SWARM_DATA_KEY="$DATA_KEY" -e BACKUP_AGE_RECIPIENT="$(sed -n 's/^# public key: //p' "$WORK/key")" \
	--entrypoint sh swarm-restore-drill /scripts/backup.sh >/dev/null
for _ in $(seq 60); do [ -L "$WORK/backups/latest.dump.age" ] && break; sleep 1; done
kept() { (cd "$WORK/backups" && ls swarm-old*."$1".age 2>/dev/null | tr -dc '0-9\n' | tr '\n' ' '); }
for _ in $(seq 20); do [ "$(kept dump)$(kept key)" = "1 2 3 1 2 3 " ] && break; sleep 1; done
[ "$(kept dump)$(kept key)" = "1 2 3 1 2 3 " ] || { echo "not the newest four stay: $(kept dump)/ $(kept key)"; exit 1; }
touch "$WORK/backups/swarm-old4.dump.age" "$WORK/backups/swarm-old5.dump.age"
docker run -d --name "$NET-failing" --network "$NET" -e BACKUP_WAIT=0 -v "$WORK/backups:/backups" \
	-v "$ROOT/deploy/backup:/scripts:ro" -e PGHOST="$NET-db" -e PGUSER=swarm -e PGPASSWORD=wrong \
	-e PGDATABASE=swarm -e BACKUP_AGE_RECIPIENT="$(sed -n 's/^# public key: //p' "$WORK/key")" \
	--entrypoint sh swarm-restore-drill /scripts/backup.sh >/dev/null
for _ in $(seq 30); do
	docker logs "$NET-failing" >"$WORK/failed" 2>&1
	grep -q "pg_dump or age failed" "$WORK/failed" && break
	sleep 1
done
sleep 1
docker rm -fv "$NET-failing" >/dev/null
grep -q "pg_dump or age failed" "$WORK/failed" || { echo "the failing dump did not fail"; cat "$WORK/failed"; exit 1; }
[ "$(kept dump)" = "1 2 3 4 5 " ] || { echo "a failed dump cost an older one: $(kept dump)"; exit 1; }
cp -L "$WORK/backups/latest.dump.age" "$WORK/good.dump.age"
cp -L "$WORK/backups/latest.key.age" "$WORK/good.key.age"
! grep -aqF "$DATA_KEY" "$WORK/good.key.age" || { echo "the data key lies open"; exit 1; }
! grep -aq drill@swarm.test "$WORK/good.dump.age" || { echo "the dump is readable without the key"; exit 1; }

echo "== it comes back"
BACKUP_KEY="$WORK/key" "$ROOT/scripts/restore-drill.sh" "$WORK/good.dump.age" | tee "$WORK/out"
grep -q "job is served: $job" "$WORK/out"
grep -q "the key beside the dump opens its private data" "$WORK/out"
grep -Eq '^ +accounts +restored +1$' "$WORK/out"
grep -Eq '^ +units +restored +8$' "$WORK/out"

echo "== and in place of a server's database"
restore() { docker exec -i -e PGHOST="$NET-db" "$NET-backup" sh /scripts/restore.sh "$@"; }
if restore <"$WORK/key" >/dev/null 2>&1; then echo "replaced a database in use"; exit 1; fi
kill "$coordinator"; wait "$coordinator" 2>/dev/null || true
coordinator=""
sql() { docker exec "$NET-db" psql -U swarm -Atc "$2" -d "$1"; }
sql swarm "DELETE FROM jobs" >/dev/null
if restore <"$WORK/other-key" >/dev/null 2>&1; then echo "restored with another key"; exit 1; fi
[ "$(sql swarm 'SELECT count(*) FROM jobs')" = 0 ] || { echo "a failed restore changed the database"; exit 1; }
# On a server the coordinator has a user of its own (spec 0059), who must own what comes back.
sql postgres "CREATE ROLE swarm_app" >/dev/null
restore <"$WORK/key"
[ "$(sql swarm "SELECT DISTINCT tableowner FROM pg_tables WHERE schemaname = 'public'")" = swarm_app ] || { echo "the coordinator's user does not own the restored tables"; exit 1; }
[ "$(sql swarm 'SELECT count(*) FROM jobs')" = 1 ] || { echo "the job did not come back"; exit 1; }
old=$(sql postgres "SELECT datname FROM pg_database WHERE datname LIKE 'swarm\_before\_%'")
[ "$(sql "$old" 'SELECT count(*) FROM jobs')" = 0 ] || { echo "the old database was not kept"; exit 1; }

refused() { # WHAT KEY DUMP
	if BACKUP_KEY="$2" "$ROOT/scripts/restore-drill.sh" "$3" >"$WORK/refused" 2>&1; then
		echo "$1 passed the drill:"; cat "$WORK/refused"; exit 1
	fi
	echo "   refused: $1 ($(tail -2 "$WORK/refused" | head -1))"
}
echo "== what must not pass"
cp "$WORK/good.dump.age" "$WORK/keyless.dump.age"
refused "a dump without the key of its data" "$WORK/key" "$WORK/keyless.dump.age"
refused "another key" "$WORK/other-key" "$WORK/good.dump.age"
size=$(wc -c <"$WORK/good.dump.age")
head -c $((size - 100)) "$WORK/good.dump.age" >"$WORK/cut.dump.age"
refused "a dump cut short" "$WORK/key" "$WORK/cut.dump.age"
echo "PGDMP not encrypted" >"$WORK/plain.dump"
refused "a dump that is not encrypted" "$WORK/key" "$WORK/plain.dump"
[ -z "$(docker ps -aq --filter name=swarm-restore-drill-)" ] || { echo "a drill left its database"; exit 1; }
