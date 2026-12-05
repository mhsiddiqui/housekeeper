# 0090: Prepare release 0.5.0

- **Date:** 2026-12-05
- **Branch / PR:** `chore/release-0.5.0`, #80
- **Plan chunks:** Phase 7 (7.1–7.11), see [plan](../planning/plan.md)
- **Commits:** `d8032d5`, and the commit list

## What changed
- **Versions:** `version = "0.5.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.5.0`, `pkgrel=1`, and `sha256sums=('SKIP')` until the tag's tarball exists.
  - The metainfo: `<release version="0.5.0" date="2026-12-05"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.5.0 (2026-12-05)**, with a one-line summary, and a new empty
  **Unreleased** section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
Phase 7 is complete: Housekeeper can check every source for updates, show what is new, install reviewed updates, and
hold packages with each tool's own hold, from the command line and the desktop app. The owner asked for this release as
0.5.0; before 1.0 a minor version is the one that adds capabilities, and `list --json` keeps schema 2. Per
[0052](0052-release-0.2.0-published.md), the tag goes on this pull request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; both lock files now name 0.5.0.
- `cargo run --quiet --bin housekeeper -- --version` printed `housekeeper 0.5.0`.
- `appstreamcli validate --no-net packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml` reported
  `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.5.0` attaches the packages, the AppImages and `SHA256SUMS`. A
  follow-up record checks them and fills in the `PKGBUILD`'s checksum.
- **AUR:** not published there yet. AUR account registration is suspended ([0065](0065-release-0.4.1-published.md)).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
