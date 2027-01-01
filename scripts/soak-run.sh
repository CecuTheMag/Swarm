#!/usr/bin/env bash
# The soak test's machine (spec 0026), Linux with Docker: a database, a coordinator, 1,000
# simulated devices of which 100 come and go, 8 cheaters, two browser tabs and this machine's
# own agent; then scripts/soak.py, for HOURS. Everything it starts, it stops at the end.
#
#   HOURS=12 JOBS=DIR scripts/soak-run.sh OUT
#
# JOBS is the folder scripts/soak-jobs.py filled. AGENT_ARGS are more options for the agent
# (`--model FILE`), RUNTIMES the folder with the Python runtime agents fetch. FRONT_HOST, this
# machine's address, opens an encrypted way in on port 7743 for other computers' agents
# (`--url wss://FRONT_HOST:7743/ws/worker --ca OUT/tls/ca.pem`).
# DB_PORT moves the database from 7732, where the development one may be running.
# SCHOOL, a folder of jobs like JOBS, adds a private network in which this machine's agent, the
# agents that join by its code (OUT/school.json) and WINDOWS browser windows on the graphics card
# (2) do every kind of work (scripts/soak-school.py); MODELS is the folder `just models` filled.
# STEADY is how many simulated devices stay (900), for a smaller machine.
# DEVICES names the computers whose memory and heat are sampled: `local` and SSH hosts.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:?usage: soak-run.sh OUT}")
: "${JOBS:?}" "${HOURS:=12}" "${AGENT_ARGS:=}" "${FRONT_HOST:=}" "${RUNTIMES:=}" "${SCHOOL:=}" "${MODELS:=}" "${STEADY:=900}"
API=7700 SITE=7701 DB=${DB_PORT:-7732} NAME=swarm-soak-pg BIN=$PWD/target/release
[ -e "$OUT" ] && { echo "$OUT exists already"; exit 1; }
mkdir -p "$OUT/tls"

password=$(openssl rand -hex 16)
SOAK_TOKEN=$(openssl rand -hex 16)
export SOAK_TOKEN
SOAK_ADMIN="soak@swarm.test:$(openssl rand -hex 16)"
export SOAK_ADMIN
pids=()
stop() {
  trap - EXIT INT TERM
  kill "${pids[@]}" 2>/dev/null || true
  sleep 3
  docker logs "$NAME" >"$OUT/postgres.log" 2>&1 || true
  docker rm -fv "$NAME" >/dev/null
}
start() { # NAME COMMAND...
  local log="$OUT/$1.log"
  shift
  # 900 devices in one program need more than the 1,024 open files it would get.
  (ulimit -n "$(ulimit -Hn)" && exec nice "$@") >"$log" 2>&1 &
  pids+=($!)
}
docker run -d --name "$NAME" -p "127.0.0.1:$DB:5432" -e POSTGRES_USER=swarm \
  -e POSTGRES_PASSWORD="$password" -e POSTGRES_DB=swarm_soak postgres:18-alpine >/dev/null
trap stop EXIT INT TERM
until docker exec "$NAME" pg_isready -q -h 127.0.0.1 -U swarm; do sleep 1; done

# Two devices check each other: said here, since a development .env in a folder above may ask
# for one, and then nothing is checked.
DATABASE_URL="postgres://swarm:$password@127.0.0.1:$DB/swarm_soak" COORDINATOR_ADDR="127.0.0.1:$API" \
  MALLOC_ARENA_MAX=2 SWARM_REDUNDANCY=2 SWARM_OPEN_PUBLIC=0 SWARM_SUBMIT_TOKEN="$SOAK_TOKEN" SWARM_RUNTIMES="$RUNTIMES" \
  SWARM_BOOTSTRAP_ADMIN="$SOAK_ADMIN" SWARM_ADMIN_SECOND_STEP=off SWARM_TEST_MODELS=1 SWARM_MODELS_DIR="$MODELS" \
  RUST_LOG=info,sqlx=warn \
  "$BIN/coordinator" >"$OUT/coordinator.log" 2>&1 &
