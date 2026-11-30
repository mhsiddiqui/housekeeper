# 0063: Package the desktop app with Housekeeper, as an AppImage and for the AUR

- **Date:** 2026-11-30
- **Branch / PR:** `feat/desktop-packaging`, #53
- **Plan chunks:** 6.4 (see [plan](../planning/plan.md)); Phase 6, the v1 desktop app, is complete
- **Commits:** `8f80771`, `ab66a71`, `8dfc1cb`, `dc1e5a9`, `ff52167`, and the commit lists

## What changed
- **One package per format** (`packaging/nfpm.yaml`; decision D53, new). The `.deb`, `.rpm` and Arch packages hold
  `housekeeper`, the root helper and `housekeeper-desktop`, together with:
  - the menu entry and AppStream metainfo under the app ID `io.github.mhsiddiqui.housekeeper` (new
    `packaging/linux/`);
  - the icon in `hicolor` at 16–512 px, scalable and symbolic.
- **The app's libraries are only recommended:**
  - `.deb`: `libwebkit2gtk-4.1-0` and `libgtk-3-0t64 | libgtk-3-0`.
  - `.rpm`: by soname, `libwebkit2gtk-4.1.so.0()(64bit)` and `libgtk-3.so.0()(64bit)`, which Fedora's and openSUSE's
    differently named packages both satisfy.
  - Arch: optional dependencies.
  - So apt, dnf and zypper install them by default, while a system without them still gets the CLI.
- **`scripts/build-desktop.sh` (new):**
  - Builds the app with `tauri build --no-bundle` and keeps that binary for the packages.
  - Then builds the AppImage with `--bundles appimage`; that step marks the binary in `target/` as an AppImage's.
  - Writes both to `dist-desktop/`.
- **`scripts/package.sh`:**
  - Requires that output, checks it is built for the right processor, and validates the menu entry and metainfo
    (`desktop-file-validate`, `appstreamcli`) when those tools are present.
  - Stages the icons, and puts the AppImage in `dist/` and in `SHA256SUMS`.
  - The tarball also carries the app with its `share/` files.
- **AppImage:** Tauri's (linuxdeploy, WebKitGTK inside, 78–85 MB). Portable: no root helper. `tauri.conf.json` gains
  a category and descriptions for its menu entry.
- **AUR:**
  - `packaging/aur/PKGBUILD` builds the CLI, the helper and the app from the tag's source, runs core's tests, and
    installs the same files as the packages.
  - It depends on `webkit2gtk-4.1`, `gtk3` and `polkit`.
  - `sha256sums` is filled in at release.
- **CI (`packages.yml`):**
  - New `desktop` job (x86_64 and aarch64) in an `ubuntu:22.04` container, with a 45-minute limit because Tauri's
    linuxdeploy download has no timeout of its own. The `build` job waits for it.
  - Each distribution's test job also runs the new `scripts/test-desktop.sh`, which:
    - installs the package with what it recommends, from the repositories;
    - checks the binary, menu entry, metainfo and icons;
    - checks that every library resolves under `ldd` with no glibc version missing; on a system with no
      WebKitGTK 4.1 it checks the package installed without it;
    - removes the package.
  - New `test-appimage` (both processors): `scripts/test-appimage.sh` runs the AppImage on a virtual display with a
    fresh home. It must still be running after 45 s, and its stored scan proves the page loaded and called the backend.
  - New `test-aur` (Arch container): `scripts/test-aur.sh` checks that `pkgver` matches `Cargo.toml`, builds the
    `PKGBUILD` with `makepkg` from `git archive` of the checkout, installs it, checks files and libraries, and removes
    it.
  - `release.yml` also checks that the desktop crate's version, the `PKGBUILD`'s `pkgver` and the metainfo's release
    list match the tag.
- **`scripts/test-package.sh`:** the package now has a menu entry, whose name ("Housekeeper") becomes its title, so
  the list checks look for `Housekeeper`.
- **Docs:**
  - Architecture: D53; D16 and D18 now cover the app and the AppImage.
  - README: install section (desktop app, AppImage, tarball), status, build from source, roadmap.
  - releasing.md: versions to bump, AUR publishing, the files attached.
  - Also CONTRIBUTING.md, AGENTS.md (D1–D53, package checks), the plan (6.4 ✅, Phase 6 ✅) and CHANGELOG.

