#!/bin/sh
# Installs the package that fits this distribution the way a person would, with the libraries it recommends from the
# distribution's repositories, and checks that the desktop app has everything it needs to start: its menu entry,
# metainfo and icons, and every library it links to (with a new enough glibc). Removes the package again. Run as root
# inside a distribution container, after scripts/test-package.sh:
#
#   scripts/test-desktop.sh <dist-dir>
#
# A distribution without WebKitGTK 4.1 (AlmaLinux 9 and 10) cannot run the desktop app; there the package must still
# install without it, and the command line works (decision D53).
set -eu

dist=$(cd "${1:?usage: test-desktop.sh <dist-dir>}" && pwd)

fail() { echo "FAIL: $*" >&2; exit 1; }
one() { set -- $1; [ -e "$1" ] || fail "no file matching $1"; echo "$1"; }

. /etc/os-release
echo "== desktop app on $PRETTY_NAME ($(uname -m))"

# Install the package with what it recommends, and say whether this system offers WebKitGTK 4.1 at all.
if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  # A container image is older than the archive it installs from, and a person's system is not. apt 3.2 (Ubuntu 26.04)
  # does not upgrade an installed package to satisfy a Recommends, and WebKitGTK needs newer libraries (libgcc-s1,
  # libstdc++6) than an old image has: the package would install without the desktop's libraries. So bring it up to date.
  apt-get upgrade -y -qq >/dev/null
  offers=$(apt-cache show libwebkit2gtk-4.1-0 >/dev/null 2>&1 && echo yes || echo no)
  apt-get install -y -qq "$(one "$dist/*.deb")" >/dev/null
  remove() { apt-get remove -y -qq housekeeper >/dev/null; }
elif command -v zypper >/dev/null; then
  offers=$(zypper --non-interactive search --provides 'libwebkit2gtk-4.1.so.0()(64bit)' >/dev/null 2>&1 && echo yes || echo no)
  # openSUSE's container images turn recommended packages off (zypp.conf.d/no-recommends.conf); desktops have them on.
  zypper --non-interactive install --recommends --allow-unsigned-rpm "$(one "$dist/*.rpm")"
  remove() { zypper --non-interactive remove housekeeper; }
elif command -v dnf >/dev/null; then
  offers=$([ -n "$(dnf -q repoquery --whatprovides 'libwebkit2gtk-4.1.so.0()(64bit)' 2>/dev/null)" ] && echo yes || echo no)
  dnf install -y "$(one "$dist/*.rpm")"
  remove() { dnf remove -y housekeeper; }
elif command -v pacman >/dev/null; then
  # pacman lists what a package recommends as optional dependencies, which it never installs itself.
  pacman -Syu --noconfirm --needed webkit2gtk-4.1 gtk3
  offers=yes
  pacman -U --noconfirm "$(one "$dist/*.pkg.tar.zst")"
  remove() { pacman --remove --noconfirm housekeeper; }
else
  fail "no supported package manager"
fi

command -v housekeeper >/dev/null || fail "the command line is not on PATH"
housekeeper --version

id=io.github.mhsiddiqui.housekeeper
for file in /usr/bin/housekeeper-desktop /usr/share/applications/$id.desktop /usr/share/metainfo/$id.metainfo.xml \
  /usr/share/icons/hicolor/scalable/apps/$id.svg /usr/share/icons/hicolor/128x128/apps/$id.png \
  /usr/share/icons/hicolor/symbolic/apps/$id-symbolic.svg; do
  [ -f "$file" ] || fail "the package did not install $file"
done
grep -qx 'Exec=housekeeper-desktop %F' /usr/share/applications/$id.desktop || fail "the menu entry does not start the app with the files it is given"
# "Open with" offers the app for the installer formats it knows.
for type in application/vnd.debian.binary-package application/x-rpm application/vnd.flatpak application/vnd.flatpak.ref \
  application/vnd.snap application/x-iso9660-appimage; do
  grep -q "^MimeType=.*$type;" /usr/share/applications/$id.desktop || fail "the menu entry does not offer the app for $type"
done

if [ "$offers" = yes ]; then
  # Every library resolves, and this system's glibc has every symbol version the app was built against.
  missing=$(ldd /usr/bin/housekeeper-desktop 2>&1 | grep -E 'not found|GLIBC' || true)
  [ -z "$missing" ] || { echo "$missing" >&2; fail "the desktop app cannot start: libraries missing"; }
  echo "OK: the desktop app finds every library it needs"
else
  echo "OK: $PRETTY_NAME offers no WebKitGTK 4.1; the package installed without it, so only the command line runs here"
fi

remove
[ ! -e /usr/bin/housekeeper-desktop ] || fail "/usr/bin/housekeeper-desktop is still there after removing the package"
echo "OK: desktop app on $PRETTY_NAME"
