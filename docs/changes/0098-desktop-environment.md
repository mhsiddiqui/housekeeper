# 0098: Show and change the environment in the desktop app, and undo from History

- **Date:** 2026-12-07
- **Branch / PR:** `feat/desktop-environment`, #88
- **Plan chunks:** 8.6 (see [plan](../planning/plan.md))
- **Commits:** `3d91e9f`, and this commit list

## What changed
- **Desktop backend (`crates/desktop/src-tauri`):**
  - New commands, each allowed in `build.rs` and `capabilities/default.json`:
    - `environment` gives the startup files' reading with the suggested fixes (`Housekeeper::environment`,
      `Housekeeper::suggestions`).
    - `which` answers for one command (`Housekeeper::which`).
    - `plan_environment_change` takes an `EnvChange` and `plan_fix` a suggestion's id. Both plan from a fresh read and
      keep the `EnvReview` as a numbered review, as removals and installs are kept. A fix is planned only while it is
      still suggested.
    - `change_environment` queues a reviewed change.
    - `plan_undo` takes a change's number in the history and keeps its `UndoReview`; `undo` queues it.
  - The worker checks each change again before it runs (`environment_still_as_reviewed`, `undo_still_as_reviewed`),
    then runs it with `Housekeeper::change_environment` or `Housekeeper::undo`.
  - `about` also gives the home folder, so the page can write `~` for it.
- **Desktop page (`crates/desktop/src`):**
  - **Environment** in the sidebar (`Environment.tsx`), with three tabs:
    - **Variables** and **Aliases:** what each line sets, who reads it, where it is set and who added it. Values are
      marked computed or conditional; secrets stay hidden.
    - **PATH:** a chosen reader's folders in order. Each folder shows the line that put it there, and whether it is
      missing, repeated, conditional or not given to the running apps yet. Folders only the menu apps have now and
      the lines that leave the result partial are listed below.
  - The view also lists the suggested fixes (the first three, then all) and has a "Which command runs?" lookup.
  - **Changes from the view:**
    - Set a variable or an alias, put a folder on `PATH` (front or end, and who gets it), or change a row.
    - Move a folder to the front or the end.
    - Remove a variable, an alias or a folder. Remove is offered only for lines in the home folder, which Housekeeper
      may change.
  - **`EnvModal.tsx`:** shows a change's review (each file's lines before and after, cautions, blockers and the steps)
    and queues it.
  - **History:** offers **Undo…** on each change to the environment (and each undo) whose steps kept copies, until an
    undo of it went through; such a change is marked undone. `newestEntriesFirst` now numbers the entries as the
    history does.
  - The views read the environment again when a change to it, an undo or a removal ends.
  - `environment.ts` holds the view's text helpers; `changes.ts` gains `undoStates`.

## Why
Plan chunk 8.6: the desktop app showed nothing of Phase 8.

The page sends what the user asks for, never the lines or files to change. The backend plans from a fresh read and
keeps the review under a number, as D51 does for removals and installs. D51 now says so for the environment and undo.

## How it was verified
- `npx tsc --noEmit -p .`: clean. `npm test`: 60 tests passed, including the new ones for the view's text helpers,
  the history's numbering and the undo states. `npm audit --omit=dev`: no vulnerabilities.
- `crates/desktop/src-tauri`: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean;
  `cargo test` passed (3); `cargo deny check`: advisories, bans, licences and sources ok.
- The workspace checks from AGENTS.md: `cargo fmt --all --check` and the `rustfmt --check` of the sources and tools
  clean, `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean, `cargo test --workspace
  --all-features` 381 passed and 0 failed, `cargo doc` with `-D warnings` clean, `cargo deny check` ok.
- **The release build on this Ubuntu 26.04 machine** (`npm run tauri build -- --no-bundle`), run under Xvfb with a
  throwaway home. Its `.bashrc` held `fgrep`/`ll` aliases, `EDITOR`, `JAVA_HOME`, `~/tools/bin` put on `PATH` twice,
  a missing `/opt/gone/bin` and a `GITHUB_TOKEN`.
  - The view listed 20 variables and 2 aliases, and fixes for `JAVA_HOME`, the repeated `~/tools/bin`, the missing
    folder and `fgrep`. The PATH tab marked `/opt/gone/bin` "no such folder" and the repeat "same folder as #2: never
    used"; the first folder's **↑ Front** and the last one's **↓ End** were disabled.
  - The repeated-folder fix showed `~/.bashrc:5` taken out; after **Change**, `.bashrc` had lost that line and a copy
    was in `~/.local/state/housekeeper/backups`. The view read the files again without the fix.
  - History listed the change with **Undo…**. The undo review named the copy to put back; after **Undo**, `.bashrc`
    was the same as before the fix (`diff` empty), and History marked the change undone with **Undo…** on the undo.
  - Setting `EDITOR` to `nvim` reviewed as a replacement of `~/.bashrc:3`; cancelled.
  - The `fgrep` fix rewrote line 2 to `alias fgrep='grep -F --color=auto'` and showed in Activity as done.
  - Looking up `fgrep` showed the alias and `/usr/bin/fgrep` with its package.
  - The table's columns line up across rows. Variables and folders set only outside the home folder show **Change…**
    or the moves, but no **Remove…**.

## Known limits and follow-ups
- The view reads the whole environment, with every source for who added a line, each time it opens or a change ends;
  on this machine that takes a few seconds.
- Under Xvfb without a systemd user manager, the view says what the menu apps get could not be read, as `housekeeper
  env` does.
- Secrets in the keyring (8.7) are not in this change.
