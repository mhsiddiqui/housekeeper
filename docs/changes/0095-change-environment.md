# 0095: Change the environment with a copy of every file, and undo it (`env set`, `alias set`, `path add`, `undo`)

- **Date:** 2026-12-06
- **Branch / PR:** `feat/env-changes`, #85
- **Plan chunks:** 8.3 (see [plan](../planning/plan.md))
- **Commits:** `9664653`, and the commit list

## What changed
- **Core, `environment::change`** (new):
  - **`EnvChange`:** `SetVariable` (with `Reach`: everywhere, shells or menu), `UnsetVariable`, `SetAlias`,
    `UnsetAlias`, `AddPath` (front or end; `moves` also takes the folder out of the user's other lines) and
    `RemovePath`.
  - **`Housekeeper::plan_environment_change`** reads the startup files afresh and gives an `EnvReview`: the lines each
    file gains, loses or has replaced (`LineChange`), the steps, cautions and blockers.
    `environment_still_as_reviewed` plans again before carrying out (D37).
  - **Housekeeper's own entries** are kept in `$XDG_STATE_HOME/housekeeper/environment.json`, with the checksum of each
    of its files as last written. They are rendered whole into `env.sh` (`export NAME='value'`, `alias`,
    `export PATH="$HOME/bin:$PATH"`), fish's file (`set -gx`, `abbr --add`, `fish_add_path --global --move`) and the
    `environment.d` file (`NAME=value`, `PATH=/folder:${PATH}`). A plan is blocked when one of them is not as last
    written. The record is the plan's last step, so undoing a change puts it back with the files.
  - **A line of the user's** changes only when it is the entry being changed and sets that one thing plainly: in the
    home folder, not computed or conditional, one statement on the line, not continued on the next. Its new value
    keeps what comes before it (`export`, `set -gx`, indentation). A `PATH` line with other folders is written again
    without the folder only when its value names nothing but folders, `$HOME` and `$PATH`. Lines Housekeeper leaves
    are listed as cautions, with why.
  - **The loading line**, with a comment, is appended to each of `OwnFiles::loaders` that lacks it when `env.sh` has an
    entry. A login bash or zsh that reads none of them gets a caution.
  - **Secrets** (D65) and `PATH` as a variable are blocked; so are values with a line break. A value with `$` or a
    backquote is not written for the menu apps.
- **Core, `undo`** (new): `Housekeeper::plan_undo(Option<usize>)` gives an `UndoReview` that puts back each copy a
  change's done steps kept, the last first. Without a number it takes the latest change to the environment not undone
  yet. It is blocked when a file's checksum is not the one its last step left, or a copy is gone.
  `undo_still_as_reviewed` checks again.
- **Steps** (`Action`), carried out as the user by `Housekeeper::change_environment` and `Housekeeper::undo`:
  `ReplaceFile` (while the checksum is as planned), `EditLine` (while the line reads as planned), `AppendText` and
  `RestoreFile`. Each keeps a copy of its file first in `$XDG_STATE_HOME/housekeeper/backups` (mode 600) and writes
  the file whole with `Host::rewrite`, which keeps its permissions. The root helper refuses them.
- **History:** `Change::Environment` and `Change::Undo`; `StepRecord::backup` (`Backup`: the file, its copy, its
  checksum after the step); `HistoryEntry::undoes`.
- **Host:** `rewrite`, `create_private`; `write_atomic` and `create_new` now share their code with them.
- **Platform:** `Platform::own_environment` (`OwnFiles`). Linux: `env.sh` in `$XDG_CONFIG_HOME/housekeeper`, loaded
  from `~/.bashrc` (bash installed) and zsh's `.zshrc`; `conf.d/housekeeper.fish` when fish is installed;
  `environment.d/60-housekeeper.conf` when `systemctl` is there.
- **Reading** (D62): `[ -f FILE ] && . FILE` (and `-e`, `-r`, `-s`, `[[ ]]`, `test`) is no longer conditional. The
  test holds whenever there is a file to read, so nvm's `[ -s "$NVM_DIR/nvm.sh" ] && \. "$NVM_DIR/nvm.sh"` and
  Housekeeper's own loading line are read as unconditional. `ReadFile` has the file's `syntax`.
- **CLI:**
  - `housekeeper env set NAME VALUE [--for everywhere|shells|menu]`, `env unset NAME`;
  - `housekeeper alias set NAME COMMAND`, `alias unset NAME`;
  - `housekeeper path add FOLDER [--end] [--for …]`, `path move FOLDER --front|--end`, `path remove FOLDER` (relative
    folders taken from where the command runs);
  - `housekeeper undo [NUMBER]`;
  - each with `--dry-run`, `--yes` and `--json`, and exit codes like `hold` (0 done, 3 not done, 4 failed; `undo` 2
    when there is no such change). The review lists the lines file by file (`- old`, `+ new`), then the plan.
  - `housekeeper history` numbers its rows.
- **Desktop page:** the new `Change` and `Action` kinds in its types; History describes the new steps.
- **Packages test** (`scripts/test-package.sh`): sets a variable for the shells, checks that an interactive bash of
  the release gets it, undoes it, and checks that `~/.bashrc` is back and `env.sh` gone.
- **Docs:**
  - [Architecture](../architecture/README.md): the `Platform` and `Job` rows, the Environment section, D62 and D63
    (below).
  - [Plan](../planning/plan.md): 8.3 ✅.
  - [README](../../README.md): usage, "Changing them", what Housekeeper keeps, privacy and safety, roadmap.
  - [CHANGELOG](../../CHANGELOG.md): the **Unreleased** entries.

## Why
Plan chunk 8.3, D63 as the owner chose it in [0092](0092-phase-8-plan.md). Building it settled what D63 left open,
now written into D63:
- **Which lines are edited in place.** D63 said a line is edited "only when the user edits that entry". `env set` on
  a variable that a plain line of the user's sets changes that line rather than adding an entry of Housekeeper's
  that would fight it; an entry is added only when no such line exists, or `--for` asks for one. Lines Housekeeper
  cannot rewrite safely (computed, conditional, several statements, outside the home folder) are left and named.
- **Every changed file is copied, Housekeeper's own included.** D63 copied only files Housekeeper does not own. Undo
  has to put Housekeeper's files and its record of entries back too, so they are copied the same way, and the record
  is written as a step of the plan.
- **Undo in order.** Undo checks each file against the checksum its last step left. An older change whose files later
  changes touched is refused until those are undone. `housekeeper undo` takes the latest change not undone yet, so
  running it again goes further back; undoing an undo puts the change back.
- **The loading line is not a condition.** Read as written, `[ -f F ] && . F` made everything in `env.sh` look
  conditional in `housekeeper env` and `path`. The test holds whenever the walker has a file to read, so D62 now
  treats it like the shell checks it already evaluated.
- **Secrets wait for the keyring (8.7).** Writing a token into `env.sh` would put it in plain text and in the history.

No new dependency.

## How it was verified
- **Checks:**
  - `cargo fmt --all --check`, and `rustfmt --check` on the sources' and tools' files;
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
  - `cargo test --workspace --all-features`;
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`;
  - `cargo deny check`;
  - for the desktop app: `npm test`, `tsc --noEmit -p .`, and for its crate `cargo fmt --check`,
    `cargo clippy --all-targets -- -D warnings` and `cargo test`.
- **New tests:**
  - **A new variable** goes into `env.sh` and the `environment.d` file, `~/.bashrc` gets the loading line, and
    `housekeeper env` then reads it for bash and the menu apps, not conditional. Planning it again has nothing to do.
    Undoing it puts `~/.bashrc` back and removes the files it created; undoing the undo puts it back.
  - **A plain line of the user's** is changed in place, indentation kept. The step fails, changing nothing, when the
    line was edited between review and carrying out; the copy holds the old file, mode 600. A variable set only under
    a condition cannot be unset (blocked, with the line named).
  - **`PATH`:** `path remove` writes a multi-folder line again without the folder and takes out a line that adds only
    it. `path move ~/bin --end` takes the folder out of the user's line and adds it at the end of Housekeeper's
    files. Moving a folder that is not on `PATH` is blocked.
  - **Blocked plans:** Housekeeper's file edited by hand blocks the next change, and undoing the earlier one. A secret
    and `PATH` as a variable are blocked too.
  - **The reader:** `[ -s F ] && \. F` and `test -r F && . F` are unconditional. `[ -f A ] && . B` is still
    conditional, and so is a test after another `&&`.
  - **Desktop page:** History tells a line taken out from a line changed, and a file put back from one removed.
- **On this machine** (Ubuntu 26.04, bash), the debug build with `HOME` set to a throwaway folder whose `~/.profile`
  loads `~/.bashrc`:
  - `env set JAVA_HOME /opt/jdk --dry-run` listed `env.sh`, the `environment.d` file and the two lines for
    `~/.bashrc`, and changed nothing.
  - `env set EDITOR nvim` changed `export EDITOR=vim` in place.
  - `path move ~/bin --end` wrote `export PATH="$HOME/bin:$PATH:/opt/go/bin"` again as `"$PATH:/opt/go/bin"` and added
    `export PATH="$PATH:$HOME/bin"` to `env.sh`.
  - After `env set`, `alias set ll 'ls -l'`, `path add /opt/tools/bin --end` and `env set EDITOR nvim` with `--yes`,
    `bash -ic` had `JAVA_HOME`, `EDITOR=nvim`, the alias and `/opt/tools/bin` last on `PATH`. `backups/` held seven
    copies, all mode 600, and `housekeeper history` listed changes 1–4.
  - `housekeeper undo` put `EDITOR=vim` back. `undo 1` was blocked, since `env.sh`, the `environment.d` file and the
    record changed after it (exit 3). `undo 9` exited with 2, `env set` without a terminal or `--yes` with 3, and
    `path move` without `--front` or `--end` was refused by the argument parser.
- **In containers** (`debian:stable`, `fedora:latest`, `archlinux:latest`, `opensuse/tumbleweed:latest`) the debug
  binary ran the packages test's new block as root: each release's interactive bash got the variable from `env.sh`,
  and `undo` put `~/.bashrc` back and took `env.sh` away.

## Known limits and follow-ups
- **A trailing comment** on a line changed in place (`export EDITOR=vim # mine`) is not kept.
- **Lines Housekeeper does not rewrite:** fish `PATH` lines with several folders, zsh's `path+=(…)`, and `PATH`
  lines that name other variables. They are named in the plan and left as they are.
- **The loading line** goes into `~/.bashrc` and `.zshrc` only. A login shell that does not read them gets a
  caution, not a line in its own file.
- **`path add --end`** cannot win against an earlier line that adds the same folder; the plan names that line, and
  `path move` takes it out.
- **The fish file** is written only when fish is installed when a change is made. Installing fish later does not
  write it until the next change.
- **Undo** can be refused while later changes touched the same files. Undo those first, newest first.
- **Secrets in the keyring:** 8.7. **Removing an app's own lines with it:** 8.4. **Suggested fixes:** 8.5.
  **The desktop app's Environment view:** 8.6.
- The README's privacy section still says Housekeeper "makes no network connections", which has not been true since
  7.7 (release notes and update lookups); left for its own fix.
