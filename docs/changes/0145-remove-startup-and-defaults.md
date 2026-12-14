# 0145: Remove Startup & defaults

- **Date:** 2026-12-14
- **Branch / PR:** `feat/remove-startup-and-defaults`
- **Commits:** see the pull request

## What changed
- **Core:** `core::startup` and `core::defaults` are gone, with `Platform::startup_entries`, `startup_plan`,
  `default_apps` and `default_plan`, `Housekeeper::change_startup` and `change_default`, and the stub's versions of them.
  `Change::Startup` and `Change::Defaults` are replaced by `Change::Retired` (`#[serde(other)]`), so a history written
  by an earlier version still loads: its entries of those two kinds are listed as `retired`, keep their title and
  steps, and can no longer be undone (`undoable` is the environment and undo only).
- **Linux platform:** `startup.rs`, `mimeapps.rs` and `keyfile.rs` (only those two read key files) are deleted.
- **CLI:** `housekeeper startup`, `startup enable|disable`, `defaults` and `defaults set`, and the helper that carried
  them out (`carry_user_change`) are gone; `history` prints `retired` for the old kinds.
- **Desktop app:** the Startup & defaults view, its review, the "Starts at login" card on Home, the six Tauri commands
  (and their entries in `build.rs` and `capabilities/default.json`), the page's api functions, types, labels and the
  smoke check's two calls are gone.
- **Docs:** D71 and D72 are marked removed, D73 and the README no longer mention them.

## Why
Decided with the owner: the feature is not wanted in Housekeeper.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools, `cargo clippy --workspace --all-targets
  --all-features -- -D warnings`, `cargo test --workspace --all-features` and `cargo doc` with warnings denied: all
  passed. A new core test reads an old `"change":"startup"` history line as `Change::Retired` with its title.
- Desktop: `npx tsc --noEmit`, `npm test` (122 passed); in `src-tauri`, `cargo fmt --check`, `cargo clippy
  --all-targets -- -D warnings`, `cargo test` (8 passed).
- Not run: the window itself, `cargo deny` (no dependency changed).

## Known limits and follow-ups
- History entries of the removed kinds remain in `history.jsonl` and show as "Earlier · title"; they are not rewritten.
- Older change records (0110–0112, 0117–0119, 0129) still describe the feature; they are not rewritten.
