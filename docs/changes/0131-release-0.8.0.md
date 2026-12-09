# 0131: Prepare release 0.8.0

- **Date:** 2026-12-09
- **Branch / PR:** `chore/release-0.8.0`, #121
- **Plan chunks:** Phase 9 (9.1, 9.2), Phase 10 (review follow-ups), signed releases (0128), tidy tables (0129), AppImage icon fix (0130)
- **Commits:** (to be filled before merge)

## What changed
- **Versions:** `version = "0.8.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.8.0`, `pkgrel=1`, and `sha256sums=('SKIP')`, since the old checksum is of the 0.7.1 tarball, until the tag's tarball exists.
  - The metainfo: `<release version="0.8.0" date="2026-12-09"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.8.0 (2026-12-09)**, with a summary line and a new empty **Unreleased** section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
Phase 9 (Home) and Phase 10 (Housekeeping) are complete, plus signed releases, desktop UI refinements, and the AppImage icon fix. The owner asked for this release as 0.8.0; before 1.0 a minor version is the one that adds capabilities, and `list --json` keeps its schema. Per [0052](0052-release-0.2.0-published.md), the tag goes on this pull request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; both lock files now name 0.8.0.
- `cargo run --quiet --bin housekeeper -- --version` printed `housekeeper 0.8.0`.
- `appstreamcli validate --no-net packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml` reported `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.8.0` attaches the packages, the AppImages and `SHA256SUMS`. A follow-up record checks them and fills in the `PKGBUILD`'s checksum.
- **AUR:** not published there yet. AUR account registration is suspended ([0065](0065-release-0.4.1-published.md)).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).