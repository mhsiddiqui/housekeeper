# 0143: Check for Housekeeper's own update without checking everything

- **Date:** 2026-12-13
- **Branch / PR:** `feat/check-own-update-only`
- **Commits:** see the pull request

## What changed
- **core:** `Housekeeper::check_own_update` (`update.rs`) reads only the packages of the sources that can hold
  Housekeeper (new `Platform::own_sources`; Linux: dpkg, rpm, pacman, AppImage) and asks the platform for the newer
  release (`own_update`, D76). No package manager is asked for updates. It returns `OwnCheck` (`found`, `installed`,
  `update`, `error`) and, when a last check is stored, replaces Housekeeper's entry in it and leaves the rest and its time
  as they were (`store_own`); with no stored check nothing is stored. Decision D80.
- **core:** `plan_updates` with only Housekeeper's own update named (and listed in the stored check), and
  `updates_still_as_reviewed` for a plan that holds only it, use that check instead of the full one.
- **desktop:** command `check_own_update` (capability, `build.rs`, handler); the About card's button runs it and its text
  says what it does ("Looks only at Housekeeper's own releases on GitHub… Your other software is checked in Updates").
  When Housekeeper is not a package or AppImage it keeps, the card says it cannot tell (`unknown`) instead of "no newer
  version". `ownVersion` takes the new result and prefers it unless it failed or the stored full check is newer.

## Why
Reported: the About card's check "is checking update for all", and its text said so. It ran the full check (every
package manager, minutes) to learn about one package; and clicking "Update Housekeeper…" then ran it again to plan.

## How it was verified
- `cargo test -p housekeeper-core update`: 3 new tests (the check alone and what it does to the stored check; a copy
  held by no source cannot be compared; planning Housekeeper's update leaves the stored full check alone, naming
  something else with it checks everything). With the planning shortcut removed, the planning test fails.
- `cargo clippy --workspace --all-targets --all-features -D warnings`, `cargo test --workspace --all-features`,
  `cargo fmt --check`, the desktop crate's `clippy`, `test`; `npx tsc --noEmit`, `npm test` (134 passed).
- Release build under Xvfb on a machine with Housekeeper 0.9.1 installed as a package: clicking the button, the card
  changed to "No newer version was found just now." in about 1.1 s (0.9.1 is the latest release, so that is correct).

## Known limits and follow-ups
- Not seen on screen: "a newer version is available" with the real check, and the "unknown" text (both covered by
  tests of `ownVersion` and the core check, not by a run).
- The re-check before carrying out an update of only Housekeeper now uses the own check; no test can tell it from the
  full re-check (neither stores its result), so that part is not covered.
- Updates' own "Check now" still checks everything; Home's "Check again" too.
- D79 and record 0140 are #130's (Storage and Cleanup keep their results), merged before this one; this PR is D80 and 0143.
