# 0108: Find and clean caches (`housekeeper caches`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/caches`, #98
- **Plan chunks:** 10.3 (done; see [plan](../planning/plan.md))
- **Commits:** `382d85a`, and the commit list

## What changed
- **`core::caches` (new):** `Housekeeper::caches(&Scan, budget)` returns the caches found, measured (the parallel
  measuring of [0106](0106-storage.md), now `measure_with`, which also reports when anything in a folder was last
  written): the system's package tool's cache, each source's own tool's cache in the home folder, and folders in the
  cache folders that no installed item is named after (`Cache`, `CacheKind`, `Clean`). `Housekeeper::clean_caches`
  cleans the chosen ones and records each change. Decision D69 in [architecture](../architecture/README.md).
- **Root helper:** a new operation `clean-package-cache { tool }` and the `PackageCache` trait (`cache_folders`,
  `clean_command`, `keeps`) next to `PackageRemoval`, `PackageHold`...; the helper takes the tool from the platform and
  builds the command itself. A new plan step `Action::CleanPackageCache`.
- **Linux:** apt, dnf, zypper and pacman implement `PackageCache`; npm, pip, pipx, uv, cargo, Homebrew and Flatpak
  offer `Source::caches`.
- **`core::carry`:** one job carries a cleaning; leftover folders are rechecked with `Recheck::Caches` (the folder is
  still a cache found now) instead of `removed: Option<&str>`; `Housekeeper::trash_found` is `trash_leftover` for a folder
  whose place the caller vouches for (`~/.npm/_cacache` is not directly in a leftover root).
- **`core::history`:** `Change::Caches` (`"caches"`).
- **CLI:** `housekeeper caches [CACHE…] [--all|--limit N] [--clean] [--which ticked|all] [--yes] [--json]`
  (`crates/cli/src/caches.rs`); `history` shows `caches`.
- **Desktop page:** the `Change` type, the change texts and the step description know `caches` and
  `clean-package-cache`. No view yet (10.7).
- **Test support:** `Fixture::aged` sets a file's or folder's modification time; the stub platform has a package tool
  with a cache and `Stub::caches`.
- **Docs:** README ("Caches"), D69, CHANGELOG, plan, this record and its row in [changes](README.md).

## Why
Chunk 10.3 of Phase 10: the biggest safe-to-lose space on a developer's machine is caches, and each tool empties its
own differently.

Choices:
- **The tool's own command for the system's cache**, through the root helper, as for removals (D25): `apt-get clean`
  and the like know what is theirs, and a folder under `/var/cache` is not for the helper's `trash` operation.
- **Trash for the home folder's**, as the plan says: recoverable (D43), and one rule for everything the user owns. The
  space only returns when the Trash is emptied, which the output says.
- **A folder nobody is named after is ticked only after 90 days without a write.** Without an owner there is no other
  evidence it is unused. Reading a cache (a model downloaded once) does not change its time, so such a folder can be
  ticked while in use; it goes to the Trash, not away, and the review lists it.
- **One recheck per cleaning**, not per folder: a fresh scan is about a second, and a cleaning can have dozens of
  folders.
- **No stored result and no `--last`:** nothing here is slow enough to need one (0.7 s on this computer).

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied
  and `cargo deny check` (the results are in the pull request); the desktop page's `npm test` and `npm run build`. New
  tests cover: the tool's cache, a source's and stale and fresh unnamed folders found, with the installed item's, the
  shared and Housekeeper's own folders left out; a folder not ticked when it was not counted to the end; the caches of a
  removed app left to `leftovers`; a tool's cache emptied through the helper and the others moved to the Trash as two
  recorded changes (a cache inside `~/.npm`, only that cache going); a folder that stays when an installed item is
  named after it by the time it would go; the helper's operation, refused for a tool that is not the system's; and the
  CLI's text.
- On this computer, `housekeeper caches` took 0.7 s and found 54 caches, 6.3 GB, 4.2 GB ticked: uv 1.6 GB, npm 944 MB,
  cargo 759 MB, apt 726 MB, pip 144 MB, and folders such as `goimports` and `typescript` untouched for months.
  Nothing was cleaned here.
- The user's side in a throwaway home (`HOME` pointed at a temporary folder with `~/.npm`, a stale and a fresh folder in
  `~/.cache`): listing; `caches npm folder:oldthing --clean --yes` (both in the Trash, `~/.npm/_logs` kept, one `caches`
  entry in `history`, exit 0); a fresh folder named and cleaned; a cache that is not listed (exit 2); no terminal and
  no `--yes` (exit 3).
- **Not run:** the root helper's `apt-get clean` on a real system (it needs the installed helper and an administrator's
  password; asked from here, the attempt ended with "not authorized to change the system's software"). The helper's side is covered by the test above with a fake
  tool; the commands of dnf, zypper and pacman were not run, as this computer has none of them.

## Known limits and follow-ups
- **Reading does not update a folder's time**, so a stale-looking folder may be in use (see above).
- **Per-app caches of installed apps** (`~/.cache/google-chrome`) are not listed: they belong to an app, and
  [storage](0106-storage.md) shows them with it. Only folders nobody is named after are.
- **Flatpak's per-app caches** (`~/.var/app/*/cache`) and its system temporary files are not covered.
- **rpm-ostree has no cache here;** `rpm-ostree cleanup` is for a later look.
- **Pacman's size is its whole cache folder,** of which `--clean` keeps the installed packages (said in the list).
