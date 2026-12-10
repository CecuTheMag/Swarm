#!/bin/sh
# CPython for WebAssembly (WASI preview 1), the coding agent's sandbox (spec 0025):
# Brett Cannon's builds of CPython for WASI, release v3.15.2, pinned by SHA-256.
#
#     sh scripts/fetch-python-wasi.sh DIR
#
# leaves DIR/python.wasm and DIR/lib/python3.15. Not committed (43 MB).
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
unzip -q -o "$tmp/python.zip" -d "$dir"
rm -rf "$tmp"
ls -l "$dir/python.wasm"
