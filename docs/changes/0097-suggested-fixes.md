# 0097: Suggest fixes for the environment, each a reviewed plan (`housekeeper env fix`)

- **Date:** 2026-12-07
- **Branch / PR:** `feat/env-fixes`, #87
- **Plan chunks:** 8.5 (see [plan](../planning/plan.md))
- **Commits:** `93fa15b` (0096's commit list), `2d667a2`, `a7f3d4a` (the reading fix for openSUSE, Debian and
  Fedora), and the commit lists

## What changed
- **Core, `environment::fixes`** (new):
  - **`Housekeeper::suggestions`:** reads the startup files once and asks what the menu apps get. For each finding
    it plans the fix on that same reading, and keeps the plan with the finding, blocked plans included.
  - **`Suggestion`:** an `id` (the finding's kind, then what the fix changes: `menu-lacks:variable:JAVA_HOME`), the
    `Finding`, the lines it is about, and the `EnvReview`.
- **The findings** (`Finding`), each offered only when a line in the home folder is involved:
  - **`BashOnly`:** a variable or alias only bash's files set, while the user's shell (`$SHELL`) is zsh and neither
    zsh nor the menu apps get it. Bash's own variables (`BASH_*`, `HIST*`, the prompts) and `LD_LIBRARY_PATH` are
    left out.
  - **`MenuLacks`:** a variable development tools look for (`JAVA_HOME`, `ANDROID_HOME`, `GOPATH` and twelve more).
    The shells get it, but neither the menu apps' files nor their session do.
  - **`LibraryPath`:** `LD_LIBRARY_PATH` set with no condition.
  - **`Repeated`:** a folder put on `PATH` again where an earlier copy already is.
  - **`Missing`:** something on `PATH` that does not exist, or is a file (`file: true`).
  - **`Hides`:** an alias named like a program on Housekeeper's own `PATH` that runs another command.
  - **`Obsolete`:** an alias running `fgrep` or `egrep` as a command.
- **Core, `environment::change`:** two new `EnvChange`s.
  - **`Share { name, alias, reach }`:** Housekeeper's own entry gets the value every line a shell reads gives the
    variable or alias. They must all set it plainly and agree. Those lines stay.
  - **`DropRepeats { folder }`:** takes the folder out of the user's lines whose copy comes after an earlier copy in
    every worked-out `PATH` that has it (`path::repeats`). The earlier copy must be one no condition guards.
  - **Shared reading:** `plan_environment_change` is split so suggestions plan on one reading
    (`plan_change_in`).
- **Which fix each finding gets:**
  - `BashOnly`: `Share` for the shells.
  - `MenuLacks`: `Share` for the menu.
  - `LibraryPath`: `UnsetVariable`.
  - `Repeated`: `DropRepeats`.
  - `Missing`: `RemovePath`.
  - `Hides`: `UnsetAlias`.
  - `Obsolete`: `SetAlias` with `grep -F` or `grep -E` written in.
- **CLI:**
  - **`housekeeper env fix`:** lists the suggestions, each with its ID, what it found, the lines, and the fix (and
    why it cannot be made now, when blocked). `--json` prints them.
  - **`housekeeper env fix ID`:** shows what it found and the plan, asks, checks again and makes it, like `env set`.
    It exits 2 for an unknown ID.
- **Reading the files (D62), changed for findings to hold on every distribution** (CI's first run failed on
  openSUSE, and a bare Debian or Fedora container offered no repeat):
  - **A shell's own file is read at its turn.** One that another of its files loads before then is skipped there and
    read where the shell reads it, without that file's conditions (`Visit::pending`). On openSUSE, `/etc/bash.bashrc`
    loads `/etc/profile`, which loads `~/.bashrc` inside an `if`. That made every `~/.bashrc` line conditional, and
    put its `PATH` changes before `/etc/bash.bashrc`'s own.
  - **A `PATH` copy keeps its line's own condition** (`PathFolder::own_condition`, not in JSON) apart from its file's
    loading. An earlier copy from the same file whose line has no condition of its own counts for a repeat: both hang
    on that one loading. Debian's `~/.profile` and Fedora's `~/.bash_profile` load `~/.bashrc` inside `if`.
- **Test stub:** `housekeeper_reading_with` (a chosen environment). `~/.zshrc` loads Housekeeper's file when zsh's
  files are read.
- **`scripts/test-package.sh`:** a folder put on `PATH` twice in `~/.bashrc` must be suggested and fixed, and an
  interactive bash must still have it.
- **Docs:**
  - **Architecture:** D64 now says how 8.5 was built; D62 has the own-file rule.
  - **README:** a new "Suggested fixes" section, and the roadmap.
  - **Plan and CHANGELOG:** plan 8.5 ✅; CHANGELOG has a new entry.
- **0096's commit list:** the commit that fills in 0096's commit hash missed PR #86 (the branch was pushed before it
  was made). It is carried here.

## Why
Plan chunk 8.5 (decision D64): 8.2 shows what is wrong with each shell's `PATH`, but fixing it was left to the user.
The product spec asks for the rest too: variables and aliases zsh misses, IDE variables menu apps miss, a global
`LD_LIBRARY_PATH`, and aliases that hide commands or use `fgrep`/`egrep`.

**Each fix is one existing reviewed change.** Making each finding one of D63's changes keeps the plan, the backups,
the history and `housekeeper undo` as they are.

**Sharing copies; it does not move.** `env.sh` loads at the end of `~/.bashrc`, so moving `export GOPATH=…` there
would break a later `export PATH="$GOPATH/bin:$PATH"`. Copying changes nothing bash or sh gets. `env set` then changes
both copies.

