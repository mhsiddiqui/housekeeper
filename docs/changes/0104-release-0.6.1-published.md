# 0104: Release 0.6.1 published and checked; the AUR checksum filled in

- **Date:** 2026-12-08
- **Branch / PR:** `chore/release-0.6.1-published`, #94
- **Plan chunks:** none (release of the work prepared in [0103](0103-release-0.6.1.md))
- **Commits:** `5c88d54`, and the commit list

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.6.1` source tarball (`185c3589…c778cf`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push to the AUR.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner published [v0.6.1](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.6.1) on 2026-12-08;
[0103](0103-release-0.6.1.md) prepared it. The tag `v0.6.1` is annotated and points at the merge of #93 (`72d902b`).

## How it was verified
- **The release:** not a draft or a prerelease; eleven assets attached.
- **Downloaded checks:**
  - All ten files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all of them.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF and printed `housekeeper 0.6.1`.
  - The amd64 `.deb` reports `Package: housekeeper`, `Version: 0.6.1-1`, `Architecture: amd64`.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage printed
    `OK: housekeeper-0.6.1-x86_64.AppImage started, loaded its page and scanned`.
- **AUR source:** two separate downloads of the tag's source tarball had the same SHA-256 (`185c3589…c778cf`). In
  `archlinux:latest`, `makepkg --verifysource` with this `PKGBUILD` and that tarball reported
  `housekeeper-0.6.1.tar.gz ... Passed`.
- **Not checked:** the Release workflow's own run was not looked at (the assets' presence is its result); the aarch64
  AppImage and packages were not run, and the `.rpm` and Arch packages were not installed. The workflow tests every
  package and the AppImages on every supported distribution before it attaches them.

## Known limits and follow-ups
- **Not on the AUR** until the maintainer pushes `PKGBUILD` and `.SRCINFO` there (needs the AUR account and SSH key;
  [0065](0065-release-0.4.1-published.md)).
- **The empty Unreleased heading stays** in `CHANGELOG.md`, as [releasing](../development/releasing.md) describes.
