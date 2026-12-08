# 0116: Release 0.7.0 published and checked; the AUR checksum filled in

- **Date:** 2026-12-08
- **Branch / PR:** `chore/release-0.7.0-published`, #106
- **Plan chunks:** none (release of the work prepared in [0115](0115-release-0.7.0.md))
- **Commits:** `ca5972b`, and the commit list

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.7.0` source tarball (`93e021ca…ccf03f4`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push to the AUR.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner published [v0.7.0](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.7.0); [0115](0115-release-0.7.0.md)
prepared it. The tag `v0.7.0` is annotated and points at the merge of #105 (`405324f`).

## How it was verified
- **The release:** not a draft; its Release workflow run finished with `success`; eleven assets attached.
- **Downloaded checks:**
  - All ten files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all of them.
  - The x86_64 tarball's `housekeeper` printed `housekeeper 0.7.0`.
  - The amd64 `.deb` reports `Package: housekeeper`, `Version: 0.7.0-1`.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage printed
    `OK: housekeeper-0.7.0-x86_64.AppImage started, loaded its page and scanned`.
- **AUR source:** the tag's source tarball has SHA-256 `93e021ca…ccf03f4`. In `archlinux:latest`, `makepkg
  --verifysource` with this `PKGBUILD` and that tarball reported `housekeeper-0.7.0.tar.gz ... Passed`, and
  `makepkg --printsrcinfo` produced the `.SRCINFO` to push with it.
- **Not checked:** the aarch64 AppImage and packages were not run, and the `.rpm` and Arch packages were not installed
  here. The workflow tests every package and the AppImages on every supported distribution before it attaches them.

## Known limits and follow-ups
- **Not on the AUR** until the maintainer pushes `PKGBUILD` and `.SRCINFO` there (needs the AUR account and SSH key;
  [0065](0065-release-0.4.1-published.md)).
