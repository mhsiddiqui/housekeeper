# 0068: Prepare release 0.4.1

- **Date:** 2026-12-01
- **Branch / PR:** `chore/release-0.4.1`, see the pull request
- **Plan chunks:** none (release of the snap fix since 0.4.0)
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.4.1"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.4.1`, and `sha256sums=('SKIP')` until the tag's tarball exists. 0.4.0's
    checksum would not match 0.4.1's tarball. `updpkgsums` fills it in after the tag (step 6 of
    [releasing](../development/releasing.md)), as 0065 did for 0.4.0.
  - The metainfo: `<release version="0.4.1" date="2026-12-01"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.4.1 (2026-12-01)**, with a one-line summary, and a new empty
  **Unreleased** section above it. Its one entry, under **Fixed**, is the snap fix.

## Why
The 0.4.0 packages cannot remove or install snaps ([0066](0066-snap-root-helper.md)): `snap` fails with "access denied
(try with sudo)" whenever Housekeeper runs it. That is a bug fix with no new feature and no change to `list --json`
(`schema` 2), so it is a patch version under [Semantic Versioning](https://semver.org/).

The `sha2` update ([0067](0067-yanked-sha2.md)) changes nothing users see and is not in the changelog. Per 0052, the tag
goes on this pull request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` updated both lock files to 0.4.1.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.4.1`.
- `appstreamcli validate --no-net` passed on the metainfo with the new release.
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.4.1` attaches the packages, the AppImages and `SHA256SUMS`.
  A follow-up record checks them.
  - The same record should report a real snap removal through the installed 0.4.1 helper, which 0066 could not run.
- **AUR:** not published there yet. AUR account registration is suspended (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
