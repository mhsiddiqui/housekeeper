# 0101: Release 0.6.0 published and checked

- **Date:** 2026-12-07
- **Branch / PR:** `chore/release-0.6.0-published`, #91
- **Plan chunks:** none (release of the work prepared in [0100](0100-release-0.6.0.md))
- **Commits:** `cd0198d`, and the commit list

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.6.0` source tarball (`158f01d4…c190160`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push to the AUR.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner published [v0.6.0](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.6.0) on 2026-12-07;
[0100](0100-release-0.6.0.md) prepared it. The tag `v0.6.0` is annotated and points at the merge of #90 (`51ac1e3`);
it was created and pushed before the release was drafted ([0052](0052-release-0.2.0-published.md)).

## How it was verified
- **The release:**
  - not a draft or a prerelease;
  - eleven assets attached;
  - the Release workflow ([47823728728](https://github.com/mhsiddiqui/housekeeper/actions/runs/47823728728)) ran on
    `51ac1e3` and succeeded.
- **Downloaded checks:**
  - All ten files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all of them.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF and printed `housekeeper 0.6.0`. The aarch64
    tarball's is a statically linked aarch64 ELF (not run here).
  - The amd64 `.deb` reports `Package: housekeeper`, `Version: 0.6.0-1`, `Architecture: amd64`. The `.rpm`, `.pkg.tar.zst` and arm64 packages were checksummed only.
  - `housekeeper env fix` from the tarball, on a throwaway home whose `.bashrc` set `JAVA_HOME` and put one folder on
    `PATH` twice, listed `menu-lacks:variable:JAVA_HOME` and `repeated:path:/tmp/hk-rel/h/t`.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage printed
    `OK: housekeeper-0.6.0-x86_64.AppImage started, loaded its page and scanned`.
- **AUR source:** two separate downloads of the tag's source tarball had the same SHA-256 (`158f01d4…c190160`). In
  `archlinux:latest`, `makepkg --verifysource` with this `PKGBUILD` and that tarball reported
  `housekeeper-0.6.0.tar.gz ... Passed`.
- **Not checked:** the aarch64 AppImage and packages were not run, and the `.rpm` and Arch packages were not
  installed. The Release workflow tested every package and the AppImages on every supported distribution before it
  attached them.

## Known limits and follow-ups
- **Not on the AUR** until the maintainer pushes `PKGBUILD` and `.SRCINFO` there (needs the AUR account and SSH key;
  [0065](0065-release-0.4.0-published.md)).
- **The empty Unreleased heading stays** in `CHANGELOG.md`, as [releasing](../development/releasing.md) describes.
