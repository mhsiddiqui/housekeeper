# 0121: Move off the yanked serde 1.0.229

- **Date:** 2026-12-09
- **Branch / PR:** `fix/yanked-serde`, #111
- **Plan chunks:** none (CI repair)
- **Commits:** `1e937ae`, and the commit list

## What changed
- **`Cargo.lock` and `crates/desktop/src-tauri/Cargo.lock`:** `serde`, `serde_core` and `serde_derive` 1.0.229 →
  1.0.230 (`cargo update -p serde`). No `Cargo.toml` changed.

## Why
serde 1.0.229 was yanked on crates.io, and `cargo deny` (CI's `dependencies` job, which uses the latest cargo-deny)
fails on a yanked crate, so every pull request's `ci-ok` was red, including the documentation-only
[0120](0120-drop-phase-12.md).

## How it was verified
- With cargo-deny 0.22.3 (the version the CI action installs): the root `Cargo.lock` reported three `yanked` errors
  before the update, and `advisories ok, bans ok, licenses ok, sources ok` after it, for both workspaces. (The
  cargo-deny 0.21.0 installed locally did not flag it.)
- `cargo test --workspace --all-features` (all pass), `cargo clippy --workspace --all-targets --all-features -- -D
  warnings`, and the desktop crate's `cargo test` and `cargo clippy`.

## Known limits and follow-ups
- Released 0.7.0 and 0.7.1 are built from the old lock files and are not changed by this.
