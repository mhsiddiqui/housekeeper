# 0150: README for newcomers, screenshots and the repository page

- **Date:** 2026-12-14
- **Branch / PR:** `docs/readme-launch`
- **Commits:** see the pull request

## What changed
- **README:** the opening is now a one-sentence pitch, a screenshot of the Installed view and a one-line install for
  Debian and Ubuntu (it asks the GitHub API for the latest release's `_amd64.deb`, so it needs no edit per release). A
  new "What it does" section covers the desktop app's views, with a screenshot each (Installed, Updates, a removal
  plan, Storage, Cleanup, Environment with profiles), says what profiles are and that they are not a replacement for
  direnv, and keeps the table of sources. A new "Status and limits" section says plainly: pre-1.0, Linux only,
  tested in containers and by hand on Ubuntu, only the checksum list is signed (not each package), no AUR package or
  distribution repository yet, WebKitGTK and polkit requirements, JSON output may change, and what a profile reaches.
  The rest (install table, quick start, safety, command reference, supported distributions) is as before.
- **`docs/images/`:** six screenshots and `social-preview.png` (1280 × 640).
- **`.github/ISSUE_TEMPLATE/`:** a bug report (asks for `/etc/os-release` and `housekeeper sources`), a feature request,
  and a link to the security policy.
- **`docs/development/repository-settings.md`:** the About description, topics and social preview to set on GitHub.

## Why
The README described the command line and had no picture; a stranger arriving from a post could not tell what the
desktop app looks like or what to expect. Prepared for announcing release 0.10.0.

## How it was verified
- Release 0.10.0 as published: 12 assets; the Release workflow succeeded; `sha256sum -c SHA256SUMS` passed for the
  x86_64 tarball, `.deb`, `.rpm`, `.pkg.tar.zst` and AppImage; the minisign signature of `SHA256SUMS` verified against
  `packaging/release/housekeeper-release.pub` (checked with a short Python script: no `minisign` tool here); the CLI
  from the tarball prints `housekeeper 0.10.0`; the `.deb`'s version is `0.10.0-1`.
- The one-line install: its `curl | grep` part returns
  `https://github.com/mhsiddiqui/housekeeper/releases/download/v0.10.0/housekeeper_0.10.0-1_amd64.deb`. The `apt
  install` was not run.
- Screenshots: the release build of the desktop app (`npm run tauri build -- --no-bundle`) run under Xvfb (1280 × 980,
  `GDK_BACKEND=x11`, `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`, `WEBKIT_DISABLE_DMABUF_RENDERER=1`) with a throw-away
  `HOME` holding two profiles made with the CLI, driven with `xdotool` and captured with `ffmpeg -f x11grab`. They show
  this machine's real package lists (Ubuntu 26.04); I looked at each for anything private.
- Every image the README links exists.

## Known limits and follow-ups
- **Not done from here (no API for it):** the repository's About text, topics and social preview upload, which are
  set in GitHub's settings by the owner; the text is in `repository-settings.md`. GitHub has no "pinned release".
- The screenshots are dark theme and of one machine; retake them when a view changes.
- The one-line install is for Debian-based systems; the table below it covers the others.
