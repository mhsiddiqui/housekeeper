# 0124: Update Housekeeper itself

- **Date:** 2026-12-09
- **Branch / PR:** `feat/self-update`, #114
- **Plan chunks:** 9.2 (see [plan](../planning/plan.md))
- **Commits:** `f6973cd`, `d704143`, and the commit list

## What changed
- **Core:** `Platform` gains `own_update`, `plan_own_update` and `own_notes` (default: nothing); `OWN_ORIGIN`
  (`github.com/mhsiddiqui/housekeeper`) marks an update that is Housekeeper itself. `check_one` adds the platform's
  answer for each installed package to its source's check when the source's tool offered no update for it; `plan_from`
  splits a source's chosen updates into the tool's (planned by its updater) and Housekeeper's (planned by the
  platform), merging both into the source's one plan; `release_notes` asks the platform for Housekeeper's.
- **Linux (`own.rs`):** the package named `housekeeper` of dpkg, rpm or pacman, or an AppImage of that name, is
  Housekeeper. The latest GitHub release newer than its version is the update. The plan is a `Download` step for the
  release's file for that source and the processor (`housekeeper_*_amd64.deb`, `housekeeper-*.x86_64.rpm`,
  `housekeeper-*-x86_64.pkg.tar.zst`, `housekeeper-*-x86_64.AppImage`, the arm64 and aarch64 ones likewise), checked
  against GitHub's digest or the release's `SHA256SUMS`, and an `InstallAfter` that replaces the package: the install
  review of D61 does the rest. `github_digest`, `published_checksum`, `free_path` and `release_version` moved from
  `appimage.rs` to `published.rs` to be shared; the release's `body` is read for "what's new".
- **Desktop app:** the Updates view shows a banner when the check holds Housekeeper's update ("Update Housekeeper…",
  "What's new"); after Housekeeper is installed over itself a message says to close it and open it again.
- **Docs:** D76, plan 9.2, README (the Updates section), CHANGELOG, this record.

## Why
The owner noted that Housekeeper had to be downloaded and installed by hand for every release. Housekeeper is
installed from a file, so no package manager ever offers a newer one; the same "download, check, install through the
review" path that updates AppImages (D61) is the one that fits, and it needs no new queue, history or helper code
(D76).

## How it was verified
- `cargo test`: the Linux tests (an update only for a newer release of the package named `housekeeper`; the plan's file
  for rpm with GitHub's digest and the refusal for a source the release has no file for; a missing checksum said so;
  the release text as notes) and a core test (one plan for the source holding the tool's updates and Housekeeper's,
  only the download when Housekeeper alone is named, the plan unchanged when checked again); `npm test` for the page's
  helper.
- A throwaway test against the real GitHub API with packages claiming old versions: for dpkg, rpm, pacman and AppImage
  the update was 0.7.1 with the right file of the published 0.7.1 release, its SHA-256 equal to the one in the
  release's `SHA256SUMS`, and release text for the notes; a package at 0.7.1-1 had no update. The scratch test was
  deleted.
- `housekeeper updates --json` on this machine (0.7.1 installed): no warning from the check, no Housekeeper update.
- `cargo fmt`, `clippy -D warnings`, `cargo test --workspace --all-features`, `cargo doc`, `cargo deny check`.

## Known limits and follow-ups
- Not run: carrying out an update of Housekeeper through the root helper and the install review, and the desktop banner
  with a real newer release: there is none newer than the installed 0.7.1 yet, so the first release after this change
  is where both can be tried for real. Each step is one that AppImage updates and `housekeeper install` already ran.
- A Housekeeper installed any other way (tarball, `cargo install`) is not checked.
- "Update all" includes Housekeeper (its source keeps holds); its install still waits for a review in Activity.
