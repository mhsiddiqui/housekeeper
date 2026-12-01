#!/usr/bin/env bash
# Builds the desktop app for the release packages: the housekeeper-desktop binary and its AppImage.
#
#   scripts/build-desktop.sh
#
# Needs: Rust 1.92 or newer, Node.js 22 with npm, curl, WebKitGTK 4.1's development files (libwebkit2gtk-4.1-dev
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

# Tauri's bundler downloads AppRun and linuxdeploy from GitHub releases into its cache without retrying or checking
# them, and linuxdeploy's AppImage plugin downloads AppImage's runtime the same way. A download that fails can be
# saved as an error page: CI has built an AppImage whose AppRun was XML, and the bundling has failed with nothing but
# "failed to run linuxdeploy". So the runtime is downloaded here, with retries, and checked to be a program; the
# bundling runs with --verbose, so a failure shows linuxdeploy's own output; and when it fails, or leaves a cached
# tool that is no program, Tauri's download cache is emptied and it runs again, three times at most.
is_elf() { [ "$(head -c 4 "$1" 2>/dev/null)" = $'\x7fELF' ]; }
tools=crates/desktop/src-tauri/target/appimage-tools
mkdir -p "$tools"
runtime="$tools/runtime-$arch"
if ! is_elf "$runtime"; then
  curl --fail --location --silent --show-error --retry 5 --retry-all-errors --output "$runtime.part" \
    "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-$arch"
  is_elf "$runtime.part" || { echo "the AppImage runtime downloaded for $arch is no program" >&2; exit 1; }
  mv "$runtime.part" "$runtime"
fi
LDAI_RUNTIME_FILE="$PWD/$runtime"
export LDAI_RUNTIME_FILE
tauri_cache="${XDG_CACHE_HOME:-$HOME/.cache}/tauri"
cached_tools_ok() {
  local tool
  for tool in "$tauri_cache"/AppRun-* "$tauri_cache"/*/*.AppImage; do
    [ -e "$tool" ] || continue
    is_elf "$tool" || { echo "Tauri's cached $tool is no program" >&2; return 1; }
  done
}
for attempt in 1 2 3; do
  rm -rf "$release/bundle/appimage"
  if (cd crates/desktop && npm run tauri -- build --verbose --bundles appimage -- --locked) && cached_tools_ok; then
    break
  fi
  [ "$attempt" != 3 ] || { echo "the AppImage could not be built in 3 attempts" >&2; exit 1; }
  echo "building the AppImage failed (attempt $attempt); trying again with fresh downloads" >&2
  rm -rf "$tauri_cache"
done
appimages=("$release"/bundle/appimage/*.AppImage)
[ "${#appimages[@]}" = 1 ] && [ -f "${appimages[0]}" ] \
  || { echo "expected one AppImage in $release/bundle/appimage" >&2; exit 1; }
cp "${appimages[0]}" "$out/housekeeper-$version-$arch.AppImage"
ls -l "$out"
