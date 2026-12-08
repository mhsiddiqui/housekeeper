# 0109: List and remove orphaned dependencies (`housekeeper orphans`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/orphans`, #99
- **Plan chunks:** 10.4 (done; see [plan](../planning/plan.md))
- **Commits:** `a4eed37`, and the commit list

## What changed
- **`core::orphans` (new):** the `OrphanFinder` ability (`orphans`, `plan`), `Housekeeper::orphans(&Scan)` returning an
  `OrphanSet` per source (packages, kept, one removal plan with the tool's simulation), `orphans_still_as_reviewed` and
  `remove_orphans`. Decision D70 in [architecture](../architecture/README.md).
- **`core::carry`:** `carry_plan` carries a plan of several packages as one change; `core::history` has
  `Change::Orphans`.
- **Linux:** apt, dnf and pacman implement `OrphanFinder` (their native sources dpkg, rpm and pacman delegate to
  them); the Flatpak and Homebrew sources implement it themselves. `tools::removal_of_all` plans several packages as one
  step per `MAX_PACKAGES`; pacman's simulation is shared by one and several packages.
- **CLI:** `housekeeper orphans [SOURCE] [--remove] [--yes] [--json]` (`crates/cli/src/orphans.rs`); `history` shows
  `orphans`.
- **Desktop page:** the `Change` type and change texts know `orphans`. No view yet (10.7).
- **Docs:** README ("Orphaned dependencies"), D70, CHANGELOG, plan, this record and its row in [changes](README.md).

## Why
Chunk 10.4 of Phase 10. A package manager knows which dependencies were installed only for others; Housekeeper adds
the review and the guard rails the removal flow already has (D5, D32, D37, D44).

Choices:
- **The tool's own list, not a graph of our own.** What is an orphan depends on what the user marked as installed on
  purpose, which only the package manager records.
- **Remove by name through the existing `remove-packages` operation**, not `apt-get autoremove`: exactly the reviewed
  packages go, the helper checks each name against the database, and no new root operation exists.
- **All or nothing per source.** A subset would need another simulation and a way to choose; marking a package manual
  does the same through the tool, and it stops being listed.
- **Blocked on any surprise:** if apt's simulation of removing the list takes a package that is not on it, nobody
  reviewed that package.

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied
  and `cargo deny check` (the results are in the pull request); the desktop page's `npm test` and `npm run build`. New
  tests cover, in core: one plan with its simulation and a protected package kept out; a plan blocked when the
  simulation would also take an unlisted or a protected package; no set when the tool lists none, cannot say or its
  source was not read; the plan carried out through the helper and recorded as one `orphans` change; a blocked plan not
  carried out; a review stale when the list changed. In the Linux crate: apt's autoremove and its simulation of the set;
  pacman's list, including its exit 1 for none; dnf's output matched to installed ids; Flatpak's table and the exact
  refs removed per installation; Homebrew's output; and the CLI's text.
- On this computer (apt and Flatpak) `housekeeper orphans` lists nothing: apt's autoremove and Flatpak's unused list
  are both empty. So the removal was not run for real here.
- **Not run on a real system:** dnf, pacman and Homebrew are not installed here, and Flatpak and apt had no orphans;
  their parsing is tested against samples of the documented output. Flatpak's table format in particular was written
  from its source and documentation, and a different layout would show as "nothing listed", never as a wrong removal
  (a row is matched to an installed ref before it counts).

## Known limits and follow-ups
- **No subset.** See above.
- **zypper and rpm-ostree** have no finder: `zypper packages --unneeded` needs its table read, and rpm-ostree has no
  such list.
- **apt's autoremove includes old kernels** that are not the running one; they are listed like any other package.
- **Flatpak's removals ask polkit per installation** when the system installation is involved, as every Flatpak removal
  does.
