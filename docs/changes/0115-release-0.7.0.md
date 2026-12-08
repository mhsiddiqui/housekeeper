# 0115: Prepare release 0.7.0

- **Date:** 2026-12-08
- **Branch / PR:** `chore/release-0.7.0`, #105
- **Plan chunks:** none (releases Phase 10, Housekeeping: 10.1 to 10.8)
- **Commits:** `9e728eb`, and the commit list

## What changed
- **Versions:** `version = "0.7.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.7.0`, `pkgrel=1`, and `sha256sums=('SKIP')`, since the old checksum is of the
    0.6.1 tarball, until the tag's tarball exists.
  - The metainfo: `<release version="0.7.0" date="2026-12-08"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.7.0 (2026-12-08)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
The owner asked for the release of Phase 10 (changes 0106 to 0113): `storage`, `leftovers`, `caches`, `orphans`,
`startup` and `defaults` with their changes, the last sign of use, and the desktop app's views for them. It adds
capability, so it is a minor version. Per [0052](0052-release-0.2.0-published.md), the tag goes on this pull request's
merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; both lock files now name 0.7.0.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.7.0`.
- `appstreamcli validate --no-net` on the metainfo reported `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Not published yet:** tagging the merge commit, publishing the GitHub release, checking its assets and the AUR are
  [releasing](../development/releasing.md) steps 3 to 6; a follow-up record covers them and fills in the `PKGBUILD`'s
  checksum.
- **Signing:** packages are still not signed.
