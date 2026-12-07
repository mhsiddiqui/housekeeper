# 0100: Prepare release 0.6.0

- **Date:** 2026-12-07
- **Branch / PR:** `chore/release-0.6.0`, #90
- **Plan chunks:** Phase 8 (8.1–8.7), see [plan](../planning/plan.md)
- **Commits:** `3aa386e`, and the commit list

## What changed
- **Versions:** `version = "0.6.0"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.6.0`, `pkgrel=1`, and `sha256sums=('SKIP')`, since the old checksum is of the
    0.5.0 tarball, until the tag's tarball exists.
  - The metainfo: `<release version="0.6.0" date="2026-12-07"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.6.0 (2026-12-07)**, with a summary line and a new empty **Unreleased**
  section above it. Its **Changed** list gained the privacy correction below.
- **README, Privacy and safety:** "Housekeeper makes no network connections" was false since 7.7 (0.5.0) gave
  Housekeeper its own web client (D61). It now says there is no account and no telemetry, that listing, showing,
  planning, removing and changing the environment need no network, and what does reach it: update checks, what's new,
  and updates. Those use the package tools' own repositories, and Housekeeper's own HTTPS GET requests to PyPI, the
  crates.io index, GitHub's releases and the address an AppImage's update information names. The endpoints were read
  from the callers of `Host::fetch` (`published.rs`, `sources/appimage.rs`, `zsync.rs`).
- **Docs:** this record and its row in [changes](README.md).

## Why
Phase 8 is complete: Housekeeper shows every variable, `PATH` change and alias the shells and apps get and where each
is set, suggests fixes, changes them with a copy of every file and undo, keeps secrets in the system keyring, and does
all of it in the desktop app too. The owner asked for the release. Before 1.0 a minor version is the one that adds
capabilities; `list --json` keeps its schema. Per [0052](0052-release-0.2.0-published.md), the tag goes on this pull
request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` finished; both lock files now name 0.6.0.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.6.0`.
- `appstreamcli validate --no-net packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml` reported
  `Validation was successful.`
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.6.0` attaches the packages, the AppImages and `SHA256SUMS`. A
  follow-up record checks them and fills in the `PKGBUILD`'s checksum.
- **AUR:** not published there yet. AUR account registration is suspended ([0065](0065-release-0.4.1-published.md)).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **Known gaps carried over, not fixed here:** a conditional `PATH=` replacement can hide earlier folders in the PATH
  view (seen on openSUSE), and `zypper` exiting 106 on a partial mirror fails the update check.
