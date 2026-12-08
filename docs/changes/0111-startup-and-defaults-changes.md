# 0111: Turn startup entries off and on, and choose default apps (`startup disable`, `startup enable`, `defaults set`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/startup-changes`, #101
- **Plan chunks:** 10.6 (done; see [plan](../planning/plan.md))
- **Commits:** `2f962a4`, and the commit list

## What changed
- **`core::startup`, `core::defaults`:** `plan_startup`, `startup_still_as_reviewed`, `plan_default` and
  `default_still_as_reviewed`, with `StartupReview` and `DefaultReview`; two new platform abilities, `startup_plan` and
  `default_plan`. Decision D72 in [architecture](../architecture/README.md).
- **`core::carry`:** `change_startup` and `change_default` record a `startup` or `defaults` change with the copies the
  steps kept; **`core::undo`** undoes them too (`undoable`), and without a number undoes the latest change that kept a
  copy, not only an environment change (its refusal text says "there is no change to undo").
- **Linux:** `startup::plan` (the user's autostart file edited, or a hiding copy of a system entry, or the copy removed),
  `mimeapps::plan` and `choose` (the user's `mimeapps.list`).
- **CLI:** `housekeeper startup disable|enable ID`, `housekeeper defaults set TYPE APP`, each with `--dry-run`, `--yes`
  and `--json` like `env set`; `history` shows `startup` and `defaults`.
- **Desktop page:** the `Change` type and change texts know `startup` and `defaults`. No view yet (10.7).
- **Docs:** README, D72, CHANGELOG, plan, this record and its row in [changes](README.md).
- `Host`'s `sha256_of` is public: the platform crate needs it to name the checksum a step expects.

## Why
Chunk 10.6 of Phase 10: with 10.5 saying what starts and what opens what, the common next step is to change it.

Choices:
- **The specification's mechanism, not deletion:** a hiding copy is what desktops' own settings write, it is undone by
  removing it, and the system's file (a package's) is never touched, so a package update cannot undo or conflict.
- **No units:** `systemctl --user disable` owns those links, and a vendor unit's link under `/usr/lib` cannot be removed
  by the user at all (only masked, which has no step in the vocabulary of D63). Listing them is 10.5.
- **A caution, not a blocker, when the app does not list the type:** people choose such apps on purpose.
- **Reuse D63's steps** (`ReplaceFile` with a checksum, `RestoreFile`), so copies, checks and undo already work.

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied
  and `cargo deny check` (the results are in the pull request); the desktop page's `npm test` and `npm run build`. New
  tests cover: a system entry turned off by the user's hiding copy and on by removing it; the user's own entry edited in
  place, a condition entry not changed; `Hidden` and the off flags touched only in the entry group; choosing an app
  replacing one line and keeping the rest, creating a missing group or file, taking the app off removed associations;
  the plan's checks (type, ID, installed) and caution; a change recorded with its copy, with the plan of its undo; a
  blocked default when the app opens the type already.
- In a throwaway home on this computer (the real `/etc/xdg` entries): `startup disable` of GNOME Software (a hiding
  copy in `~/.config/autostart`, `startup` listing it as off with its reason), a second `disable` refused, `enable`
  (the copy gone), `undo` (putting the copy back), a unit and an unknown ID refused (exit 3 and 2); `defaults set
  text/plain org.gnome.Loupe.desktop` over a `mimeapps.list` with comments and another type (one line replaced,
  `defaults` showing it chosen by `~/.config/mimeapps.list`), then `undo` (the file as before).

## Known limits and follow-ups
- **Units are not changed** (see above), nor `~/.xprofile`, GNOME Shell extensions or shell startup files.
- **A default is one app:** the line becomes `TYPE=APP;`, as `xdg-mime default` writes it, dropping a fallback list the
  user wrote for that type.
- **The desktop's own `<desktop>-mimeapps.list` in the user's config folder** is read by `defaults` (D71) but not
  written: `mimeapps.list` is, and a `<desktop>-mimeapps.list` that names the type would still win.
