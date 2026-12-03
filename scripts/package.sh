#!/usr/bin/env bash
# Builds static housekeeper binaries and packages them, with the desktop app, as .deb, .rpm, Arch .pkg.tar.zst and
# .tar.gz, next to the desktop app's AppImage.
#
#   scripts/package.sh [x86_64|aarch64]      (default: this machine's architecture)
#
# Needs: rustup target <arch>-unknown-linux-musl, the musl C compiler (`musl-gcc`, Debian's musl-tools), nfpm on PATH
# (or $NFPM), and the desktop app built for the same architecture by scripts/build-desktop.sh into dist-desktop/ (or
# $DESKTOP_DIR).
# Output: dist/ with the four packages, the AppImage and SHA256SUMS. The version comes from Cargo.toml.
set -euo pipefail

cd "$(dirname "$0")/.."

arch="${1:-$(uname -m)}"
case "$arch" in
  x86_64) pkg_arch=amd64 ;;
  aarch64) pkg_arch=arm64 ;;
  *) echo "unsupported architecture: $arch" >&2; exit 2 ;;
esac
target="$arch-unknown-linux-musl"
nfpm="${NFPM:-nfpm}"
desktop_dir="${DESKTOP_DIR:-dist-desktop}"

version=$(cargo metadata --no-deps --format-version 1 \
  | sed -n 's/.*"name":"housekeeper-cli","version":"\([^"]*\)".*/\1/p')
[ -n "$version" ] || { echo "could not read the version from Cargo.toml" >&2; exit 1; }

desktop="$desktop_dir/housekeeper-desktop"
appimage="$desktop_dir/housekeeper-$version-$arch.AppImage"
for file in "$desktop" "$appimage"; do
  [ -f "$file" ] || { echo "$file is missing: run scripts/build-desktop.sh on $arch first" >&2; exit 1; }
done
file "$desktop" | grep -q "$(case "$arch" in x86_64) echo x86-64 ;; aarch64) echo aarch64 ;; esac)" \
  || { echo "$desktop is not built for $arch" >&2; exit 1; }

# What menus and software centres read must be valid, or they skip it.
if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate packaging/linux/io.github.mhsiddiqui.housekeeper.desktop
fi
if command -v appstreamcli >/dev/null; then
  appstreamcli validate --no-net packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml
fi

# Static musl binaries: one file each that runs on every distribution, whatever its glibc. The TLS of the web lookups
# (ring) has C code, built by the musl C compiler (`musl-gcc`, from musl-tools) unless CC_<target> names another.
cc_var="CC_${target//-/_}"
export "$cc_var=${!cc_var:-musl-gcc}"
command -v "${!cc_var}" >/dev/null || { echo "${!cc_var} is missing: install musl-tools (or set $cc_var)" >&2; exit 1; }
cargo build --release --locked --target "$target" -p housekeeper-cli -p housekeeper-helper
binary="target/$target/release/housekeeper"
helper="target/$target/release/housekeeper-helper"

rm -rf target/package
mkdir -p dist target/package
cp "$binary" target/package/housekeeper
cp "$helper" target/package/housekeeper-helper
cp "$desktop" target/package/housekeeper-desktop
chmod 0755 target/package/housekeeper-desktop

# The app's icon at every size the hicolor theme has a folder for, its scalable source and its one-colour version.
icons=crates/desktop/src-tauri/icons
hicolor=target/package/icons/hicolor
id=io.github.mhsiddiqui.housekeeper
for size in 16 24 32 48 64 128; do
  mkdir -p "$hicolor/${size}x$size/apps"
  cp "$icons/${size}x$size.png" "$hicolor/${size}x$size/apps/$id.png"
done
mkdir -p "$hicolor/256x256/apps" "$hicolor/512x512/apps" "$hicolor/scalable/apps" "$hicolor/symbolic/apps"
cp "$icons/128x128@2x.png" "$hicolor/256x256/apps/$id.png"
cp "$icons/icon.png" "$hicolor/512x512/apps/$id.png"
cp "$icons/icon.svg" "$hicolor/scalable/apps/$id.svg"
cp "$icons/icon-symbolic.svg" "$hicolor/symbolic/apps/$id-symbolic.svg"

export VERSION="$version" ARCH="$pkg_arch"
for packager in deb rpm archlinux; do
  "$nfpm" package --config packaging/nfpm.yaml --packager "$packager" --target dist/
done

tarball="housekeeper-$version-$arch-linux"
staging=$(mktemp -d)
mkdir -p "$staging/$tarball/share/applications" "$staging/$tarball/share/metainfo"
# The helper and its polkit action ride along for whoever installs them by hand (/usr/lib/housekeeper and
# /usr/share/polkit-1/actions, as the packages do), and so do the desktop app's menu entry, metainfo and icons
# (share/ goes to /usr/share).
cp "$binary" "$helper" target/package/housekeeper-desktop packaging/io.github.mhsiddiqui.housekeeper.policy \
  LICENSE README.md "$staging/$tarball/"
cp packaging/linux/$id.desktop "$staging/$tarball/share/applications/"
cp packaging/linux/$id.metainfo.xml "$staging/$tarball/share/metainfo/"
cp -r target/package/icons "$staging/$tarball/share/"
tar -C "$staging" -czf "dist/$tarball.tar.gz" "$tarball"
rm -rf "$staging"

cp "$appimage" dist/
chmod 0755 "dist/$(basename "$appimage")"

(cd dist && sha256sum -- *.deb *.rpm *.pkg.tar.zst *.tar.gz *.AppImage > SHA256SUMS)
ls -l dist
