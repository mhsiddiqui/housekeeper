# 0110: Show what starts at login and which app opens what (`housekeeper startup`, `housekeeper defaults`)

- **Date:** 2026-12-08
- **Branch / PR:** `feat/startup-defaults`, #100
- **Plan chunks:** 10.5 (done; see [plan](../planning/plan.md))
- **Commits:** `05b9cc0`, and the commit list

## What changed
- **`core::startup`, `core::defaults` (new):** `Housekeeper::startup(&Scan)` and `defaults(&Scan)`, with the types
  (`StartupEntry`, `RawStartup`, `DefaultEntry`, `RawDefault`, `COMMON_TYPES`) and `owners_of`, which asks every source's
  package database once who owns a list of files. Two new optional abilities of the platform, `startup_entries` and
  `default_apps`. Decision D71 in [architecture](../architecture/README.md).
- **Linux:** `startup.rs` (the XDG autostart folders and the user's systemd units, read from files), `mimeapps.rs`
  (`mimeapps.list` and `mimeinfo.cache`) and `keyfile.rs` (the key-file format they share).
- **CLI:** `housekeeper startup [--json]` and `housekeeper defaults [TYPE…] [--all] [--json]`
  (`crates/cli/src/startup.rs`).
- **Test support:** the stub platform lists one startup entry per file in `/etc/xdg/autostart` and one default app.
- **Docs:** README ("Startup apps and default apps"), D71, CHANGELOG, plan, this record and its row in
  [changes](README.md).

## Why
Chunk 10.5 of Phase 10: what starts at login and which app opens a type are what people most often want to know about
their apps and cannot find, and 10.6 changes them, which is only safe when it is known which file decides.

Choices:
- **Read files, run nothing:** `systemctl --user` would show more (timers' state, failed units) but starts a process per
  question and answers differently in a session than outside one.
- **The item that owns the file, not the one whose name matches:** the file's package, from the package database, as
  `who` does.
- **The user's choices and the common types by default;** the system's own `gnome-mimeapps.list` alone names hundreds
  of types.

## How it was verified
- `cargo test --workspace --all-features`; `cargo fmt --check`, `clippy -D warnings`, `cargo doc` with warnings denied
  and `cargo deny check` (the results are in the pull request). New tests cover: the autostart folders (a user's copy
  replacing the system's, and each reason an entry does not start); the units (linked from a `*.wants` folder, masked and
  dangling ones left out); the most important file deciding a type, the user's choice skipping an app that is not
  installed, a removed association, and a desktop's own file before the general one; each entry's owner and the
  entries that do not start coming last; an app named as its menu names it with its item; and the CLI's text.
- On this computer, `housekeeper startup` took 0.5 s and listed Ubuntu's own entries and units, each with its package;
  `housekeeper defaults` took 0.4 s and showed that Brave opens `https` by `~/.config/mimeapps.list`, Firefox
  (a snap) `mailto` because nobody chose, and PdfCraft `application/pdf`.

## Known limits and follow-ups
- **Only systemd units that are enabled by a link** are listed; a unit started by another unit's dependency or by D-Bus
  activation is not "at login" in the sense a user asks. Timers and sockets are listed with services.
- **GNOME Shell extensions, `~/.xprofile` and shell startup files** also start things; the shell files are the
  environment's (`housekeeper env`), the rest are not read.
- **A desktop entry whose ID has dashes for subfolders** (`kde4-foo.desktop` for `kde4/foo.desktop`) is not found by the
  installed check, so a default naming it falls back to the next app.
- **Changing them** is 10.6.
