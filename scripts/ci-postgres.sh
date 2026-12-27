#!/usr/bin/env bash
# The tests' PostgreSQL on CI, on port 7732 as in compose.yaml. A step instead of a
# service, because a service's image comes from one registry only (see ci-images.sh).
set -euo pipefail
"$(dirname "$0")/ci-images.sh" postgres:18-alpine
docker run -d --name postgres -p 7732:5432 \
  -e POSTGRES_USER=swarm -e POSTGRES_PASSWORD=swarm -e POSTGRES_DB=swarm postgres:18-alpine
# Over TCP: while it sets itself up it already answers on its socket, then restarts.
for _ in $(seq 60); do
  docker exec postgres pg_isready -q -h 127.0.0.1 -U swarm && exit 0
  sleep 1
done
docker logs postgres
exit 1
