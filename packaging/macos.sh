#!/bin/sh
# swarm-agent's macOS package, into dist/: universal binaries (Apple silicon and Intel) of
# the agent and its tray icon in a .pkg that puts them in /usr/local/bin, and a tarball (spec 0022, step 5). Needs
# Xcode's command line tools (lipo, pkgbuild).
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --locked -p agent -p tray --target "$target"
done
mkdir -p dist
root=$(mktemp -d)
mkdir -p "$root/usr/local/bin"
for bin in swarm-agent swarm-tray; do
  lipo -create -output "$root/usr/local/bin/$bin" \
    "target/aarch64-apple-darwin/release/$bin" \
    "target/x86_64-apple-darwin/release/$bin"
  lipo -info "$root/usr/local/bin/$bin"
done
# No extended attributes: pkgbuild would carry them as ._ files into /usr/local/bin.
# (macOS keeps com.apple.provenance on files some sandboxed processes write; a build
# that has it gets ._ files, which is why the release packages come from CI, where the
# workflow checks the payload.)
xattr -cr "$root"
pkgbuild --root "$root" --identifier swarm-agent --version "$version" --install-location / \
  "dist/swarm-agent-$version-macos-universal.pkg"
name="swarm-agent-$version-macos-universal"
mkdir -p "dist/$name"
cp "$root/usr/local/bin/swarm-agent" "$root/usr/local/bin/swarm-tray" "dist/$name/"
cp docs/agent.md "dist/$name/README.md"
cp LICENSE "dist/$name/"
tar -C dist -czf "dist/$name.tar.gz" "$name"
rm -rf "dist/$name" "$root"
ls -l dist
