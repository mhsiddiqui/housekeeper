# 0072: Release 0.4.2 published and checked

- **Date:** 2026-12-01
- **Branch / PR:** `chore/aur-0.4.2-checksum`, see the pull request
- **Plan chunks:** none (release of the work prepared in [0071](0071-release-0.4.2.md))
- **Commits:** see the pull request

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.4.2` source tarball (`5678bb15…2eb7`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push.

## Why
The owner published [v0.4.2](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.4.2) on 2026-12-01 at
17:24 UTC; 0071 prepared it. The annotated tag `v0.4.2` was created on the merge of #61 (`ac75f86`) and pushed before
the release was drafted (0052).

## How it was verified
- **The release:**
  - not a draft or a prerelease;
  - eleven assets attached;
  - the Release workflow ([46702805279](https://github.com/mhsiddiqui/housekeeper/actions/runs/46702805279)) ran on
    `ac75f86` and succeeded on its first attempt.
  - #61's own CI had needed two re-runs of the aarch64 AppImage build (record 0073, #62).
- **Downloaded checks:**
  - All files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all ten.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF; `--version` printed `housekeeper 0.4.2`.
  - The `.deb` recommends `libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, squashfs-tools` (new in this release:
    squashfs-tools).
  - `scripts/test-appimage.sh` ran on the downloaded x86_64 AppImage, on this machine. It printed
    `OK: housekeeper-0.4.2-x86_64.AppImage started, loaded its page and scanned`.
  - In `debian:stable` (Debian 13), on the downloaded `.deb`:
    - `scripts/test-package.sh` printed `OK: housekeeper_0.4.2-1_amd64.deb on Debian GNU/Linux 13 (trixie)`;
    - `scripts/test-desktop.sh` printed `OK: the desktop app finds every library it needs` and
      `OK: desktop app on Debian GNU/Linux 13 (trixie)`;
    - afterwards `dpkg -s squashfs-tools` reported `install ok installed`, so installing with recommends brought it in.
- **AUR source:** in `archlinux:latest`, `makepkg --verifysource` with the updated `PKGBUILD` downloaded the tag's
  tarball and reported `housekeeper-0.4.2.tar.gz ... Passed`. `makepkg --printsrcinfo` gave `pkgver = 0.4.2` and the
  checksum. Two separate downloads of the tarball had the same SHA-256.

## Known limits and follow-ups
- **Still not run:**
  - a real snap removal through the installed root helper (since 0.4.1);
  - the new DwarFS icon path from an installed 0.4.2 package. [0070](0070-appimage-icons.md) ran it from a build of the
    same code.
- **Not on the AUR** until the maintainer has an AUR account (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **aarch64 assets** were tested by the Release workflow only, not after download.
