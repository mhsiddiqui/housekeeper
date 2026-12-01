# 0067: Move the desktop app off the yanked sha2 0.11.2

- **Date:** 2026-12-01
- **Branch / PR:** `fix/yanked-sha2`, #57
- **Plan chunks:** none (CI fix)
- **Commits:** `38a2b03`, and the commit list

## What changed
- **`crates/desktop/src-tauri/Cargo.lock`:** `sha2` 0.11.2 → 0.11.3 (`cargo update -p sha2@0.11.2`). Tauri pulls it in
  through `tauri-codegen` and `wry`. Nothing else in the lock file changed.
- No other dependency, manifest or code changed. The root workspace keeps `sha2` 0.10.9, which is not yanked.

## Why
The `dependencies` CI job failed on pull request #56 with `error[yanked]: detected yanked crate (try cargo update -p
sha2)` for the desktop workspace's `sha2` 0.11.2. crates.io lists that version as yanked; 0.11.3 is not, and needs
Rust 1.88, within the desktop crate's 1.92 (D50). The failure is not #56's: that pull request does not touch the
desktop lock file. `main` fails the same check since the yank.

#56 then carried the same lock change, so that it could pass on its own, and was merged first. On `main`, this pull
request adds only this record: the lock file already holds 0.11.3.

## How it was verified
- crates.io API: `sha2` 0.11.2 `yanked=true`, 0.11.3 `yanked=false`, 0.10.9 `yanked=false`.
- `cargo deny check`, and `cargo deny --manifest-path crates/desktop/src-tauri/Cargo.toml --config deny.toml check`:
  `advisories ok, bans ok, licenses ok, sources ok`.
  - Before the update, the same local checks also passed: the local crates.io index did not know of the yank yet.
  - So CI's run on this pull request is the check that counts.
- In `crates/desktop/src-tauri`: `cargo clippy --all-targets -- -D warnings` clean, and `cargo test`.
- CI on this pull request, before `main` was merged into it: `ci-ok` success (run 46586814931; `packages / desktop
  (x86_64)` failed once in `linuxdeploy` with no change to its inputs, and passed when re-run).

## Known limits and follow-ups
- A yanked crate anywhere in either lock file fails CI the same way. Nothing watches for yanks between pull requests.
