#!/bin/sh
# Builds the AUR package (packaging/aur/PKGBUILD) from this checkout's source with makepkg, installs it, checks what
# it installed and that the desktop app finds every library, then removes it. Run as root inside an Arch Linux
# container with base-devel, git, rust, nodejs, npm, webkit2gtk-4.1, gtk3, polkit and sudo installed:
#
#   scripts/test-aur.sh
set -eu

cd "$(dirname "$0")/.."

fail() { echo "FAIL: $*" >&2; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
pkgver=$(sed -n 's/^pkgver=//p' packaging/aur/PKGBUILD)
[ "$pkgver" = "$version" ] || fail "PKGBUILD's pkgver is $pkgver, but Cargo.toml's version is $version"

# makepkg finds the source tarball the PKGBUILD names beside it and does not download it.
git config --global --add safe.directory "$PWD"
work=$(mktemp -d)
cp packaging/aur/PKGBUILD "$work/"
git archive --prefix="housekeeper-$version/" -o "$work/housekeeper-$version.tar.gz" HEAD

# makepkg refuses to run as root.
id builder >/dev/null 2>&1 || useradd --create-home builder
chown -R builder "$work"
(cd "$work" && sudo -u builder makepkg --skipchecksums --noconfirm)

pacman -U --noconfirm "$work"/housekeeper-"$version"-*.pkg.tar.zst
housekeeper --version | grep -qx "housekeeper $version" || fail "housekeeper --version is not $version"
id=io.github.mhsiddiqui.housekeeper
for file in /usr/bin/housekeeper-desktop /usr/lib/housekeeper/housekeeper-helper \
  /usr/share/polkit-1/actions/$id.policy /usr/share/applications/$id.desktop /usr/share/metainfo/$id.metainfo.xml \
  /usr/share/icons/hicolor/scalable/apps/$id.svg /usr/share/icons/hicolor/512x512/apps/$id.png; do
  [ -f "$file" ] || fail "the AUR package did not install $file"
done
missing=$(ldd /usr/bin/housekeeper-desktop 2>&1 | grep -E 'not found|GLIBC' || true)
[ -z "$missing" ] || { echo "$missing" >&2; fail "the desktop app cannot start: libraries missing"; }
pacman -Qi housekeeper | grep -q 'webkit2gtk-4.1' || fail "the AUR package does not depend on webkit2gtk-4.1"

pacman --remove --noconfirm housekeeper
[ ! -e /usr/bin/housekeeper-desktop ] || fail "/usr/bin/housekeeper-desktop is still there after removing it"
echo "OK: the AUR package builds, installs and removes on Arch Linux"