coordinator=$!
pids+=("$coordinator")
until curl -sf "http://127.0.0.1:$API/healthz" >/dev/null; do
  kill -0 "$coordinator" || { tail "$OUT/coordinator.log"; exit 1; }
  sleep 1
done

if [ -n "$FRONT_HOST" ]; then
  "$BIN/coordinator" tls-init "$OUT/tls" "front=$FRONT_HOST"
  start front node scripts/soak-front.mjs "$OUT/tls/front.crt" "$OUT/tls/front.key" 7743 "$API"
  start front-site node scripts/soak-front.mjs "$OUT/tls/front.crt" "$OUT/tls/front.key" 7744 "$SITE"
fi

url="ws://127.0.0.1:$API/ws/worker" join=()
if [ -n "$SCHOOL" ]; then
  python3 scripts/soak-school.py setup --url "http://127.0.0.1:$API" --out "$OUT"
  join=(--join "$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["join"])' "$OUT/school.json")")
  # Real image models do not agree closely enough between graphics cards to be checked (spec
  # 0028): the path of a picture is tried with simulated devices that sketch.
  start painters "$BIN/sim-worker" --url "$url" -w 3 --keyed --reconnect --image-model test-sketch "${join[@]}"
fi
start steady "$BIN/sim-worker" --url "$url" -w "$STEADY" --keyed --reconnect --delay-ms 300 --ramp 30
for i in $(seq 10); do
  # Ten at a time stay for 5 to 30 minutes and come back as new devices.
  start "visitors-$i" bash -c "trap 'kill \$!; exit' TERM; while :; do '$BIN/sim-worker' --url '$url' -w 10 --delay-ms 300 --duration \$((RANDOM % 1500 + 300)) & wait \$!; sleep 5; done"
done
# The cheaters come to a network that is there: three that agree would outvote the first few
# honest devices of an empty one.
sleep 35
start cheaters "$BIN/sim-worker" --url "$url" -w 5 --cheat-rate 1
start colluders "$BIN/sim-worker" --url "$url" -w 3 --cheat-rate 1 --cheat-mode constant
# shellcheck disable=SC2086
SWARM_AGENT_STATE="$OUT/agent" start agent "$BIN/swarm-agent" run --url "$url" --when always \
  --ignore-screen --no-updates --status-port 0 "${join[@]}" $AGENT_ARGS
if [ -d web/.svelte-kit/output ] && [ -d web/node_modules ]; then
  (cd web && exec nice node_modules/.bin/vite preview --host localhost --port "$SITE" >"$OUT/site.log" 2>&1) &
  pids+=($!)
  until curl -sf "http://localhost:$SITE/worker" >/dev/null; do sleep 1; done
  start browsers node scripts/soak-browsers.mjs "http://localhost:$SITE/worker" 2
  if [ -n "$SCHOOL" ]; then
    GPU=1 start windows node scripts/soak-browsers.mjs "http://localhost:$SITE/join/${join[1]}" "${WINDOWS:-2}"
  fi
fi
if [ -n "$SCHOOL" ]; then
  python3 scripts/soak-school.py run --url "http://127.0.0.1:$API" --out "$OUT" --jobs "$SCHOOL" \
    --hours "$HOURS" --every "${SCHOOL_EVERY:-60}" >"$OUT/school.txt" 2>&1 &
  school=$!
  pids+=("$school")
fi

verdict=0
python3 scripts/soak.py --url "http://127.0.0.1:$API" --db swarm_soak --postgres "$NAME" \
  --coordinator-pid "$coordinator" --jobs "$JOBS" --hours "$HOURS" --every "${EVERY:-120}" \
  --cheaters 8 --devices "${DEVICES:-local}" --out "$OUT/out" || verdict=$?
# Many of these: the coordinator or its database went short of processor time, or a query is slow.
echo "INFO  waits over 2 s for a database connection: $(grep -c acquired_after_secs "$OUT/coordinator.log" || true)"
if [ -n "$SCHOOL" ]; then
  # Stopped early: the school's work would go on for the hours that were left.
  [ "$verdict" != 130 ] || kill "$school"
  wait "$school" || verdict=1
  cat "$OUT/school.txt"
fi
exit "$verdict"
