# 0065: Release 0.4.0 published and checked

- **Date:** 2026-11-30
- **Branch / PR:** `chore/aur-0.4.0-checksum`, #55
- **Plan chunks:** none (release of the work prepared in 0064)
- **Commits:** see the pull request

## What changed
- **`packaging/aur/PKGBUILD`:** `sha256sums` now holds the checksum of the `v0.4.0` source tarball
  (`b24d2321…f3a6`) instead of `SKIP`. This is step 6 of [releasing](../development/releasing.md), up to the push.
- **`README.md`:** the Arch row said Housekeeper could be built "from the AUR". It is not there yet, so the row now says
  to build it from source with `makepkg` and `packaging/aur/PKGBUILD`.

## Why
The owner published [v0.4.0](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.4.0) (2026-11-30 11:34 UTC),
which 0064 prepared. As 0052 asked, the annotated tag `v0.4.0` was created on the merge of #54 (`3c46072`) and pushed
before the release was drafted.

The package is not on the AUR. Publishing there needs an AUR account, and AUR account registration is suspended for
now. The `PKGBUILD` and the `.SRCINFO` it generates are ready, so publishing later is the push alone, from the
maintainer's account (step 6 of [releasing](../development/releasing.md)).

## How it was verified
- **The release:** not a draft or a prerelease; its tag resolves to `3c46072`.
- **The Release workflow** ([46410646697](https://github.com/mhsiddiqui/housekeeper/actions/runs/46410646697)) ran on
  `3c46072` and succeeded.
- **Assets:** eleven are attached:
  - `.deb`, `.rpm`, Arch `.pkg.tar.zst`, the tarball and the AppImage, each for x86_64 and aarch64;
  - `SHA256SUMS`.
- **Downloaded checks:**
  - All files were downloaded, and `sha256sum -c SHA256SUMS` reported OK for all ten.
  - The x86_64 tarball's `housekeeper` is a static-pie x86-64 ELF; `--version` printed `housekeeper 0.4.0`.
  - `scripts/test-appimage.sh` on the downloaded x86_64 AppImage, on this machine: it started, loaded its page and
    scanned.
  - In `debian:stable` (Debian 13), on the downloaded `.deb`: `scripts/test-package.sh` printed
    `OK: housekeeper_0.4.0-1_amd64.deb on Debian GNU/Linux 13 (trixie)`. `scripts/test-desktop.sh` installed it with
    its recommended WebKitGTK and printed `OK: the desktop app finds every library it needs`.
- **AUR build:** in `archlinux:latest`, `makepkg` with the updated `PKGBUILD` downloaded the tag's tarball, and
  "Validating source files with sha256sums" passed. It built the package and ran core's tests.
  - The package installed; `housekeeper --version` printed `housekeeper 0.4.0`.
  - `ldd` found every library of `housekeeper-desktop`.
  - `makepkg --printsrcinfo` produced the `.SRCINFO`, with `pkgver = 0.4.0` and the checksum.

## Known limits and follow-ups
- **Not on the AUR** until the maintainer has an AUR account.
- **Signing:** packages are still not signed ([releasing](../development/releasing.md#not-yet-automated)).
- **aarch64 assets** were tested by the Release workflow only, not after download.
