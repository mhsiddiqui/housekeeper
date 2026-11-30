#!/usr/bin/env bash
# Builds the desktop app for the release packages: the housekeeper-desktop binary and its AppImage.
#
#   scripts/build-desktop.sh
#
# Needs: Rust 1.92 or newer, Node.js 22 with npm, WebKitGTK 4.1's development files (libwebkit2gtk-4.1-dev
# librsvg2-dev on Debian and Ubuntu). Tauri's bundler downloads linuxdeploy for the AppImage; where FUSE is missing
# (containers), set APPIMAGE_EXTRACT_AND_RUN=1.
# Output: dist-desktop/housekeeper-desktop and dist-desktop/housekeeper-<version>-<arch>.AppImage, which
# scripts/package.sh picks up. The binary needs the glibc it was built with, so CI builds it on the oldest system the
# packages support (Ubuntu 22.04, decision D53).
set -euo pipefail

cd "$(dirname "$0")/.."

arch=$(uname -m)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/desktop/src-tauri/Cargo.toml | head -1)
[ -n "$version" ] || { echo "could not read the version from crates/desktop/src-tauri/Cargo.toml" >&2; exit 1; }

# First the binary the packages ship; then the AppImage, whose bundling marks the binary in target/ as an AppImage's,
# so the packages' copy is taken before (and a binary marked by an earlier run is removed, so Cargo links it anew).
release=crates/desktop/src-tauri/target/release
rm -f "$release/housekeeper-desktop"
(cd crates/desktop && npm ci && npm run tauri -- build --no-bundle -- --locked)
out=dist-desktop
rm -rf "$out"
mkdir -p "$out"
cp "$release/housekeeper-desktop" "$out/"

rm -rf "$release/bundle/appimage"
(cd crates/desktop && npm run tauri -- build --bundles appimage -- --locked)
appimages=("$release"/bundle/appimage/*.AppImage)
[ "${#appimages[@]}" = 1 ] && [ -f "${appimages[0]}" ] \
  || { echo "expected one AppImage in $release/bundle/appimage" >&2; exit 1; }
cp "${appimages[0]}" "$out/housekeeper-$version-$arch.AppImage"
ls -l "$out"
