#!/usr/bin/env bash
# Looks for known vulnerabilities in the images the server runs (spec 0056), built here as
# the server builds them. Fails on a high or critical one that already has a fix;
# deploy/grype.yaml lists any that do not apply to us, and why.
#   scripts/scan-images.sh            build and scan them
set -euo pipefail
cd "$(dirname "$0")/.."

# grype 0.124.0. Pinned by content: a tag may be moved to something else.
SCANNER=anchore/grype@sha256:4a04a5aa499cf7b31034a7a64adc098d642ab35b76535db878503dfacf8e9a77

images=(coordinator web backup postgres proxy tunnel)
for name in "${images[@]}"; do
  file=deploy/$name.Dockerfile
  [ -f "$file" ] || file=deploy/$name/Dockerfile
  docker build -q -t "swarm-$name" -f "$file" --build-arg "PATCHED=$(date +%F)" .
done

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
bad=()
for image in "${images[@]/#/swarm-}"; do
  echo "== $image"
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
