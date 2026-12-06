# 0093: Read every variable, PATH change and alias the startup files set (`housekeeper env`)

- **Date:** 2026-12-06
- **Branch / PR:** `feat/environment-read`, #83
- **Plan chunks:** 8.1 (see [plan](../planning/plan.md))
- **Commits:** `e8c82a4`, and the commit list

## What changed
- **Core, `crate::environment`** (new):
  - **Model:**
    - `Reader`: a login or terminal bash, zsh, a login sh, fish, or the apps started from the menu.
    - `Syntax`: sh, fish, or `NAME=value` with or without `$NAME` expansion.
    - `StartupFiles`: one reader's files, in order.
    - `Setting`: what one line sets, as `Sets::Variable`, `Path` (folders before, after, or instead of the old
      `PATH`), `Alias` or `Command` (an `eval`, or a file loaded by a name only running tells). Each `Setting` has its
      `Location`, the line's text, who reads it, whether it is conditional or computed, the lines that load its file,
      and `AddedBy`.
    - `Environment`: the settings, the files read and the warnings, with `schema` 1.
  - **Readers:** `script.rs` is a lexer and parser for POSIX shell and fish. It handles quotes, `$NAME`,
    `${NAME:-word}`, `$(…)` and backquotes, `\` continuations, comments, here-documents and redirections. It follows
    `if`, `case`, loops, functions, `{ }`, subshells, `&&`, `||` and pipelines. It reads `export`,
    `declare`/`typeset -x`, `set -a`, `alias`, `.`/`source`, `eval`, zsh's `path=(…)`, and fish's `set`,
    `fish_add_path`, `fish_user_paths`, `alias` and `abbr`. `keyvalue.rs` reads `environment.d` and `/etc/environment`.
  - **Walker:** goes through each reader's files in order. It keeps the values set so far, to resolve later lines and
    to follow `.`/`source` into the file they name (four deep, each file once per reader). It merges what several
    readers see into one setting per line.
  - **What it never evaluates:** conditions, except one that tests which shell runs it (`$BASH_VERSION`, `${BASH-}`),
    so Debian's `~/.profile` loading `~/.bashrc` counts for bash alone.
  - **Function bodies** are listed as conditional but change nothing later lines see; the `eval`s and files loaded
    inside them are not listed.
  - **Secrets (D65):** values of secret-looking variables, and the text of any line that sets one, are dropped
    before anything is returned.
  - **`Housekeeper::environment`** reads every source, as `who` does, to name who added each line (`AddedBy`).
  - **Who added a line:** an installed item's own folder in the home folder (D36's rule, now
    `leftovers::own_folder`), or a folder a source's known tool keeps itself in.
- **Core traits:**
  - `Platform::environment_files` replaces `Platform::shell_files`. The leftover shell lines of `show` and
    `remove --dry-run` now come from the user's files among them, which adds fish's `conf.d` and
    `~/.config/environment.d`.
  - New `Source::tool_folders`.
- **Linux:**
  - `environment.rs` lists each reader's files:
    - **bash and zsh:** only when installed.
    - **login bash:** `/etc/environment`, `/etc/profile`, `/etc/profile.d/*.sh` and the first of `~/.bash_profile`,
      `~/.bash_login` and `~/.profile`.
    - **terminal bash:** `/etc/bash.bashrc` or `/etc/bashrc`, then `~/.bashrc`.
    - **zsh:** its four files from `/etc/zsh` or `/etc`, then from `$ZDOTDIR` or home.
    - **login sh:** `/etc/environment`, `/etc/profile`, `/etc/profile.d/*.sh` and `~/.profile`.
    - **fish:** only when installed. Its `conf.d` folders are merged by name, the user's first, then come
      `/etc/fish/config.fish` and the user's `config.fish`.
    - **Menu apps:** `/etc/environment`, then systemd's `environment.d` folders merged by name, the user's first.
  - `Recipe::folders` gives a recipe's candidate install folders and its programs' folder. The manual source offers
    them as `tool_folders`, under the item ID the tool gets once installed.
- **CLI:** `housekeeper env [NAME] [--json]` prints four tables (variables, `PATH`, aliases, commands that may set
  more). Each row has who reads it (`bash`, `bash (login)`, `sh (login)`, `menu apps`…), `file:line (from the line
  that loads it)`, `conditional`/`computed` and who added it. `NAME` keeps what sets that variable or alias (`PATH`:
  every change), and exits with 2 when nothing does.
- **Packages test** (`scripts/test-package.sh`): `housekeeper env --json` must read the release's `/etc/profile`.
- **Docs:**
  - [Architecture](../architecture/README.md):
    - the `Platform` row and the `Source` sketch;
    - the leftovers paragraph;
    - a new "Environment" section;
    - D62, refined (below).
  - [Plan](../planning/plan.md): 8.1 ✅.
  - [README](../../README.md): usage, a section, privacy list, roadmap.
  - [CHANGELOG](../../CHANGELOG.md): an **Unreleased** entry.

## Why
Plan chunk 8.1, the first part of Phase 8 ([0092](0092-phase-8-plan.md)). Building it settled points D62 left open,
so D62 now says:
- **Function bodies:** they run only when the function is called. Their lines are listed as conditional, but they do
  not change what later lines see, and their `eval`s and `source`s are not followed. On this machine, before that
  rule, `nvm.sh` alone gave 227 "variables". Its `set -a` inside a function marked everything after it as exported;
  bash-completion's evals were listed too.
- **Shell checks:** a check of which shell runs a line is the one condition read. Without it, every line of
  `~/.bashrc` showed as read by a login `sh`, because Ubuntu's `~/.profile` loads it under `[ -n "$BASH_VERSION" ]`.
- **Exported variables:** an assignment counts as part of the environment when the name is exported in the same
  file, by an earlier file, under `set -a`, or is already in the environment Housekeeper runs in.
- **Who added a line:** a recipe's folders count whether or not its tool is installed. A leftover line of a removed
  tool still names it.
- **Session environment:** showing the running session's environment beside the files moves to 8.2, which already
  shows the session's `PATH`.

No new dependency.

## How it was verified
- **Checks:**
  - `cargo fmt --all --check`, and `rustfmt --check` on the sources' and tools' files;
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
  - `cargo test --workspace --all-features`;
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`;
  - `cargo deny check`;
  - for the desktop app's crate: `cargo clippy --all-targets -- -D warnings` and `cargo test`.
- **New tests:**
  - in the shell reader: quotes and expansions; conditions, `case` patterns, functions and `&&`; here-documents and
    comments; computed values; shell checks; zsh's `path`; secret lines; fish;
  - in the `NAME=value` reader: with and without expansion;
  - in the walker:
    - login and terminal shells through `~/.profile` → `~/.bashrc` → `~/.cargo/env`;
    - secrets absent from the JSON, and shell variables left out;
    - menu apps, with a symlink to `/etc/environment` read once;
    - who added a line: nvm's folder, rustup's `~/.cargo` while rustup is not installed, Homebrew in an `eval`, and a
      shared `~/.local/bin` named by no one;
  - in the Linux file lists: each shell's files in order, `conf.d` and `environment.d` merged by name;
  - in the CLI table: a secret hidden, and readers named once.
- **On this machine** (Ubuntu 26.04, bash; zsh and fish not installed), `housekeeper env` ran in 0.23 s.
  - It read 33 files: `/etc/profile.d`, bash-completion, `~/.profile`, `~/.bashrc`, nvm, cargo and atuin's `env`
    files, and the `environment.d` files.
  - It listed 115 settings: 72 variables, 20 `PATH` changes, 10 aliases and 13 commands.
  - Who added a line was named for pyenv, nvm, rustup, Bun and Atuin.
  - `housekeeper env JAVA_HOME` printed its one line. `env NO_SUCH_VAR` exited with 2.
  - None of the three values in `~/.secrets.env` (all secret-named) appeared anywhere in `env --json`, and none of
    their lines did.

## Known limits and follow-ups
- **The session's own environment** beside the files: 8.2.
- **zsh's system files sourcing `/etc/profile`** (Arch's `emulate sh -c 'source /etc/profile'`) are not followed.
- **The graphical session's login** on some desktops runs `~/.profile` too (GNOME through a login shell); only
  `environment.d` and `/etc/environment` are counted for menu apps, as D62 says.
- **Not read:**
  - fish's universal variables (`~/.config/fish/fish_variables`);
  - nushell, tcsh and other shells;
  - `~/.pam_environment`, which pam_env no longer reads by default.
- **A variable set under a condition** is unknown to the lines after it. nvm's `nvm.sh` sets `NVM_DIR` under a
  condition, so `~/.bashrc`'s next line that loads `$NVM_DIR/bash_completion` is listed as a computed command.
- **Not run on a real system:** fish and zsh files. Their tests use the syntax as each shell documents it.
