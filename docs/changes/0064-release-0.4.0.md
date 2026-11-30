# 0064: Prepare release 0.4.0

- **Date:** 2026-11-30
- **Branch / PR:** `chore/release-0.4.0`, #54
- **Plan chunks:** none (release of the Phase 6 work since 0.3.0; see [plan](../planning/plan.md))
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.4.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:** `pkgver=0.4.0` in `packaging/aur/PKGBUILD`, and `<release version="0.4.0" date="2026-11-30"/>` at the
  top of the metainfo's `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.4.0 (2026-11-30)**, with a new empty **Unreleased** section above it.
  - It gained a short summary: Housekeeper now has a desktop app.
  - The first entry no longer says the app is "built from source for now", since this release packages it.
  - Every entry was already under **Added**.

## Why
Phase 6 is done (0060–0063): the desktop app, its remove, install, Activity and History views, its settings, and its
packages. These are new features, so this is a minor version under [Semantic Versioning](https://semver.org/) before
1.0. `list --json` is unchanged (`schema` 2).

It is the first release with the desktop crate, the `PKGBUILD` and the metainfo. The Release workflow checks that all
three carry the tag's version (0063). The steps follow [releasing](../development/releasing.md). Per 0052, the tag goes
on this pull request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` passed and updated both lockfiles to 0.4.0.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.4.0`.
- `appstreamcli validate --no-net` passed on the metainfo with the new release.
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.4.0` attaches the packages, the AppImages and `SHA256SUMS`.
  A follow-up record checks the attached assets, as 0059 did.
- **AUR:** publishing there is by hand after the tag (step 6 of [releasing](../development/releasing.md)). It needs the
  maintainer's AUR account and SSH key.
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
