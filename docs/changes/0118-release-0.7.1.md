# 0118: Prepare release 0.7.1

- **Date:** 2026-12-08
- **Branch / PR:** `chore/release-0.7.1`, #108
- **Plan chunks:** none (releases the fix of [0117](0117-desktop-acl-fix.md))
- **Commits:** `26e43b5`, and the commit list

## What changed
- **Versions:** `version = "0.7.1"` in the root `Cargo.toml` and in `crates/desktop/src-tauri/Cargo.toml`; both
  `Cargo.lock` files updated by `cargo check`.
- **Packaging:** `packaging/aur/PKGBUILD` `pkgver=0.7.1`, `sha256sums=('SKIP')` until the tag's tarball exists; the
  metainfo's `<release version="0.7.1" date="2026-12-08"/>`.
- **`CHANGELOG.md`:** **Unreleased** became **0.7.1 (2026-12-08)**.
- **Docs:** this record and its row in [changes](README.md).

## Why
0.7.0's desktop app could not open Storage, Cleanup or Startup & defaults ("Command … not allowed by ACL", fixed in
[0117](0117-desktop-acl-fix.md)). The command line was not affected. The tag goes on this pull request's merge commit.

## How it was verified
- **The fault, on the published 0.7.0 AppImage** (x86_64, started on a virtual display with software rendering and
  clicked through with `xdotool`): Cleanup showed "the leftovers could not be listed. Command leftovers_found not
  allowed by ACL" and "the caches could not be listed. Command caches_found not allowed by ACL".
- **The fix, in the release binary built from `main` after 0117** (`npm run tauri build -- --no-bundle`, same setup):
  Storage listed the sources and items (26.2 GB), Cleanup listed the apt cache and two `~/.cache` folders, and Startup &
  defaults listed the autostart entries and the default app of each file type. The window was started with an empty
  home, so Storage showed no folders and no last signs of use; the item details' last-sign row and the leftovers and
  orphans lists were not seen with data, and no change was carried out.
- `cargo check` in both workspaces finished; `housekeeper --version` printed `housekeeper 0.7.1`; `appstreamcli validate --no-net` reported `Validation was successful.`
- This pull request's CI builds and tests the packages and AppImages on every supported distribution.

## Known limits and follow-ups
- Not published until the tag, the GitHub release, its assets and the AUR are done ([releasing](../development/releasing.md)
  steps 3 to 6). The 0.7.0 AUR push was not made; the AUR gets 0.7.1.
