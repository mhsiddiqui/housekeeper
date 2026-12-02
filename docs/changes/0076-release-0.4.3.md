# 0076: Prepare release 0.4.3

- **Date:** 2026-12-02
- **Branch / PR:** `chore/release-0.4.3`, see the pull request
- **Plan chunks:** none (release of the desktop changes since 0.4.2)
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.4.3"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.4.3`, and `sha256sums=('SKIP')` until the tag's tarball exists.
  - The metainfo: `<release version="0.4.3" date="2026-12-02"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.4.3 (2026-12-02)**, with a one-line summary, and a new empty
  **Unreleased** section above it.
  - Added: changing an app's menu icon ([0075](0075-change-app-icon.md)).
  - Changed: the file chooser in Install from file, and sorting Installed by column
    ([0074](0074-desktop-file-chooser-column-sort.md)).

## Why
The owner asked for this release, as 0.4.3. Changing an icon is new, which Semantic Versioning would count as a minor
version (0.4.0 was one, 0064). The owner chose a patch number: nothing that worked in 0.4.2 works differently except
in the desktop app's own views, and `list --json` is unchanged (`schema` 2). Per 0052, the tag goes on this pull
request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` updated both lock files to 0.4.3.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.4.3`.
- `appstreamcli validate --no-net` passed on the metainfo with the new release.
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.4.3` attaches the packages, the AppImages and `SHA256SUMS`. A
  follow-up record checks them and fills in the `PKGBUILD`'s checksum.
- **AUR:** not published there yet. AUR account registration is suspended (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
