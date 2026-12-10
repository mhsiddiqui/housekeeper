# 0138: Prepare release 0.9.0

- **Date:** 2026-12-10
- **Branch / PR:** `chore/release-0.9.0`
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.9.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.9.0` (`pkgrel=1`, `sha256sums=('SKIP')` until the tag's tarball exists).
  - The metainfo: `<release version="0.9.0" date="2026-12-10"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.9.0 (2026-12-10)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
Since 0.8.0 the desktop app gained Housekeeper under "Open with" for installer files with one window at a time
([0134](0134-open-with-housekeeper.md)), one Activity view instead of Activity and History
([0136](0136-merge-activity-and-history.md)), an About card with the version and a check for updates
([0137](0137-about-and-check-for-updates.md)), and a Storage spacing fix ([0135](0135-storage-note-spacing.md)); the
documentation was also split into a user README and developer docs (0132, 0133). Before 1.0 a minor version may
change behaviour.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; the only changes in both lock files
  are the nine crates' versions, 0.8.0 to 0.9.0.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.9.0`.
- `appstreamcli validate --no-net` on the metainfo: `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages and tests them on every supported
  distribution (including `scripts/test-desktop.sh` and `scripts/test-appimage.sh`, which 0134 changed and could not
  run locally). The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Not yet seen on screen** (see 0136, 0137): the Now section of Activity with a running change, Undo from Activity,
  a real "Check for updates" finishing, and "Open with" from a file manager with the installed package. Try them on the
  built package before publishing.
- **Assets and AUR:** publishing the GitHub release from tag `v0.9.0` attaches the packages, the AppImages,
  `SHA256SUMS` and its signature; a follow-up record checks them, fills in the `PKGBUILD`'s checksum and says whether the
  AUR package was published ([releasing](../development/releasing.md)).
- **Signing:** packages are still not signed; their checksums are ([releasing](../development/releasing.md)).
