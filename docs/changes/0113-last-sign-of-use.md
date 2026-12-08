# 0113: Show the last sign of use of an item

- **Date:** 2026-12-08
- **Branch / PR:** `feat/unused-signs`, #103
- **Plan chunks:** 10.8 (done; see [plan](../planning/plan.md))
- **Commits:** `469665e`, and the commit list

## What changed
- **Decision D74**, taken with the owner as the plan asked: which signals may be used, and where it shows (see
  [architecture](../architecture/README.md)). The owner chose the app's own folders and `recently-used.xbel`, shown in
  `housekeeper storage` and `show` and in the desktop app's Storage view and item details.
- **`core::usage` (new):** `LastSign` (`at`, `from`), `last_sign` (the later of the newest write in the item's folders
  and the last document the item opened), the matching of a recent-documents entry to an item, and
  `Housekeeper::last_sign_of`. A new platform ability, `recent_apps`.
- **`core::storage`:** each item has `last_sign` and each folder `last_written`; the folders are looked at with
  `leftovers::walk` (size and newest write in one pass), with the same budget as before.
- **`core::text`:** `parse_rfc3339` moved here from the snap source, which uses it too.
- **Linux:** `recent.rs` reads `recently-used.xbel`.
- **CLI:** `storage` has a `LAST SIGN OF USE` column; `show` has a `Last sign` line (and `last_sign` in `--json`).
- **Desktop app:** a column in Storage; a row in an item's details (a new command `last_sign`), left out when there is
  none.
- **Docs:** README, D74, CHANGELOG, plan, this record and its row in [changes](README.md).

## Why
Chunk 10.8 of Phase 10. People ask which apps they no longer use; Linux cannot say, and a wrong answer points at
something in use. The decision was to show only what can be read honestly, as a sign, and never act on it.

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied,
  `cargo deny check`, the desktop crate's `clippy` and `test`, the page's `npm test` and `npm run build`. New tests
  cover: the later of the folders and the documents winning, and saying which; a shared or partly looked at folder
  saying nothing; two apps that register the same name each found by their own command; an item's folders giving its
  last write while a folder two items share gives none; and the parsing of `recently-used.xbel` (one entry per app, the
  latest time, an entry with an unreadable time left out).
- On this computer `housekeeper storage` listed Visual Studio Code, uv, Zoom and others with dates from their folders
  (2026-12-07 and later), and `-` for snaps and Flatpak runtimes that have no folder; `housekeeper show gedit` said its
  folders were written today. The desktop views were not run for this change beyond `tsc` and the build.

## Known limits and follow-ups
- An app that writes nothing in its folders and opens no documents has no sign (a command-line tool, a library); it is
  shown as `-`, which is correct, and not as unused.
- A cache written by something else (a thumbnailer) can make an unused app look recently used; only the item's own
  named folders are read, and not shared ones.
- Only the GNOME/GTK list of recent documents is read; KDE's activity statistics are not.
