# 0073: Build the AppImage reliably when a download fails

- **Date:** 2026-12-01
- **Branch / PR:** `fix/appimage-build`, #62
- **Plan chunks:** none (CI and release fix)
- **Commits:** `09a043a`, and the commit list

## What changed
`scripts/build-desktop.sh`, which CI and the Release workflow run to build the desktop app and its AppImage:
- **AppImage's runtime is downloaded by the script:**
  - from `AppImage/type2-runtime`'s continuous release, into `crates/desktop/src-tauri/target/appimage-tools/`;
  - with curl's `--fail --retry 5 --retry-all-errors`, and checked to start with the ELF magic;
  - then handed to linuxdeploy's AppImage plugin as `LDAI_RUNTIME_FILE`, which it passes on as appimagetool's
    `--runtime-file`. appimagetool no longer downloads it unchecked.
- **The bundling runs with `--verbose`,** so a failure shows linuxdeploy's own output instead of only "failed to run
  linuxdeploy".
- **Three attempts at most:** when the bundling fails, or leaves a tool in Tauri's download cache
  (`~/.cache/tauri`: `AppRun-<arch>` and the `.AppImage` tools) that does not start with the ELF magic, the script
  empties that cache and builds the AppImage again.
- The script's "Needs" line adds curl.
- **`.github/workflows/packages.yml`:** the `build` job's nfpm download now uses `--retry 5 --retry-all-errors` and goes
  to a file before `tar` reads it. This pull request's first CI run failed there: `curl: (22) The requested URL
  returned error: 618` from nfpm's GitHub release download, then `gzip: stdin: unexpected end of file`. It was the
  only download in the workflows and scripts without retries.

## Why
The AppImage build failed three times in two days, each time in a different way, with the same inputs:
- #57: `packages / desktop (x86_64)` failed with ``failed to run linuxdeploy`` and nothing else.
- #61, first run: the aarch64 AppImage was built, but its `AppRun.wrapped` was `<?xml version="1.0" …`, an error
  page. `test-appimage.sh` caught it: "exited with code 2".
- #61, re-run of the aarch64 build: ``failed to run linuxdeploy`` again. The second re-run passed.

Tauri's bundler (`crates/tauri-bundler/src/bundle/linux/appimage/linuxdeploy.rs`) downloads `AppRun` and linuxdeploy
into its cache only when they are missing, without retries or checks. It hides linuxdeploy's output unless the build
is verbose. A bad download therefore either breaks the bundling silently or is built into the AppImage, and it stays in
the cache. The Release workflow runs the same script, so the same failure could hold up a release.

## How it was verified
- `bash -n scripts/build-desktop.sh`: no syntax errors.
- On this machine, `~/.cache/tauri/AppRun-x86_64` was first replaced with an XML error page, then
  `scripts/build-desktop.sh` was run.
  - **Attempt 1:** Tauri used the bad `AppRun` and reported success. The script then printed `Tauri's cached
    …/AppRun-x86_64 is no program` and `building the AppImage failed (attempt 1); trying again with fresh downloads`.
  - **Attempt 2:** Tauri downloaded its tools again, and the build exited with 0.
  - The cached `AppRun-x86_64` starts with `\x7fELF` again.
  - The verbose log shows appimagetool run with `--runtime-file`, pointing at the script's download.
  - `scripts/test-appimage.sh dist-desktop` on the AppImage built: `OK: housekeeper-0.4.2-x86_64.AppImage started,
    loaded its page and scanned`.
- This pull request's CI runs the script on x86_64 and aarch64.

## Known limits and follow-ups
- **A download that keeps failing** still fails the build, after three attempts, now with linuxdeploy's own output in
  the log.
- **The runtime comes from a continuous release,** as appimagetool's own download did; this only adds retries and a
  check that it is a program.
- **The check is shallow:** a cached tool is only checked to start with the ELF magic, so a truncated program would
  pass. `test-appimage.sh` still starts every AppImage CI builds.
