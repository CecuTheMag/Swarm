#!/bin/sh
# The llama.cpp build pinned for the agents (spec 0025, phase 5), for a coordinator to
# serve at /runtimes/ (SWARM_RUNTIMES), so a lab's agents fetch it from the school's
# server instead of GitHub. Every archive of templates/code/catalog.json, checked against
# its pinned size and SHA-256; one that is already there and right is kept.
#
#     sh scripts/fetch-llama-server.sh DIR
set -eu
dir=${1:?usage: fetch-llama-server.sh DIR}
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$dir"
python3 - "$root/templates/code/catalog.json" <<'PY' | while read -r archive size sha url; do
import json, sys
b = json.load(open(sys.argv[1]))["llama_server"]
for p in b["platforms"]:
    url = b["url"].replace("{build}", b["build"]).replace("{archive}", p["archive"])
    print(p["archive"], p["size"], p["sha256"], url)
PY
  sum() { (sha256sum "$1" 2>/dev/null || shasum -a 256 "$1") | cut -d' ' -f1; }
  if [ -f "$dir/$archive" ] && [ "$(sum "$dir/$archive")" = "$sha" ]; then
    echo "$archive: already here"
    continue
  fi
  curl -fsSL --retry 3 --max-filesize "$size" -o "$dir/$archive.part" "$url"
  got=$(sum "$dir/$archive.part")
  if [ "$got" != "$sha" ] || [ "$(wc -c <"$dir/$archive.part" | tr -d ' ')" != "$size" ]; then
    rm -f "$dir/$archive.part"
    echo "$archive: SHA-256 $got, not $sha" >&2
    exit 1
  fi
  mv "$dir/$archive.part" "$dir/$archive"
  echo "$archive: $size bytes, checked"
done
