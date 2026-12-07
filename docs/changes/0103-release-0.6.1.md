# 0103: Prepare release 0.6.1

- **Date:** 2026-12-07
- **Branch / PR:** `chore/release-0.6.1`, #93
- **Plan chunks:** none (the fixes of [0102](0102-desktop-ui-fixes.md))
- **Commits:** `cccf52f`, and the commit list

## What changed
- **Versions:** `version = "0.6.1"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.6.1`, `pkgrel=1`, and `sha256sums=('SKIP')`, since the old checksum is of the
    0.6.0 tarball, until the tag's tarball exists.
  - The metainfo: `<release version="0.6.1" date="2026-12-07"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.6.1 (2026-12-07)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner asked for a release of the desktop fixes of [0102](0102-desktop-ui-fixes.md). They fix problems and add no
capability, so it is a patch version. Per [0052](0052-release-0.2.0-published.md), the tag goes on this pull request's
merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; both lock files now name 0.6.1.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.6.1`.
- `appstreamcli validate --no-net packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml` reported
  `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Not published yet:** tagging the merge commit, publishing the GitHub release, checking its assets and the AUR are
  [releasing](../development/releasing.md) steps 3 to 6; a follow-up record covers them and fills in the `PKGBUILD`'s
  checksum.
- **Signing:** packages are still not signed.
