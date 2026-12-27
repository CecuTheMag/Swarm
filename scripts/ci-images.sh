#!/usr/bin/env bash
# Pulls official Docker images for CI, under the names the Dockerfiles and compose files
# use. Docker Hub rate-limits GitHub's runners, and each of its public mirrors now and then
# refuses them too ("Data limit exceeded"), so the first that answers is taken.
#   scripts/ci-images.sh postgres:18-alpine alpine:3
set -euo pipefail

pull() {
  for try in 1 2 3; do
    for from in mirror.gcr.io/library public.ecr.aws/docker/library docker.io/library; do
      if docker pull -q "$from/$1"; then
        docker tag "$from/$1" "$1"
        return
      fi
    done
    sleep $((try * 10))
  done
  echo "no registry gave $1" >&2
  return 1
}

for image in "$@"; do pull "$image"; done
