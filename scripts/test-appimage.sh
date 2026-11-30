#!/bin/sh
# Starts the AppImage on a virtual display, as a user with no Housekeeper package installed, and checks that its page
# loaded and asked its backend to scan: the scan it stores is the proof (decision D53).
#
#   scripts/test-appimage.sh <dist-dir>
#
# Needs xvfb-run, and the graphics and font libraries a desktop has, which AppImages leave to the system (the AppImage
# project's exclude list: libfontconfig1 libfreetype6 libfribidi0 libharfbuzz0b libx11-6 libx11-xcb1 libxcb1 libgl1
# libegl1 libgles2 libdrm2 libgbm1 libwayland-client0 libexpat1 on Debian and Ubuntu). Runs the AppImage without FUSE
# (APPIMAGE_EXTRACT_AND_RUN), as CI runners have none.
set -eu

dist=$(cd "${1:?usage: test-appimage.sh <dist-dir>}" && pwd)

# Fails with the app's output, also as a CI annotation (job logs need admin rights to read; annotations do not).
fail() {
  echo "FAIL: $*" >&2
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    printf '::error title=AppImage::%s%%0A%s\n' "$*" "$(tail -n 25 "${log:-/dev/null}" | sed ':a;N;$!ba;s/%/%25/g;s/\n/%0A/g')"
  fi
  exit 1
}
one() { set -- $1; [ -e "$1" ] || fail "no file matching $1"; echo "$1"; }

# Downloads (a release's, a CI artifact's) are not executable; a person runs chmod +x first, and so does this.
appimage=$(one "$dist/*.AppImage")
chmod +x "$appimage"

# A home of its own: the scan the app stores lands in it, and nothing of the runner's user is touched.
home=$(mktemp -d)
log=$(mktemp)
code=0
env -u XDG_CACHE_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u XDG_CONFIG_HOME HOME="$home" APPIMAGE_EXTRACT_AND_RUN=1 \
  timeout --kill-after=5 45 xvfb-run -a "$appimage" > "$log" 2>&1 || code=$?
# timeout's 124: still running after 45 seconds, as an app that started does.
[ "$code" = 124 ] || { cat "$log" >&2; fail "the AppImage exited with code $code within 45 seconds"; }
! grep -q 'panicked' "$log" || { cat "$log" >&2; fail "the AppImage panicked"; }
[ -s "$home/.cache/housekeeper/scan.json" ] \
  || { cat "$log" >&2; fail "the AppImage started but its page never had the backend scan"; }
echo "OK: $(basename "$appimage") started, loaded its page and scanned"
