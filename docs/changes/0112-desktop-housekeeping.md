# 0112: Desktop app: Storage, Cleanup, and Startup & defaults

- **Date:** 2026-12-08
- **Branch / PR:** `feat/desktop-housekeeping`, #102
- **Plan chunks:** 10.7 (done; see [plan](../planning/plan.md))
- **Commits:** `055d0ee`, and the commit list

## What changed
- **Backend (`crates/desktop/src-tauri`):** commands `storage`, `leftovers_found`, `clean_leftovers`, `caches_found`,
  `clean_caches`, `orphans_found`, `remove_orphans`, `startup`, `defaults`, `plan_startup`, `change_startup`,
  `plan_default` and `change_default`; `Reviewed` gains `Leftovers`, `Caches`, `Orphans`, `Startup`, `Defaults` and three
  listing reviews, and `Reviews::peek` reads one without spending it. Each change is checked again just before it
  starts, as the CLI does. Decision D73 in [architecture](../architecture/README.md).
- **Page (`crates/desktop/src`):** `Storage.tsx` (the stored result at once, measured again in the background; by
  source and item with folders), `Cleanup.tsx` and `CleanupModal.tsx` (three sections, each with its own ticks and a
  review), `StartupView.tsx` and `StartupModal.tsx` (entries that start at login and the app for each type, with a
  review of the plan before anything is queued); plain-logic modules `storage.ts`, `cleanup.ts` and `startup.ts` with
  tests; three types and the `api.ts` functions; Sidebar entries and App wiring; History offers Undo for `startup` and
  `defaults` changes.
- **Docs:** README, D73, CHANGELOG, plan, this record and its row in [changes](README.md).

## Why
Chunk 10.7 of Phase 10: the commands of 10.1 to 10.6, in the desktop app, with the same reviews and the same
Activity and History.

## How it was verified
- `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --all-features`, `cargo doc` with warnings denied
  and `cargo deny check` for the workspace; `cargo fmt --check`, `clippy -D warnings` and `cargo test` in the desktop
  crate (a new test: a listing stays for every change that names an item of it and is not itself a change); the page's
  `npm test` (111 tests, 42 of them new: the three plain-logic modules) and `npm run build`.
- The three views, the review modals and the queueing of a change were opened in a browser against the page served by
  Vite, with the Tauri commands answered by a throwaway stand-in loaded with this computer's real data (the CLI's
  JSON for storage, leftovers, caches, startup and defaults, and one made-up orphan set, since this computer has
  none): Storage (summary, per-source table, items), Cleanup (the three sections; ticks as the CLI preselects; the
  review of the leftovers and of the orphans, with the root-helper step), Startup & defaults (entries, the review of
  turning one off, which called `change_startup` with the review's number). The built Tauri window was **not** run:
  the real backend commands were not exercised from the page, only their Rust side by `cargo test`.

## Known limits and follow-ups
- **Unused apps (10.8)** are not part of this: they need a decision first.
- The views list again when a change ends; they do not watch the file system.
