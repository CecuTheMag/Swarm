#!/bin/bash
# Encrypted traffic, checked by capture (spec 0023, acceptance 4).
#
# Starts the server stack (deploy/compose.server.yaml) under its own project name,
# captures every packet inside the proxy's, the coordinator's, the site's and the
# database's containers, then sends a job through the public port: random marker values
# in its parameters and in the API key, computed by simulated workers that join through
# the proxy. No marker may appear in any capture: not at the edge, not between the proxy
# and the coordinator or the site, not between the coordinator and PostgreSQL. As a
# control, a marker sent to the proxy's plain loopback port must appear, so the capture
# is known to see plaintext wherever there is any.
#
#   scripts/capture-check.sh            build, check, remove the stack
#   KEEP=1 scripts/capture-check.sh     leave the stack and the captures for a look
#
# Needs Docker with Compose. Images come from the registry Docker uses; CI pulls them
# from the public ECR mirror first (Docker Hub limits its runners).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROJECT=swarm-capture
PORT=${CAPTURE_PORT:-7783}
LOCAL_PORT=${CAPTURE_LOCAL_PORT:-7784}
WORK=$(mktemp -d)
CAPTURES="$WORK/captures"
mkdir -p "$CAPTURES" "$WORK/home/swarm-models" "$WORK/home/swarm-agent-updates" \
	"$WORK/home/swarm-runtimes" "$WORK/home/swarm-backups"

# `head` closes the pipe early; the SIGPIPE that ends `tr` is expected.
random_of() { (LC_ALL=C tr -dc "$1" </dev/urandom || true) | head -c "$2"; }
SEED=$(random_of 1-9 9)
TOKEN="tok$(random_of a-z0-9 32)"
CONTROL="ctl$(random_of a-z0-9 24)"
COOKIE="ck$(random_of a-z0-9 24)"
DATA_KEY=$(openssl rand -base64 32)
DB_PASSWORD=$(openssl rand -hex 24)
DB_ADMIN_PASSWORD=$(openssl rand -hex 24)
RECIPIENT=unused

# The stack's bind mounts live under ${HOME}: a scratch one, so nothing is created in
# the real home. Docker's own settings (contexts) stay where they are.
export DOCKER_CONFIG=${DOCKER_CONFIG:-$HOME/.docker}
compose() {
	HOME="$WORK/home" SWARM_SUBMIT_TOKEN="$TOKEN" SWARM_BACKUP_RECIPIENT="$RECIPIENT" \
		SWARM_DATA_KEY="$DATA_KEY" SWARM_EDGE=swarm-cap-edge SWARM_NET=10.77.72 \
		SWARM_DB_PASSWORD="$DB_PASSWORD" SWARM_DB_ADMIN_PASSWORD="$DB_ADMIN_PASSWORD" \
		SWARM_PORT="$PORT" SWARM_LOCAL_PORT="$LOCAL_PORT" SWARM_PUBLIC_HOSTS=localhost \
		docker compose -p "$PROJECT" -f "$ROOT/deploy/compose.server.yaml" "$@"
}

cleanup() {
	status=$?
	for c in $(docker ps -aq --filter "label=swarm-capture=1"); do
		docker rm -f "$c" >/dev/null 2>&1 || true
	done
	if [ "${KEEP:-0}" = 1 ]; then
		echo "kept: the stack ($PROJECT) and the captures in $CAPTURES"
	else
		compose down -v --remove-orphans >/dev/null 2>&1 || true
		rm -rf "$WORK"
	fi
	exit $status
}
trap cleanup EXIT

echo "== building and starting the stack"
compose up -d --build --quiet-pull proxy
CA="$WORK/ca.pem"
compose exec -T coordinator cat /tls/ca.pem >"$CA"

echo "== waiting for the public port"
for _ in $(seq 120); do
	if curl -sf --cacert "$CA" "https://localhost:$PORT/healthz" >/dev/null; then break; fi
	sleep 1
done
curl -sf --cacert "$CA" "https://localhost:$PORT/healthz" >/dev/null

echo "== each service is apart from the rest (spec 0058)"
compose build --quiet backup
# A key nobody keeps: the backups of this stack are never read.
RECIPIENT=$(docker run --rm --network none swarm-backup age-keygen 2>/dev/null | sed -n 's/.*public key: //p')
compose up -d --no-build --no-deps backup
sh "$ROOT/scripts/apart-check.sh" "$PROJECT"

echo "== capturing in the proxy, the coordinator, the site and the database"
# Made beforehand: from inside the stack's networks nothing can be downloaded (spec 0058).
printf 'FROM %s\nRUN apk add -q --no-cache tcpdump\n' "${CAPTURE_IMAGE:-alpine:3}" |
	docker build -q -t swarm-capture-tools - >/dev/null
for service in proxy coordinator web postgres; do
	id=$(compose ps -q "$service")
	docker run -d --label swarm-capture=1 --net "container:$id" \
		-v "$CAPTURES:/captures" swarm-capture-tools \
		sh -c "touch /captures/$service.ready && exec tcpdump -i any -p -s 0 -U -w /captures/$service.pcap" >/dev/null
done
for service in proxy coordinator web postgres; do
	for _ in $(seq 60); do [ -f "$CAPTURES/$service.ready" ] && break; sleep 1; done
	[ -f "$CAPTURES/$service.ready" ] || { echo "no capture in $service"; exit 1; }
