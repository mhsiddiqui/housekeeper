# 0069: Release 0.4.1 published and checked

- **Date:** 2026-12-01
- **Branch / PR:** `chore/aur-0.4.1-checksum`, see the pull request
- **Plan chunks:** none (release of the work prepared in [0068](0068-release-0.4.1.md))
- **Commits:** see the pull request

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.4.1` source tarball (`481d1cb4…891f`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push.

## Why
The owner published [v0.4.1](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.4.1) on 2026-12-01 at
07:12 UTC; 0068 prepared it. The annotated tag `v0.4.1` was created on the merge of #58 (`a7011ec`) and pushed before
the release was drafted (0052).

## How it was verified
- **The release:**
  - not a draft or a prerelease;
  - eleven assets attached;
  - the Release workflow ([46596485481](https://github.com/mhsiddiqui/housekeeper/actions/runs/46596485481)) ran on
    `a7011ec` and succeeded.
- **Downloaded checks:**
  - All files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all ten.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF; `--version` printed `housekeeper 0.4.1`.
  - `scripts/test-appimage.sh` ran on the downloaded x86_64 AppImage, on this machine. It printed
    `OK: housekeeper-0.4.1-x86_64.AppImage started, loaded its page and scanned`.
  - In `debian:stable` (Debian 13), on the downloaded `.deb`:
    - `scripts/test-package.sh` printed `OK: housekeeper_0.4.1-1_amd64.deb on Debian GNU/Linux 13 (trixie)`;
    - `scripts/test-desktop.sh` printed `OK: the desktop app finds every library it needs` and
      `OK: desktop app on Debian GNU/Linux 13 (trixie)`.
- **AUR source:** in `archlinux:latest`, `makepkg --verifysource` with the updated `PKGBUILD` downloaded the tag's
  tarball and reported `housekeeper-0.4.1.tar.gz ... Passed`. `makepkg --printsrcinfo` gave `pkgver = 0.4.1` and the
  checksum. Two separate downloads of the tarball had the same SHA-256.

## Known limits and follow-ups
- **No real snap removal yet.** Removing a snap through the installed 0.4.1 root helper, the point of this release, has
  not been run. It needs the package installed on a machine with snaps and an administrator's password.
- **Not on the AUR** until the maintainer has an AUR account (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **aarch64 assets** were tested by the Release workflow only, not after download.
