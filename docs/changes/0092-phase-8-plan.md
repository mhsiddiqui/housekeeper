# 0092: Plan Phase 8 (environment) and decide how it works

- **Date:** 2026-12-06
- **Branch / PR:** `docs/phase-8-plan`, #82
- **Plan chunks:** Phase 8 split into 8.1–8.7; nothing built
- **Commits:** `a9f3fe8`, and the commit list

## What changed
This change adds a plan and decisions only, as [0078](0078-phase-7-plan.md) did for Phase 7.

- **[Plan](../planning/plan.md):** Phase 8 is in progress (🚧), with seven chunks:
  - 8.1 reading the environment (variables, PATH entries and aliases for bash, zsh, sh, fish and apps started from
    the menu, each with its file, line and who added it) and `housekeeper env`;
  - 8.2 each shell's PATH worked out in order, its findings, `housekeeper path` and `housekeeper which`;
  - 8.3 changing the environment through Housekeeper's own files, with backups and undo;
  - 8.4 removing an app also removes the startup-file lines it added;
  - 8.5 suggested fixes, each a reviewed plan;
  - 8.6 the desktop app's Environment view;
  - 8.7 secrets kept in the system keyring.
- **New decisions in the [architecture](../architecture/README.md#decisions):**
  - **D62: reading the environment.** The startup files are read, never run. The platform names each shell's files
    in load order (`Platform::environment_files`). A file sourced by a literal path is read in its place. Lines that
    compute a value or sit inside a condition are listed as written, never guessed. System files are shown, never
    changed in Phase 8.
  - **D63: changing it.** Housekeeper writes its own files (`~/.config/housekeeper/env.sh`, a fish `conf.d` file, an
    `environment.d` file), loaded by one line added once to `.bashrc` and `.zshrc`. A line the user or an installer
    wrote changes only when that entry is edited. Every change is reviewed, backed up, recorded and undoable, and runs
    as the user.
  - **D64: PATH and "which command runs".** Each shell's PATH is worked out from D62's entries, shown beside the
    session's, with duplicates, missing folders and folders no file adds.
  - **D65: secrets.** Variables whose names look like secrets are masked wherever they are shown; from 8.7 they are
    kept in the keyring.
  - **D66: removing an app's startup lines.** The removal review lists the lines D36 finds, ticking the ones that only
    point at the item's folder.
- **[Spec](../product/spec.md):** `/etc/environment` and `/etc/profile.d` are shown but not changed, and the files are
  read, never run; the spec's "`/etc/environment` (through polkit)" line is gone.
- **Decision range:** D1–D66 in AGENTS.md and docs/README.md.

## Why
Phase 8 was one line in the plan, and that line ("edits go into a Housekeeper-managed block") disagreed with the spec
("its own files, never scattered edits"). The owner chose, when asked:

| Question | Options | Chosen |
|---|---|---|
| Where Housekeeper writes what the user adds | Its own files, loaded by one line in `.bashrc`/`.zshrc` · a marked block inside each startup file | Its own files (D63) |
| How it learns what the shells end up with | Read the files only · also start login shells (`bash -lic`, `zsh -lic`) | Read only (D62): starting a shell runs everything the startup files start |
| Variables that look like secrets | Masked, and kept in the keyring in a later chunk · masked only | Keyring in its own chunk, 8.7 (D65) |
| Variables for every user (`/etc/environment`, `/etc/profile.d`) | Shown, never changed · changeable through a new root helper operation | Shown, never changed in Phase 8 (D62) |

The plan and decisions were drafted before 0.5.0 and set aside for the release ([0090](0090-release-0.5.0.md)).

## How it was verified
Docs only: no code changed, so the Rust checks were not run. Every link added in this record and in the plan resolves
to a file in the repository.

## Known limits and follow-ups
- **Design only.** Each chunk builds its part and adds its own record.
- **Changing system files** (`/etc/environment`, `/etc/profile.d`) needs a new root helper operation; it is not
  planned in Phase 8.
- **Shells beyond bash, zsh, sh and fish** (nushell, tcsh, xonsh) are not read.