## Why
Plan 6.4 packages the desktop app. The owner chose, when asked:
- one combined package rather than a separate `housekeeper-desktop`;
- `.deb`, `.rpm`, Arch, the AppImage and the AUR;
- building on Ubuntu 22.04, so that Debian 12 and Ubuntu 22.04 are covered.

The libraries are recommended rather than required so that "combined" does not remove the CLI from systems without
WebKitGTK 4.1. A container check found two such systems among the supported ones: AlmaLinux 9 only has WebKitGTK 4.0
(and glibc 2.34), and AlmaLinux 10 has no WebKitGTK at all. No new Rust or npm dependencies.

## How it was verified
- **Menu entry and metainfo:** `desktop-file-validate` and `appstreamcli validate --no-net` pass.
- **Package contents:** the `.deb` has the files listed above and `Recommends: libwebkit2gtk-4.1-0, libgtk-3-0t64 |
  libgtk-3-0`. `rpm -qp --recommends` in a Fedora container shows the two sonames, and the Arch `.PKGINFO` has the
  two `optdepend` lines.
- **WebKitGTK 4.1 and glibc, per distribution (containers):** Debian 12 offers 2.50.6 with glibc 2.36; Ubuntu 22.04
  2.50.4 with glibc 2.35; openSUSE Leap 16.1 `libwebkit2gtk-4_1-0` with glibc 2.40. AlmaLinux 9 offers only
  `webkit2gtk3`; AlmaLinux 10 has neither.
- **Ubuntu 22.04 build:** `scripts/build-desktop.sh` in an `ubuntu:22.04` container, with rustup and Node 22 as in CI,
  built the binary (highest glibc symbol `GLIBC_2.34`) and the AppImage (78 MB).
  - The first attempt hung at Tauri's linuxdeploy download inside the container; the second used a copy of the tools
    from an earlier build on this machine.
- **Per distribution:** `scripts/test-package.sh` then `scripts/test-desktop.sh` in containers (x86_64), with the
  packages built from the Ubuntu 22.04 binary:
  - All passed, and the desktop app found every library, on Debian 12, Ubuntu 22.04, Ubuntu 26.04, Fedora 45,
    openSUSE Tumbleweed, openSUSE Leap 16.1 and Arch.
  - On AlmaLinux 10 the package installed without WebKitGTK and the CLI test passed.
  - Tumbleweed failed at first: its container image turns recommended packages off
    (`/usr/etc/zypp/zypp.conf.d/no-recommends.conf`), so none of the app's libraries were installed.
    `test-desktop.sh` now installs with `zypper install --recommends`, and the README says how to do the same.
- **AppImage:** `scripts/test-appimage.sh` passed on this machine for the AppImage from the host build and for the
  one from the Ubuntu 22.04 build. Each started under Xvfb, was still running after 45 s, and its page had the backend
  store a scan.
  - In CI both `test-appimage` jobs failed at first. The cause was reproduced in a bare `ubuntu:24.04` container: the
    AppImage left `libfontconfig.so.1` and the rest of the AppImage project's exclude list to the system, and a
    runner, being a server, lacks some of them. That list is fontconfig, freetype, fribidi, HarfBuzz, X11, xcb,
    GL/EGL/GLES, drm, gbm, Wayland's client library and expat.
  - The job now installs them, as a desktop has them, and the README says the AppImage uses them.
  - With them installed, `test-appimage.sh` passed in that container.
  - The test now also reports its output as a CI annotation, since job logs need admin rights to read.
  - CI still failed, and with no annotation: the test refused before starting anything, because CI artifacts lose the
    executable bit, as any download does. This was reproduced here with a copy that had `chmod -x`. The test now runs
    `chmod +x` first, as a person would, and annotates every failure. With that, it passed on the non-executable
    copy.
- **AUR:** `scripts/test-aur.sh` in an `archlinux:latest` container passed. `makepkg` built from the checkout, core's
  tests ran, it installed (the icon cache and MIME hooks ran), every library resolved, and it was removed.

## Known limits and follow-ups
- **Not run locally:**
  - aarch64 builds and tests, which only run in CI.
  - The AppImage on other distributions than Ubuntu (host and container).
- **No desktop app on AlmaLinux and RHEL 9 and 10:** they have no WebKitGTK 4.1. The CLI is unchanged there.
- **The AppImage is large** because it carries WebKitGTK. It has no root helper by design (D16).
- **AUR publishing is by hand** at release, from the maintainer's account.
- **Unsigned:** the packages are still not signed.
