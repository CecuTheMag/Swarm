#!/bin/sh
# swarm-agent's (and its tray icon's) Linux packages for this machine's architecture, into dist/: a .deb, an
# .rpm and a tarball (spec 0022, step 5). Needs cargo-deb and cargo-generate-rpm.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
arch=$(uname -m)
cargo build --release --locked -p agent -p tray
mkdir -p dist
cargo deb -p agent --no-build --output dist/
cargo generate-rpm -p crates/agent --output dist/
name="swarm-agent-$version-linux-$arch"
rm -rf "dist/$name"
mkdir -p "dist/$name"
cp target/release/swarm-agent target/release/swarm-tray "dist/$name/"
cp docs/agent.md "dist/$name/README.md"
cp LICENSE "dist/$name/"
tar -C dist -czf "dist/$name.tar.gz" "$name"
rm -rf "dist/$name"
ls -l dist
