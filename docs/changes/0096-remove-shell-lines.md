# 0096: Take an app's shell lines out with it when it is removed

- **Date:** 2026-12-06
- **Branch / PR:** `feat/remove-shell-lines`, #86
- **Plan chunks:** 8.4 (see [plan](../planning/plan.md))
- **Commits:** `d0f22b6`, and the commit list

## What changed
- **Core, `environment::lines`** (new):
  - **`LineUse`:** what a line does with an item when that is all it does: `Path` (puts folders inside the item's
    on `PATH`), `Variable { name }` (sets a variable to a path inside it), `Source` (loads a file inside it), or
    `Installer` (a line the item's recipe names).
  - **`StartupText`:** a startup file read once with 8.1's reader. `use_of` tells what one line does with a folder,
    from its single statement written with nothing but paths, `$HOME`, `~` and `$PATH`. `tied` says why a line cannot
    come out alone.
- **Core, `environment::script`:** the parser now records `Parsed::tied`, the lines that start or end inside a block
  (`if`, `case`, loops, functions, `{ … }`) and the lines a command goes on over (a trailing `&&`, `||` or `|`, a
  backslash, a word over several lines, a here-document).
- **Core, `leftovers`:**
  - **`ShellLine`:** gains `only` (its `LineUse`), `stays` (why it cannot come out) and `preselected()`.
  - **Which lines are listed:** a removal's shell lines are those naming the item's folder, plus the lines its recipe
    names (`RemovalPlan::lines`), matched with the spaces around and between words squeezed.
  - **Housekeeper's own files:** they are read too. Their lines stay, since `housekeeper env unset` and `path remove`
    change them.
- **Core, `carry`:**
  - **`Housekeeper::remove`:** takes the chosen `ShellLine`s and takes them out after the leftover folders, from the
    last line of each file up. Each one is 8.3's `EditLine` step with a copy of the file first.
  - **Changed lines:** a line that no longer reads as it was found is skipped and stays. The removal does not fail.
- **Core, `undo`:** an explicit change number is refused unless the change is to the environment (or an undo).
  Removals record copies now, but are not undone.
- **Core, `Host::rewrite`:** follows a symlinked startup file and writes where it points, so the link stays.
- **Linux, `recipe.rs`:**
  - **`[remove] lines`:** the lines the tool's installer adds. Empty, multi-line or padded entries are rejected.
  - **Recipes:** Bun, nvm, pyenv, SDKMAN!, Atuin and Volta name theirs.
- **CLI:**
  - **`--lines`:** `housekeeper remove --lines its-own|none|all` (default `its-own`: the lines that only point at the
    item or that its installer added; `all`: every line that can come out).
  - **Confirmation:** the question counts the lines.
  - **Review:** `show` and `remove --dry-run` say for each line what it does and whether it comes out, stays (and
    why), or "does more than point at it".
- **Desktop:**
  - **Removal review:** lists the lines with a checkbox each. The ones that come out with it are ticked; the ones that
    stay are disabled and say why.
  - **Rejecting lines:** `remove` takes the ticked lines and rejects one that stays.
  - **History:** shows each line's step ("Take line 5 out of /home/me/.bashrc").
- **`scripts/test-package.sh`:** a fake `~/.bun` with its `.bashrc` lines is removed with the installed package, and
  the folder and the lines must be gone.
- **Docs:**
  - **Architecture:** D66 says how it was built; D34 (recipe `lines`), D36 and D38 point to it; the Leftovers and
    Recipes sections are updated.
  - **README:** "Removing an app", backups, safety, desktop and roadmap.
  - **Plan and CHANGELOG:** plan 8.4 ✅; CHANGELOG has a new entry.

## Why
Plan chunk 8.4 (decision D66). Until now `show` listed the lines that name an item's folder but nothing took them out,
so a removed tool left a `PATH` entry pointing at nothing, or a `source` of a file that is gone, failing in every new
shell. Lines are offered like leftover folders (D38): only the ones that do nothing but point at the item are ticked,
so a line that also does something the user may still want is never taken out without being chosen. A line that is
part of a block or of a command over several lines stays: taking it out alone could break the file. Removals are not
undoable with `housekeeper undo`: putting a gone app's lines back would only bring back the lines that fail.

## How it was verified
- **Workspace checks (after the last edit):** all passed.
  - `cargo fmt --all --check` and `rustfmt --check` on `sources/*.rs` and `tools/*.rs`: clean.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
  - `cargo test --workspace --all-features`: all passed (core 122, Linux 244, others 9 and 1).
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`: clean.
  - `cargo deny check`: ok.
- **Desktop checks:** all passed.
  - `npx tsc --noEmit`: clean.
  - `npm test`: 53 passed.
  - `npm audit --omit=dev`: 0 vulnerabilities.
  - `src-tauri`: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean; `cargo test` 3 passed.
  - `cargo deny` with the desktop manifest: ok.
- **New tests:**
  - `lines.rs`: what a line does; lines in a block or a command over several lines are tied, a whole block on one
    line is not; fish and `environment.d` lines.
  - `leftovers.rs`: `shell_lines_name_the_items_own_folder_or_its_installer_and_say_which_come_out_with_it`.
  - `carry.rs`: `a_removal_takes_its_lines_out_after_its_steps_copying_each_file_and_a_line_edited_since_stays`.
  - `recipe.rs`: two cases rejecting bad `lines`.
  - `changes.test.ts`: two tests for `lineText`.
- **Real machine, dry runs (Ubuntu 26.04, bash):** `housekeeper remove --dry-run` listed the expected `~/.bashrc`
  lines.
  - `manual:installer/nvm`: lines 144, 145, 146 and 204.
  - Bun: lines 206 and 207.
  - Atuin: `~/.profile` line 34, and `~/.bashrc` lines 271 and 273.
  - pyenv: lines 124, 125, 126 and 134.
- **CLI removal, throwaway home (`env -i HOME=/tmp/hk-home2`):** `housekeeper remove` of a fake Bun.
  - `~/.bun` went to the Trash, and lines 5, 4 and 3 came out in that order.
  - The lines of an `if` block stayed.
  - Three copies were left at mode 600; the first matches the original file.
  - bash still loaded the file afterwards.
- **Containers:** a smoke script installed the build, faked Bun's folder and lines, removed it and checked both were
  gone. It printed "ok" in `debian:stable`, `fedora:latest`, `archlinux:latest` and `opensuse/tumbleweed:latest`.
- **Desktop app (release build, under Xvfb, throwaway home with a fake Bun and five `.bashrc` lines):**
  - **Review:** "Remove…" listed every line.
    - Ticked: `# bun` and the `PATH` line ("Its installer added it"), and `BUN_INSTALL` ("Sets BUN_INSTALL to its
      folder").
    - Unticked: the alias ("Does more than point at it").
    - Disabled: the `if` line, saying why it stays.
  - **Removal:** after ticking the alias and confirming, `~/.bun` was in the Trash and the four lines were gone.
    - The `if` block stayed.
    - Four copies were in `~/.local/state/housekeeper/backups`.
  - **History:** "Removed · Bun" with five done steps (the Trash step, then lines 6, 5, 4, 3).

## Known limits and follow-ups
- **Files searched:** only the top-level startup files in the home folder (and Housekeeper's own) are searched, not
  files they load. zsh's files are read only when zsh is installed.
- **Lines that stay:**
  - A line inside a block always stays, for example Atuin's fish lines inside `if status is-interactive`. Taking out
    a whole block is not offered.
  - A recipe line is matched by its text. A line the user reworded, beyond spacing, is listed only if it names the
    folder.
- **No removal yet:** Homebrew and Oh My Zsh have no removal, so their lines are listed by `show` but never taken out.
- **Undo:** `housekeeper undo` does not undo a removal's line steps; the copies in `backups/` can be put back by hand.
- **Not fixed here:** README's privacy section still says Housekeeper "makes no network connections", which has not
  been true since the update checks (7.7).
