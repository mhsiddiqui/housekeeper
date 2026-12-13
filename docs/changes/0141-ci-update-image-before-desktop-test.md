# 0141: Bring the apt image up to date before the desktop test

- **Date:** 2026-12-13
- **Branch / PR:** `fix/ci-update-image-before-desktop-test`
- **Commits:** see the pull request

## What changed
- `scripts/test-desktop.sh`: on apt systems it runs `apt-get upgrade -y` after `apt-get update`, before installing the
  package.
- `README.md`: a sentence in the desktop app's requirements: on apt 3.2 systems (Ubuntu 26.04), update first, or the
  app can install without WebKitGTK; `sudo apt install libwebkit2gtk-4.1-0` adds it.

## Why
`packages / test (ubuntu:latest)` failed on x86_64 and aarch64 at `scripts/test-desktop.sh` ("the desktop app cannot
start: libraries missing") on pull requests #129 and #130, with no change to packaging. Reproduced locally in a freshly
pulled `ubuntu:latest` (Ubuntu 26.04.1, apt 3.2.1): `apt-get install ./housekeeper.deb` installs the package and
squashfs-tools but not `libwebkit2gtk-4.1-0` or GTK, which it lists under "Recommended packages". apt's old solver
(`-o APT::Solver=internal`) installs them. The cause is the image being older than the archive: 24 packages were
upgradable (`libgcc-s1`, `libstdc++6`, `gcc-16-base`, `libc6`…), the current WebKitGTK (2.52.6-0ubuntu0.26.04.2) needs the
newer ones, and apt 3.2's solver does not upgrade an installed package to satisfy a Recommends. After
`apt-get upgrade` the libraries are installed with the package. The 0.9.0 release's run, a few days earlier, passed:
the archive moved, not Housekeeper.

## How it was verified
- In `ubuntu:latest` (amd64), before: `scripts/test-desktop.sh` failed with the libraries listed as not found; after
  the change: `OK: the desktop app finds every library it needs`.
- The other distributions run in this pull request's CI; apt images other than `ubuntu:latest` were not run locally.

## Known limits and follow-ups
- A real system that is not up to date and has none of the GTK and WebKitGTK libraries gets the package without them
  (the packages only recommend them, D53); the README now says what to do. A `Depends` would stop that but would break
  installing the command line alone on a server.
- Not run locally: aarch64, which fails the same way in CI.
