# 0117: Allow the desktop window to call the Housekeeping commands

- **Date:** 2026-12-08
- **Branch / PR:** `fix/desktop-acl`, #107
- **Plan chunks:** none (a fix to 10.7 and 10.8, [0112](0112-desktop-housekeeping.md) and
  [0113](0113-last-sign-of-use.md))
- **Commits:** `e8dff41`, and the commit list

## What changed
- **`crates/desktop/src-tauri/build.rs` and `capabilities/default.json`:** the fourteen commands added in 0112 and 0113
  (`storage`, `last_sign`, `leftovers_found`, `clean_leftovers`, `caches_found`, `clean_caches`, `orphans_found`,
  `remove_orphans`, `startup`, `defaults`, `plan_startup`, `change_startup`, `plan_default`, `change_default`) are
  declared and allowed. Tauri lets the window call only the commands its capability names (D50), so every one of them
  failed in the built app with "Command storage not allowed by ACL"; 0.7.0 shipped with this.
- **A test** reads the commands registered with the handler and fails when one is missing from `build.rs` or from the
  capability.
- **Docs:** CHANGELOG, this record and its row in [changes](README.md).

## Why
The owner opened the Storage view of 0.7.0 and got "The disk use could not be measured. Command storage not allowed by
ACL". The views were checked in a browser against a stand-in for the Tauri commands (0112), which has no capability
check, and the built window was not run; this is the gap that left open.

## How it was verified
- `cargo test` in `crates/desktop/src-tauri`: the new test passes, and fails with "storage is not in build.rs" when the
  two files are put back as they were.
- `npm run tauri build -- --no-bundle` built the release binary; the build validates each permission name in the
  capability against the commands in `build.rs`.
- **Not run:** a click through the built window. It started under `xvfb` and scanned, but the virtual display captured
  only black, so Storage could not be opened there. The fix is that the capability now names the commands; it was not
  seen working in a window.

## Known limits and follow-ups
- A fixed 0.7.1 release is the next step: 0.7.0 is published with the fault.
