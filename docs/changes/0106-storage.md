# 0106: Show where the disk goes (`housekeeper storage`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/storage`, #96
- **Plan chunks:** 10.1 (done; see [plan](../planning/plan.md))
- **Commits:** `848f523`, and the commit list

## What changed
- **`core::storage` (new):** `Housekeeper::storage(&Scan, budget)` returns a `Storage`: every item with a known size or a
  folder, largest first, each with its own size (`installed_bytes`, `None` when its source reports none) and its
  per-user folders (path, kind, bytes, whether every file was counted, and the other items that name it); each
  source's share; the totals; and how many items had nothing to count. `last_storage()` reads the result kept in
  `$XDG_CACHE_HOME/housekeeper/storage.json` (`STORAGE_SCHEMA` 1; a damaged or newer file is no result). Folders are
  measured once each, by up to eight threads, counting at most `STORAGE_BUDGET` (500,000) files and folders. Decision
  D67 in [architecture](../architecture/README.md).
- **`core::leftovers`:** `find` is split into `folders` and `shell_lines` (and `install_roots`), so storage can ask for
  the folders of every item without reading the startup files once per item. `find` still returns both. `size` is
  `pub(crate)`.
- **CLI:** `housekeeper storage [--last] [--all | --limit N] [--folders] [--json]` (`crates/cli/src/storage.rs`). The
  folder kinds' words moved to `show::kind_text`, and `updates::ago` is `pub`.
- **Docs:** README ("Where the disk goes", usage lines, the files Housekeeper keeps, the roadmap), D67, CHANGELOG, this
  record and its row in [changes](README.md).

## Why
Phase 10 starts with a read-only look at where the disk goes, the cache for it that D39 and change 0043 left for this
phase, and no change to anything. Per-item folders reuse leftover discovery on purpose: the same rules decide what is
"named after" an item, so a later removal or cleanup that frees these bytes is the same one this shows.

Choices:
- **Every installed item, not only apps.** Libraries are where much of the disk goes (a `.deb` of a graphics driver);
  hiding them would hide the answer. The list is limited to the 20 biggest unless `--all`.
- **Unknown is not zero.** npm, cargo and uv report no size; a source with none shows `-`, an item `unknown`.
- **A shared folder is in each item's total** (what removing that item might free), **once in the overall total**, and in
  the share of one source only, so the shares add up.
- **Stored result, shown with `--last`**, as for updates (D57): never read by a change.

## How it was verified
- `cargo test -p housekeeper-core -p housekeeper-cli --all-features`: new tests for an item's total and order, a folder
  two items name (once in the totals, given to the first source), an item with nothing to count and a folder cut at the
  budget, the stored result (missing, kept, newer schema, damaged), and the CLI's output (totals, sources, the biggest,
  `--folders`, an unknown size, the age of a stored result).
- On this computer (Ubuntu 26.04, 2,206 items): `housekeeper storage` took 3.3 s and printed 31.6 GB (26.4 GB in
  the items' files, 5.2 GB in folders); `--limit 3 --folders`, `--last`, `--last --json` and `--all` with `--limit` (refused
  by clap) were run. Visual Studio Code was the biggest item (1.1 GB installed, 2.0 GB in `~/.config/Code`).
- The full check list of `AGENTS.md` is recorded below.

## Known limits and follow-ups
- **Only folders named after an item.** Most of `~/.cache` and `~/.local/share` belongs to no item Housekeeper can name
  (a file manager's thumbnails, a package manager's downloads); caches are chunk 10.3.
- **Folders are matched by name**, as leftovers are: a folder named like two items is in both.
- **No desktop view yet** (10.7). Storage measures after a scan, so the desktop app will want to hand it the scan it
  already has; `storage` takes one for that reason.
- **Sizes are file sizes**, as `ls` reports them, not blocks used on disk; hard links are counted each time.
