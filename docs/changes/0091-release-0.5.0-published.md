# 0091: Release 0.5.0 published and checked

- **Date:** 2026-12-05
- **Branch / PR:** `chore/aur-0.5.0-checksum`, #81
- **Plan chunks:** none (release of the work prepared in [0090](0090-release-0.5.0.md))
- **Commits:** `fb90695`, and the commit list

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.5.0` source tarball (`bc9c5409…cc14f3`)
  instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push.
- **`CHANGELOG.md`:** removed the empty **Unreleased** heading now that 0.5.0 is published; 0.5.0 is the newest
  section.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner published [v0.5.0](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.5.0) on 2026-12-05 at
12:04 UTC; [0090](0090-release-0.5.0.md) prepared it. The tag `v0.5.0` was created on the merge of #80 (`25b2433`)
and pushed before the release was drafted ([0052](0052-release-0.2.0-published.md)). The owner asked to drop the empty
**Unreleased** heading after the release; the next user-facing change adds it back with its entry.

## How it was verified
- **The release:**
  - not a draft or a prerelease;
  - eleven assets attached;
  - the Release workflow ([47517721966](https://github.com/mhsiddiqui/housekeeper/actions/runs/47517721966)) ran on
    `25b2433` and succeeded.
- **Downloaded checks:**
  - All files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all ten.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF; `--version` printed `housekeeper 0.5.0`, and
    `housekeeper sources` read this machine's sources.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage printed
    `OK: housekeeper-0.5.0-x86_64.AppImage started, loaded its page and scanned`.
- **AUR source:** two separate downloads of the tag's source tarball had the same SHA-256
  (`bc9c5409…cc14f3`). In `archlinux:latest`, `updpkgsums` produced that same checksum, and `makepkg --verifysource`
  reported `housekeeper-0.5.0.tar.gz ... Passed`.

## Known limits and follow-ups
- **Not on the AUR** until the maintainer has an AUR account ([0065](0065-release-0.4.0-published.md)).
- **The `v0.5.0` tag is lightweight**, not annotated as [releasing](../development/releasing.md) describes; it points
  at the merge of #80 (`25b2433`). It was left as published rather than moving a tag a release already uses.
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **aarch64 assets** were tested by the Release workflow only, not after download.