done
sleep 2

echo "== a job through the public port: seed $SEED, API key $TOKEN"
job=$(curl -sf --cacert "$CA" -H "Authorization: Bearer $TOKEN" \
	-H 'content-type: application/json' \
	-d "{\"template\":\"pi\",\"params\":{\"units\":8,\"samples_per_unit\":4194304,\"seed\":$SEED}}" \
	"https://localhost:$PORT/api/jobs")
JOB=$(printf '%s' "$job" | sed -E 's/.*"id":"([^"]+)".*/\1/')
# Two workers, as two results must agree; they join through the proxy as devices do.
compose run --rm --no-deps -T sim sim-worker --url wss://proxy/ws/worker \
	--ca /tls/ca.pem --workers 2 --exit-when-idle >/dev/null
status=""
for _ in $(seq 60); do
	summary=$(curl -sf --cacert "$CA" "https://localhost:$PORT/api/jobs/$JOB")
	status=$(printf '%s' "$summary" | sed -E 's/.*"status":"([a-z]+)".*/\1/')
	[ "$status" = done ] && break
	sleep 1
done
[ "$status" = done ] || { echo "the job did not finish: $summary"; exit 1; }
RESULT=$(printf '%s' "$summary" | sed -E 's/.*"inside":([0-9]+).*/\1/')
[ "${#RESULT}" -ge 8 ] || { echo "the result $RESULT is too short to be a marker"; exit 1; }
echo "   done, $RESULT points inside"

echo "== pages of the site through the public port, with a cookie $COOKIE"
for page in / /worker /join; do
	curl -sf -o /dev/null --cacert "$CA" -H "Cookie: probe=$COOKIE" "https://localhost:$PORT$page"
done

echo "== a sign-in through the public port reaches the password check, one from elsewhere does not"
sign_in() { # WANT ORIGIN [HOST]
	got=$(curl -s -o /dev/null -w '%{http_code}' --cacert "$CA" -H "Origin: $2" -H "Host: ${3:-localhost:$PORT}" \
		-H 'content-type: application/json' -d '{"email":"nobody@swarm.test","password":"not a password"}' \
		"https://localhost:$PORT/api/auth/login")
	[ "$got" = "$1" ] || { echo "a sign-in from $2 (Host ${3:-as sent}) got $got, not $1"; exit 1; }
}
sign_in 400 "https://localhost:$PORT"
# Behind the host's own proxy, which passes this one's address as Host.
sign_in 400 https://localhost 192.0.2.1:7780
sign_in 403 https://evil.example
sign_in 403 https://evil.example 192.0.2.1:7780
# The right password signs in, and the session may change things: both ways again.
PASSWORD=$(compose exec -T coordinator coordinator admin-create someone@swarm.test | sed -n 's/.*password: //p')
[ -n "$PASSWORD" ] || { echo "no account was made"; exit 1; }
for from in "https://localhost:$PORT localhost:$PORT" "https://localhost 192.0.2.1:7780"; do
	origin=${from% *} host=${from#* }
	session=$(curl -sf -D - -o /dev/null --cacert "$CA" -H "Origin: $origin" -H "Host: $host" -H 'content-type: application/json' \
		-d "{\"email\":\"someone@swarm.test\",\"password\":\"$PASSWORD\"}" "https://localhost:$PORT/api/auth/login" |
		tr -d '\r' | sed -n 's/^[Ss]et-[Cc]ookie: \(swarm_session=[^;]*\).*/\1/p')
	curl -sf -o /dev/null --cacert "$CA" -H "Origin: $origin" -H "Host: $host" -H "Cookie: $session" \
		-H 'content-type: application/json' -d '{"name":"A room"}' "https://localhost:$PORT/api/networks" ||
		{ echo "a signed-in person at $origin (Host $host) could not make a network"; exit 1; }
done
echo "   signed in and made a network, directly and behind another proxy"

echo "== control: a marker on the plain loopback port"
curl -s -o /dev/null -H "X-Capture-Control: $CONTROL" "http://127.0.0.1:$LOCAL_PORT/healthz"
sleep 2

for c in $(docker ps -q --filter "label=swarm-capture=1"); do docker stop -t 5 "$c" >/dev/null; done

echo "== looking for the markers"
failed=0
check() { # capture, marker, name, expected (absent|present)
	local found=0
	grep -aqF "$2" "$CAPTURES/$1.pcap" && found=1
	if { [ "$4" = absent ] && [ $found = 0 ]; } || { [ "$4" = present ] && [ $found = 1 ]; }; then
		printf '   %-12s %-10s %s, as expected\n' "$1" "$3" "$4"
	else
		printf '   %-12s %-10s NOT %s\n' "$1" "$3" "$4"
		failed=1
	fi
}
for service in proxy coordinator web postgres; do
	size=$(wc -c <"$CAPTURES/$service.pcap")
	printf '   %-12s %s bytes captured\n' "$service" "$size"
	[ "$size" -gt 10000 ] || { echo "   too little traffic in $service"; failed=1; }
	check "$service" "$SEED" seed absent
	check "$service" "$TOKEN" "API key" absent
	check "$service" "$RESULT" result absent
	check "$service" "$COOKIE" cookie absent
done
check proxy "$CONTROL" control present
[ $failed = 0 ] || { echo "FAIL"; exit 1; }
echo "PASS: no marker in clear on any hop; the control was seen"
