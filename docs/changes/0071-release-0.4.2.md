# 0071: Prepare release 0.4.2

- **Date:** 2026-12-01
- **Branch / PR:** `chore/release-0.4.2`, see the pull request
- **Plan chunks:** none (release of the AppImage icon fix since 0.4.1)
- **Commits:** see the pull request

## What changed
- **Versions:** `version = "0.4.2"` in the root `Cargo.toml` (under `[workspace.package]`) and in
  `crates/desktop/src-tauri/Cargo.toml`. Both `Cargo.lock` files were updated by `cargo check`.
- **Packaging:**
  - `packaging/aur/PKGBUILD`: `pkgver=0.4.2`, and `sha256sums=('SKIP')` until the tag's tarball exists. `updpkgsums`
    or the checksum of the downloaded tarball fills it in after the tag, as [0069](0069-release-0.4.1-published.md) did.
  - The metainfo: `<release version="0.4.2" date="2026-12-01"/>` at the top of `<releases>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.4.2 (2026-12-01)**, with a one-line summary, and a new empty
  **Unreleased** section above it.
  - Fixed: icons for DwarFS AppImages, and the `-anylinux` version.
  - Changed: the generic icon, and the squashfs-tools recommendation.

## Why
0.4.1 installs AppImages built with uruntime, such as Pinta's "anylinux" AppImage, with no icon
([0070](0070-appimage-icons.md)). The fix adds no feature and leaves `list --json` as it was (`schema` 2), so this is
a patch version under [Semantic Versioning](https://semver.org/). The new package recommendation, squashfs-tools,
installs one small package where it is missing. Per 0052, the tag goes on this pull request's merge commit.

## How it was verified
- `cargo check` in the root workspace and in `crates/desktop/src-tauri` updated both lock files to 0.4.2.
- `cargo run --bin housekeeper -- --version` printed `housekeeper 0.4.2`.
- `appstreamcli validate --no-net` passed on the metainfo with the new release.
- This pull request's CI builds the desktop app, the AppImages and the packages, and tests them on every supported
  distribution. The Release workflow runs the same jobs before it attaches anything. With the new recommendation, the
  desktop test installs squashfs-tools too.

## Known limits and follow-ups
- **Assets:** publishing the GitHub release from tag `v0.4.2` attaches the packages, the AppImages and `SHA256SUMS`. A
  follow-up record checks them.
- **Still open from 0.4.1:** a real snap removal through the installed root helper.
- **AUR:** not published there yet. AUR account registration is suspended (0065).
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
