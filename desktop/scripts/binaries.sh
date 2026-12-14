#!/bin/bash
# Builds swarm-agent and swarm-tray for this computer and puts them where Tauri bundles
# its external binaries (src-tauri/binaries/<name>-<target triple>).
set -euo pipefail
cd "$(dirname "$0")/../.."
triple="${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
cargo build --release -p agent -p tray --target "$triple"
ext=""
[[ "$triple" == *windows* ]] && ext=".exe"
mkdir -p desktop/src-tauri/binaries
for bin in swarm-agent swarm-tray; do
	cp "target/$triple/release/$bin$ext" "desktop/src-tauri/binaries/$bin-$triple$ext"
done
ls -la desktop/src-tauri/binaries
