# 0127: The desktop app checks every read in its built window, and CI runs it

- **Date:** 2026-12-09
- **Branch / PR:** `ci/desktop-smoke`, #117
- **Plan chunks:** none (a finding of the review after 0125)
- **Commits:** `3bfc9d3`, and the commit list

## What changed
- **Backend (`src-tauri`):** two commands, `smoke_mode` (whether `HOUSEKEEPER_SMOKE` is set) and `smoke_report` (prints
  `SMOKE OK: N commands answered` and exits 0, or prints `SMOKE FAILED` with each failure and exits 1; refused when the
  variable is not set). Declared in `build.rs` and allowed in `capabilities/default.json` like every command (the test
  from 0117 keeps them in step).
- **Page (`smoke.ts`, `main.tsx`):** when started that way, the page calls every command that only reads, as the views
  do (about, last scan, tasks, history, last update check, environment, which, storage, startup, defaults, the
  leftovers, caches and orphans listings, icons, and a scan followed by the removal plan of its first item), one after
  another, collects the ones that failed with the reason, and reports. Checking for updates is left out: it reaches the
  network.
- **`scripts/test-appimage.sh`:** starts the AppImage with the variable set, on the virtual display, and now requires
  `SMOKE OK` and exit 0 (it used to accept "still running after 45 seconds"); the failures are printed as the CI
  annotation. `packages.yml` already runs it for both processors, so no workflow changed.

## Why
0.7.0 shipped with every new view failing with "Command storage not allowed by ACL". The views were only tried in a
browser against a stand-in for the backend, which has no capability check, and the AppImage test only proved that the
page asked for a scan. Now the built window calls the commands itself.

## How it was verified
- `npm test` (the failures are collected, whatever fails and in whatever order), `tsc`, `cargo fmt --check`,
  `cargo clippy -D warnings` and `cargo test` of the desktop crate.
- The release binary on a virtual display with a temporary home: `SMOKE OK: 15 commands answered`, exit 0, 9 seconds.
- The same with `allow-storage` and `allow-startup` removed from the capability and the binary rebuilt:
  `SMOKE FAILED: 2 of 15 commands: storage: Command storage not allowed by ACL, startup: Command startup not allowed
  by ACL`, exit 1: the failure of 0.7.0, found. The capability was put back.

## Known limits and follow-ups
- The commands that change something (remove, install, update, change an icon, environment, startup, defaults, clean)
  are not called; the test of 0117 checks they are allowed, and each is reviewed before it runs.
- The list in `smoke.ts` is written by hand: a new read-only command should be added to it.
- The script itself ran here against the binary, not an AppImage; CI runs it against the AppImages for both processors.
