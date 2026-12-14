# 0149: Prepare release 0.10.0

- **Date:** 2026-12-14
- **Branch / PR:** `chore/release-0.10.0`
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.10.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:** `packaging/aur/PKGBUILD`: `pkgver=0.10.0` (`sha256sums=('SKIP')` until the tag's tarball exists); the
  metainfo has `<release version="0.10.0" date="2026-12-14"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.10.0 (2026-12-14)**, with a summary line and a new empty **Unreleased**
  section above it.
- **Docs:** this record and its row in [changes](README.md).

## Why
A minor version, since before 1.0 a minor may remove commands: it removes `housekeeper startup` and `housekeeper
defaults` ([0145](0145-remove-startup-and-defaults.md)) and adds profiles of the environment
([0148](0148-environment-profiles.md), D82). It also keeps Environment's result between visits
([0146](0146-keep-environment-result.md)) and makes updating Housekeeper end with "Install and restart", with the
download in a folder of its own and removed once installed ([0147](0147-self-update-install-and-restart.md), D81).

JSON output: `housekeeper history --json` prints `"change": "retired"` for entries of the removed kinds (they were
`startup` and `defaults`); no `schema` field changes.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri`; the only changes in both lock files are the
  nine crates' versions, 0.9.2 to 0.10.0.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.10.0`.
- `appstreamcli validate --no-net` on the metainfo: `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages and tests them on every supported
  distribution; the Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **The update test this release is for:** on 0.9.2, Update Housekeeper… downloads 0.10.0 (into `~/Downloads`, as 0.9.2
  does) and opens its install review. 0.9.2 then asks to close and open it again by hand. The "Install and restart"
  window, the cache folder and the restart are first seen when updating from 0.10.0 to the release after it. None of that
  was run for real: it needs a published release newer than the installed one and the root helper.
- **Assets and AUR:** publishing the GitHub release from tag `v0.10.0` attaches the packages, the AppImages,
  `SHA256SUMS` and its signature; a follow-up record checks them and fills in the `PKGBUILD`'s checksum
  ([releasing](../development/releasing.md)).
- **Signing:** packages are still not signed; their checksums are.
