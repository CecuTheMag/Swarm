#!/usr/bin/env bash
# Looks for known vulnerabilities in the images the server runs (spec 0056): ours, built
# here, and the public ones. Fails on a high or critical one that already has a fix;
# deploy/grype.yaml lists any that do not apply to us, and why.
#   scripts/scan-images.sh            build ours and scan everything
set -euo pipefail
cd "$(dirname "$0")/.."

# grype 0.124.0. Pinned by content: a tag may be moved to something else.
SCANNER=anchore/grype@sha256:4a04a5aa499cf7b31034a7a64adc098d642ab35b76535db878503dfacf8e9a77

for ours in coordinator web backup; do
  docker build -q -t "swarm-$ours" -f "deploy/$ours.Dockerfile" .
done

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
bad=()
for image in swarm-coordinator swarm-web swarm-backup \
  postgres:18-alpine caddy:2-alpine tailscale/tailscale:stable; do
  echo "== $image"
  docker image inspect "$image" >/dev/null 2>&1 || docker pull -q "$image"
  # The scanner gets the image as a file: it never sees Docker itself.
  docker save "$image" -o "$out/image.tar"
  docker run --rm -v "$out:/scan:ro" -v "$PWD/deploy/grype.yaml:/grype.yaml:ro" \
    -v swarm-grype-db:/db -e GRYPE_DB_CACHE_DIR=/db \
    "$SCANNER" docker-archive:/scan/image.tar --config /grype.yaml || bad+=("$image")
done

if [ ${#bad[@]} -gt 0 ]; then
  echo "to fix: ${bad[*]}" >&2
  exit 1
fi
