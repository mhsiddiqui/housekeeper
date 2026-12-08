# 0107: Name and move the leftovers of apps that are no longer installed (`housekeeper leftovers`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/leftovers-of-removed-apps`, #97
- **Plan chunks:** 10.2 (done; see [plan](../planning/plan.md))
- **Commits:** `94afde4`, and the commit list

## What changed
- **`core::removed` (new):** `Housekeeper::find_removed(&Scan)` returns the items the record of items seen holds that
  the scan no longer finds, with the folders still named after them (`Removed`, `RemovedItem`); `measure_removed`
  measures each folder once (the parallel measuring of [0106](0106-storage.md)) and sorts largest first. The folders
  come from `leftovers::folders`, the code a removal uses, on the item rebuilt from its record, so the rules are D36
  to D38 unchanged. Housekeeper's own folders are excluded. Decision D68 in
  [architecture](../architecture/README.md).
- **`core::carry`:** `Housekeeper::remove_leftovers(item, folders, cancel, events)` moves the chosen folders to the
  Trash as one job of the operation queue and records one history entry. Each folder is checked again from a fresh scan
  just before it goes (`still_left_behind`) on top of `trash_leftover`'s own checks. A change of leftovers alone is
  done when something went.
- **`core::history`:** a new `Change::Leftovers` (`"leftovers"` in the JSON); `SeenItem` keeps `sandboxed`, so a
  removed Flatpak or snap is not looked for in the shared folders (records from before read as not sandboxed).
- **CLI:** `housekeeper leftovers [APP] [--remove] [--which caches|all] [--yes] [--json]`
  (`crates/cli/src/removed.rs`); `history` shows `leftovers`.
- **Desktop page:** the `Change` type and the three change texts know `leftovers`, so History and Activity read it. No
  view yet (10.7).
- **Docs:** README ("Leftovers of apps that are gone"), D68, CHANGELOG, plan, this record and its row in
  [changes](README.md).

## Why
Chunk 10.2 of Phase 10. [0044](0044-phase-4-safety.md) kept the record of items seen for exactly this, and removals
already offer leftovers; what was missing was an app removed by other means, or whose settings were left unticked.
Reusing the removal's leftover rules means a folder is a leftover here for the same reason it would have been there.

Choices:
- **Gone means seen, then not found, from a source read completely.** A source that failed or is missing takes nothing
  for removed, as the record already requires (D42).
- **Preselection stays D38's:** only a cache nothing else may use; settings and data need `--which all`.
- **A fresh check before moving**, because a scan can be minutes old when the answer is typed: the app may have been
  installed again, or another install may now name the folder.
- **Housekeeper's own folders are excluded**: removing the package called `housekeeper` would otherwise offer its
  history and its record of items seen.

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied
  and `cargo deny check` (the results are in the pull request). New tests cover: a removed app named with its folders
  largest first and only the cache preselected; an app that left nothing, and a folder a snap of the same name may use;
  a source that failed (nothing taken for removed); Housekeeper's own folders; the chosen folders going to the Trash
  with a `leftovers` entry; a folder that stays when the app came back or a snap now names it; a folder swapped for
  another since it was found; a record without `sandboxed`; and the CLI's text.
- On this computer, `housekeeper leftovers` took 0.3 s and named two apps: `orca` (`~/.config/orca`, 116.2 MB of
  settings, unticked) and `kimi-gw` (`~/.cache/kimi-gw`, a cache). Nothing was moved here.
- The whole flow in a throwaway home (`HOME` pointed at a temporary folder holding a record of one app and its two
  folders): listing; `--remove` without a terminal or `--yes` (exit 3, nothing changed); `--remove --yes` (the cache in
  the Trash, the settings kept, exit 0); `history` showing `leftovers`; `--remove --which all --yes`; a name that
  matches nothing (exit 2).

## Known limits and follow-ups
- **Name matching can name another app's folder.** `~/.config/orca` is listed for the removed screen reader `orca`
  although the installed `orca-ide` may use it; it stays unticked. Only a better match (the folder's own contents)
  would tell, and none is attempted.
- **Only apps a scan saw.** An app removed before the first scan after 0.5.0 is not in the record; the record forgets
  items after a year.
- **No desktop view yet** (10.7).
- **`still_left_behind` scans again** (about a second) for each folder it checks; a removal of many apps scans many
  times. Fine at this size; one scan per app is a possible follow-up.
