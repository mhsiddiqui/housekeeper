# 0077: Release 0.4.3 published and checked

- **Date:** 2026-12-02
- **Branch / PR:** `chore/aur-0.4.3-checksum`, see the pull request
- **Plan chunks:** none (release of the work prepared in [0076](0076-release-0.4.3.md))
- **Commits:** see the pull request

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.4.3` source tarball (`bed22e3a…2ae4`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push.

## Why
The owner published [v0.4.3](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.4.3) on 2026-12-02 at
07:48 UTC; 0076 prepared it. The annotated tag `v0.4.3` was created on the merge of #66 (`2f5f9bc`) and pushed before
the release was drafted (0052).

## How it was verified
- **The release:**
  - not a draft or a prerelease;
  - eleven assets attached;
  - the Release workflow ([46835653630](https://github.com/mhsiddiqui/housekeeper/actions/runs/46835653630)) ran on
    `2f5f9bc` and succeeded on its first attempt. It is the first release built with the AppImage download checks of
    [0073](0073-appimage-build-downloads.md).
- **Downloaded checks:**
  - All files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all ten.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF; `--version` printed `housekeeper 0.4.3`.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage, on this machine:
    - The first run failed: the AppImage exited with code 0 within 45 seconds. Its output was not kept, so why is not
      known.
    - Run again, it printed `OK: housekeeper-0.4.3-x86_64.AppImage started, loaded its page and scanned`.
    - The Release workflow's own AppImage tests passed on both processors.
  - In `debian:stable` (Debian 13), on the downloaded `.deb`:
    - `scripts/test-package.sh` printed `OK: housekeeper_0.4.3-1_amd64.deb on Debian GNU/Linux 13 (trixie)`;
    - `scripts/test-desktop.sh` printed `OK: the desktop app finds every library it needs` and
      `OK: desktop app on Debian GNU/Linux 13 (trixie)`.
- **AUR source:** in `archlinux:latest`, `makepkg --verifysource` with the updated `PKGBUILD` downloaded the tag's
  tarball and reported `housekeeper-0.4.3.tar.gz ... Passed`. `makepkg --printsrcinfo` gave `pkgver = 0.4.3` and the
  checksum. Two separate downloads of the tarball had the same SHA-256.

## Known limits and follow-ups
- **Still not run:**
  - a real snap removal through the installed root helper (since 0.4.1);
  - an icon change from an installed 0.4.3 package. [0075](0075-change-app-icon.md) ran it from a build of the same
    code.
- **Not on the AUR** until the maintainer has an AUR account (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **aarch64 assets** were tested by the Release workflow only, not after download.
