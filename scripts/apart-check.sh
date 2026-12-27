#!/bin/sh
# Whether the services of the server stack are apart from everything else (spec 0058):
# tries the connections none of them may make, and reads what rights each one has.
#   scripts/apart-check.sh <compose project>     on the machine that runs it
set -u
PROJECT="${1:?the compose project, e.g. swarm}"
failed=0
bad() { echo "  NOT APART: $*"; failed=1; }

name() { docker ps -q --filter "label=com.docker.compose.project=$PROJECT" --filter "label=com.docker.compose.service=$1" | head -1; }

# This machine on its own network, and its router: both are "home".
self=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
router=$(ip -4 route show default 2>/dev/null | awk '{print $3; exit}')

# A connection tried from inside the container's own network; busybox comes with an image
# the stack has anyway. Prints "open" or "closed".
try() {
  docker run --rm --network "container:$1" --cap-drop ALL --entrypoint sh postgres:18-alpine \
    -c "nc -z -w 3 $2 $3 2>/dev/null && echo open || echo closed" 2>/dev/null
}

for service in postgres coordinator backup web proxy; do
  id=$(name "$service")
  [ -n "$id" ] || { bad "$service is not running"; continue; }
  echo "== $service"
  for to in "1.1.1.1 443" ${router:+"$router 80" "$router 53"}; do
    [ "$(try "$id" ${to% *} ${to#* })" = closed ] || bad "$service reaches $to"
  done
  # The server itself: ssh, by its address and by every gateway the container has. The
  # proxy's is the firewall's to close.
  gateways=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{println .Gateway}}{{end}}' "$id" | grep -E '^[0-9.]+$')
  for to in $self $gateways; do
    if [ "$(try "$id" "$to" 22)" = open ]; then
      if [ "$service" = proxy ]; then
        echo "  the proxy reaches this machine ($to): sudo ufw deny in on swarm-edge"
      else
        bad "$service reaches this machine ($to)"
      fi
    fi
  done

  set -- $(docker inspect -f '{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.Memory}} {{.HostConfig.PidsLimit}} {{.HostConfig.Privileged}} {{.HostConfig.SecurityOpt}}' "$id")
  [ "$1" = true ] || bad "$service can write to its own system"
  [ "$2" = "[ALL]" ] || bad "$service keeps special rights: $2"
  [ "$3" -gt 0 ] || bad "$service has no limit on memory"
  [ "$4" -gt 0 ] 2>/dev/null || bad "$service has no limit on processes"
  [ "$5" = false ] || bad "$service is privileged"
  case "$6" in *no-new-privileges*) ;; *) bad "$service may gain rights" ;; esac
done

# Somebody must be able to connect somewhere, or the "closed" above say nothing.
[ "$(try "$(name proxy)" coordinator 7700)" = open ] || bad "the proxy does not reach the coordinator"
[ "$(try "$(name coordinator)" postgres 5432)" = open ] || bad "the coordinator does not reach the database"
for service in web proxy; do
  database=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}' "$(name postgres)")
  for to in postgres $database; do
    [ "$(try "$(name $service)" "$to" 5432)" = closed ] || bad "$service reaches the database"
  done
done

# The coordinator's user of the database is no administrator of it (spec 0059).
sql() { docker exec "$(name postgres)" psql -qAtU "$1" -d swarm -c "$2" 2>/dev/null; }
[ "$(sql swarm_app "SELECT rolsuper OR rolcreatedb OR rolcreaterole FROM pg_roles WHERE rolname = current_user")" = f ] ||
  bad "the coordinator's database user has special rights"
sql swarm_app "SELECT pg_read_file('/etc/passwd')" | grep -q root && bad "the coordinator can read files through the database"
[ "$(sql swarm "SELECT count(*) FROM pg_stat_activity WHERE datname = 'swarm' AND usename = 'swarm_app'")" -gt 0 ] ||
  bad "the coordinator does not use its own database user"
docker exec -e PGPASSWORD=swarm "$(name backup)" psql -U swarm -Atc "SELECT 1" >/dev/null 2>&1 &&
  bad "the database still has the password from the public repository"

[ "$failed" -eq 0 ] && echo "apart: OK"
exit "$failed"
