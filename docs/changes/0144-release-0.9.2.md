# 0144: Prepare release 0.9.2

- **Date:** 2026-12-14
- **Branch / PR:** `chore/release-0.9.2`
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.9.2"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.9.2` (`pkgrel=1`, `sha256sums=('SKIP')` until the tag's tarball exists).
  - The metainfo: `<release version="0.9.2" date="2026-12-14"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.9.2 (2026-12-14)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
Two changes for users since 0.9.1: "Check for updates" in Help & about looks only at Housekeeper's own releases and
"Update Housekeeper…" no longer checks everything first ([0143](0143-check-own-update-only.md), D80); Storage and
Cleanup keep their results between visits instead of loading every time ([0140](0140-keep-storage-and-cleanup.md), D79).
The owner wants it to test updating from 0.9.1, which has the fix of [0139](0139-self-update-survives-closing.md).

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; the only changes in both lock files are
  the nine crates' versions, 0.9.1 to 0.9.2.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.9.2`.
- `appstreamcli validate --no-net` on the metainfo: `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages and tests them on every supported
  distribution; the Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **The update test this release is for:** on 0.9.1, Updates (or About → Check for updates) should offer 0.9.2 and
  Update Housekeeper… should open its install review as soon as the download is done; closing the app between the
  two should leave the update on offer. Not tried by me: it needs the published release and the root helper.
- Not seen on screen, from earlier records: a refresh after a change in Storage and Cleanup, the ten-minute rule, and the
  About card's "newer version available" and "cannot tell" texts.
- **Assets and AUR:** publishing the GitHub release from tag `v0.9.2` attaches the packages, the AppImages,
  `SHA256SUMS` and its signature; a follow-up record checks them and fills in the `PKGBUILD`'s checksum
  ([releasing](../development/releasing.md)).
- **Signing:** packages are still not signed; their checksums are ([releasing](../development/releasing.md)).
