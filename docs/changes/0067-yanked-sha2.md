# 0067: Move the desktop app off the yanked sha2 0.11.2

- **Date:** 2026-12-01
- **Branch / PR:** `fix/yanked-sha2`, see the pull request
- **Plan chunks:** none (CI fix)
- **Commits:** see the pull request

## What changed
- **`crates/desktop/src-tauri/Cargo.lock`:** `sha2` 0.11.2 → 0.11.3 (`cargo update -p sha2@0.11.2`). Tauri pulls it in
  through `tauri-codegen` and `wry`. Nothing else in the lock file changed.
- No other dependency, manifest or code changed. The root workspace keeps `sha2` 0.10.9, which is not yanked.

## Why
The `dependencies` CI job failed on pull request #56 with `error[yanked]: detected yanked crate (try cargo update -p
sha2)` for the desktop workspace's `sha2` 0.11.2. crates.io lists that version as yanked; 0.11.3 is not, and needs
Rust 1.88, within the desktop crate's 1.92 (D50). The failure is not #56's: that pull request does not touch the
desktop lock file. `main` fails the same check since the yank.

## How it was verified
- crates.io API: `sha2` 0.11.2 `yanked=true`, 0.11.3 `yanked=false`, 0.10.9 `yanked=false`.
- `cargo deny check`, and `cargo deny --manifest-path crates/desktop/src-tauri/Cargo.toml --config deny.toml check`:
  `advisories ok, bans ok, licenses ok, sources ok`.
  - Before the update, the same local checks also passed: the local crates.io index did not know of the yank yet.
  - So CI's run on this pull request is the check that counts.
- In `crates/desktop/src-tauri`: `cargo clippy --all-targets -- -D warnings` clean, and `cargo test`.

## Known limits and follow-ups
- A yanked crate anywhere in either lock file fails CI the same way. Nothing watches for yanks between pull requests.