**A repeat must be a repeat for every shell that reads its line.** A line that is the only copy for a terminal's bash
but a repeat for a login bash stays. So does a repeat whose earlier copy has a condition of its own (it may not be
there when the shell runs). An earlier copy whose only condition is its file's loading does count, when the repeat is
in the same file, since the file is read once.

## How it was verified
- **Workspace checks (after the last code change):** all passed.
  - `cargo fmt --all --check` and `rustfmt --check` on `sources/*.rs` and `tools/*.rs`: clean.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
  - `cargo test --workspace --all-features`: all passed (core 127, Linux 244, others 9 and 1).
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`: clean.
  - `cargo deny check`: ok.
- **Desktop crate (`src-tauri`):** `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean;
  `cargo test` passed.
- **New tests (`environment/fixes.rs`):**
  - `each_finding_names_its_lines_and_its_fix_and_a_fix_carried_out_makes_it_go`: ten suggestions with their lines and
    no blockers. Carrying out the repeat, `fgrep`, zsh-alias and `JAVA_HOME` fixes changes the files as expected, and
    those findings go.
  - `a_fix_is_not_offered_where_it_would_change_what_a_shell_gets`: no fix is offered for a repeat that is the only
    copy for a terminal's bash, for a repeat whose earlier copy is guarded, or for a variable one line sets under a
    condition. A bash-only variable is a finding while `$SHELL` is zsh, and not while it is bash.
  - `a_repeat_in_a_file_a_login_loads_under_a_condition_is_still_offered`: Debian's `~/.profile` layout.
  - `grep_aliases_are_rewritten_only_where_they_run_the_old_names`: `modern_grep` and `runs`.
- **New test (`environment/mod.rs`):** `a_shells_own_file_loaded_early_under_a_condition_is_read_at_its_turn_without_one`
  (openSUSE's layout): the `~/.bashrc` variable is not conditional, and its `PATH` change comes after
  `/etc/bash.bashrc`'s.
- **This machine (Ubuntu 26.04, bash), list only:** `housekeeper env fix` listed nine suggestions.
  - Menu: `JAVA_HOME`, `ANDROID_HOME`, `ANDROID_SDK_ROOT` and `GRADLE_USER_HOME`, set in `~/.bashrc` only.
  - `LD_LIBRARY_PATH`: offered as blocked, because its line appends `$LD_LIBRARY_PATH`, which no file sets.
  - `~/.local/bin`: put on `PATH` again by lines 133 and 201.
  - nvm's `node` binary: put on `PATH` as if it were a folder. That run said "does not exist", which led to the
    `file` flag.
  - The `fgrep` and `egrep` aliases.
- **Dry runs on this machine:**
  - **The repeat fix:** planned to take out lines 201 and 133. It noted that `~/.profile:26`, under a condition,
    stays.
  - **The `fgrep` fix:** planned Housekeeper's own alias, because the `~/.bashrc` line is inside an `if`.
  - **The `JAVA_HOME` fix:** planned one line in `environment.d`.
  - **An unknown ID:** exited 2.
- **Throwaway home (`env -i HOME=/tmp/hk-fix`):** a `.bashrc` with a repeated folder, an `egrep` alias, `JAVA_HOME`
  and a missing folder.
  - Each of the four fixes was carried out with `--yes`, and the list was then empty.
  - `bash -n` accepted the new `.bashrc`, and the history held four changes.
  - Four `housekeeper undo --yes` put `.bashrc` back byte for byte and took the `environment.d` file away.
- **`scripts/test-package.sh`'s new block:**
  - **First CI run (#87):** it failed on openSUSE Leap and Tumbleweed (x86_64 and aarch64). Every other distribution
    passed.
  - **Reproduced:** the block was run on its own with a debug build, as root in bare containers. `housekeeper env fix`
    listed no repeat on openSUSE, Debian and Fedora; it printed "ok" on Arch.
  - **After the two reading changes:** it printed "ok" in `opensuse/tumbleweed`, `opensuse/leap`, `fedora`,
    `debian:stable` and `archlinux`.

## Known limits and follow-ups
- **The user's shell** is `$SHELL`: a zsh started from a bash login, or set as a terminal's command, is not seen.
- **A shared value is a copy:** editing the bash line by hand afterwards leaves Housekeeper's copy (which bash also
  loads last) as it was; `housekeeper env set` changes both.
- **Fixed lists:**
  - The development tools' variables are a fixed list of fifteen.
  - An alias is checked against programs on Housekeeper's own `PATH`, not against shell functions or builtins.
- **Lines Housekeeper cannot change:** a computed `LD_LIBRARY_PATH` line (the usual
  `…:$LD_LIBRARY_PATH`) cannot be taken out, so that fix is listed as blocked.
- **Not in 8.5:**
  - A command installed twice on `PATH` is still shown by `housekeeper which`, with no fix of its own.
  - The desktop app's Environment view, with these suggestions, is 8.6.
- **Conditions D62 could evaluate but does not:**
  - A block that tests which shell runs it (`if [ "$BASH" ]; then …`), or for the file it then loads
    (`if [ -f ~/.bashrc ]; then . ~/.bashrc; fi`), still makes what it wraps conditional for that reader. Only the
    `[ -f FILE ] && . FILE` form does not.
  - A conditional `PATH=` that replaces it drops what came before from the worked-out `PATH`. openSUSE's
    restricted-shell line does this, so `housekeeper path` there shows `/usr/lib/restricted/bin` and little else.
  - Both are older than 8.5 (8.1, 8.2), and are left for their own change.
- **Not fixed here:** README's privacy section still says Housekeeper "makes no network connections", which has not
  been true since the update checks (7.7).
