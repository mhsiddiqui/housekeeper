# 0142: Prepare release 0.9.1

- **Date:** 2026-12-13
- **Branch / PR:** `chore/release-0.9.1`
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.9.1"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.9.1` (`pkgrel=1`, `sha256sums=('SKIP')` until the tag's tarball exists).
  - The metainfo: `<release version="0.9.1" date="2026-12-13"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.9.1 (2026-12-13)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md). Number 0140 belongs to an open pull request (#130, keeping
  Storage's and Cleanup's results) and is not in this release.

## Why
Updating Housekeeper from the app lost the update if the app was closed between the download and the install review
([0139](0139-self-update-survives-closing.md)). The owner wants it released to test updating from the app.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; the only changes in both lock files are
  the nine crates' versions, 0.9.0 to 0.9.1.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.9.1`.
- `appstreamcli validate --no-net` on the metainfo: `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages and tests them on every supported
  distribution; the Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Testing the fix needs two releases.** The fix is in the version that does the updating. Updating 0.9.0 to 0.9.1
  runs 0.9.0's code (download only, update dropped from the stored check, install review only in the open window), so
  it can still lose the update when the app is closed in between. The fixed flow shows when 0.9.1 updates to a later
  release.
- **Assets and AUR:** publishing the GitHub release from tag `v0.9.1` attaches the packages, the AppImages,
  `SHA256SUMS` and its signature; a follow-up record checks them and fills in the `PKGBUILD`'s checksum
  ([releasing](../development/releasing.md)).
- **Signing:** packages are still not signed; their checksums are ([releasing](../development/releasing.md)).
