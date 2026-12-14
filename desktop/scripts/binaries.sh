#!/bin/bash
# Builds swarm-agent and swarm-tray and puts them where Tauri bundles its external
# binaries (src-tauri/binaries/<name>-<target triple>). For this computer by default;
# TARGET=<triple> for another, and TARGET=universal-apple-darwin for both Mac
# architectures in one file (as `tauri build --target universal-apple-darwin` wants).
set -euo pipefail
cd "$(dirname "$0")/../.."
triple="${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
mkdir -p desktop/src-tauri/binaries
if [[ "$triple" == universal-apple-darwin ]]; then
	# Tauri builds each half on its own first (and looks for its own copy), then joins.
	for t in aarch64-apple-darwin x86_64-apple-darwin; do
		cargo build --release --locked -p agent -p tray --target "$t"
		for bin in swarm-agent swarm-tray; do
			cp "target/$t/release/$bin" "desktop/src-tauri/binaries/$bin-$t"
		done
	done
	for bin in swarm-agent swarm-tray; do
		lipo -create -output "desktop/src-tauri/binaries/$bin-$triple" \
			"target/aarch64-apple-darwin/release/$bin" "target/x86_64-apple-darwin/release/$bin"
	done
else
	cargo build --release --locked -p agent -p tray --target "$triple"
	ext=""
	[[ "$triple" == *windows* ]] && ext=".exe"
	for bin in swarm-agent swarm-tray; do
		cp "target/$triple/release/$bin$ext" "desktop/src-tauri/binaries/$bin-$triple$ext"
	done
fi
ls -la desktop/src-tauri/binaries
