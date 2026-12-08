# 0119: Release 0.7.1 published and checked; the AUR checksum filled in

- **Date:** 2026-12-08
- **Branch / PR:** `chore/release-0.7.1-published`, #109
- **Plan chunks:** none (release of the work prepared in [0118](0118-release-0.7.1.md))
- **Commits:** `4491dd7`, and the commit list

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.7.1` source tarball (`924e0ec7…e311c21f`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push to the AUR.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner published [v0.7.1](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.7.1), the fix of
[0117](0117-desktop-acl-fix.md); [0118](0118-release-0.7.1.md) prepared it. The tag `v0.7.1` is annotated and points at
the merge of #108 (`2058c61`).

## How it was verified
- **The release:** not a draft; its Release workflow run finished with `success`; eleven assets attached.
- **Downloaded checks:**
  - All ten files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all of them.
  - The x86_64 tarball's `housekeeper` printed `housekeeper 0.7.1`; the amd64 `.deb` reports `Version: 0.7.1-1`.
  - **The x86_64 AppImage, in a real window** (virtual display, software rendering, clicks with `xdotool`, an empty
    home): Cleanup listed the apt cache and said no leftovers or orphans; Storage listed 2170 items by source;
    Startup & defaults listed the autostart entries. None showed "not allowed by ACL", which 0.7.0's Cleanup did.
- **AUR source:** the tag's source tarball has SHA-256 `924e0ec7…e311c21f`. In `archlinux:latest`, `makepkg
  --verifysource` with this `PKGBUILD` reported `housekeeper-0.7.1.tar.gz ... Passed`, and `makepkg --printsrcinfo`
  produced the `.SRCINFO` to push with it.
- **Not checked:** the aarch64 AppImage and packages were not run, and the `.rpm` and Arch packages were not installed
  here (the workflow tests them on every supported distribution). With an empty home, the folders and last signs of
  use of Storage and the item details were not seen with data.

## Known limits and follow-ups
- **0.7.0** stays published with its broken desktop views; its AUR push was never made.
- **Not on the AUR** until the maintainer pushes `PKGBUILD` and `.SRCINFO` there (needs the AUR account and SSH key;
  [0065](0065-release-0.4.1-published.md)).
