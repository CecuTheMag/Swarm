#!/bin/sh
# CPython for WebAssembly (WASI preview 1), the coding agent's sandbox (spec 0025):
# Brett Cannon's builds of CPython for WASI, release v3.15.2, pinned by SHA-256.
#
#     sh scripts/fetch-python-wasi.sh DIR [ZIPDIR]
#
# leaves DIR/python.wasm and DIR/lib/python3.15 (not committed: 43 MB), and with ZIPDIR
# also the zip there, for a coordinator to serve at /runtimes/ (SWARM_RUNTIMES).
set -eu
dir=${1:?usage: fetch-python-wasi.sh DIR}
url=https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.2/python-3.15.2-wasi_sdk-33.zip
sha=b8a63559c56760bbdc310dedb74fd69d10bcbafae26b705bea0ad353ad256888
mkdir -p "$dir"
tmp=$(mktemp -d)
curl -fsSL --retry 3 -o "$tmp/python.zip" "$url"
got=$( (sha256sum "$tmp/python.zip" 2>/dev/null || shasum -a 256 "$tmp/python.zip") | cut -d' ' -f1)
if [ "$got" != "$sha" ]; then
  echo "python.zip: SHA-256 $got, not $sha" >&2
  exit 1
fi
if command -v unzip >/dev/null; then
  unzip -q -o "$tmp/python.zip" -d "$dir"
else
  # Windows' Git Bash has no unzip; Python's zipfile does the same.
  python -m zipfile -e "$tmp/python.zip" "$dir" 2>/dev/null || python3 -m zipfile -e "$tmp/python.zip" "$dir"
fi
if [ -n "${2:-}" ]; then
  mkdir -p "$2"
  cp "$tmp/python.zip" "$2/$(basename "$url")"
fi
rm -rf "$tmp"
ls -l "$dir/python.wasm"
