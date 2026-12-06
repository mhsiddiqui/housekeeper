# 0094: Work out each shell's PATH beside the session's (`housekeeper path`, `which`)

- **Date:** 2026-12-06
- **Branch / PR:** `feat/path-which`, #84
- **Plan chunks:** 8.2 (see [plan](../planning/plan.md))
- **Commits:** `dab9f14`, and the commit list

## What changed
- **Core, `environment::path`** (new):
  - **`ShellPath`:** each reader's `PATH`, worked out while the reader walks its files (`Environment::paths`). It is a
    list of `PathFolder`s; each has the line that put it there, whether that line is conditional, whether the folder
    exists, and `same_as`, the earlier folder it repeats, compared by real path.
  - **`Uncertain` lines** (`Uncertainty::Computed`, `Function`, `Command`) are listed rather than applied. Two
    commands on one line are listed once.
  - **Starting points:** a login shell and the menu apps start from `Platform::login_path`. A terminal's shell starts
    from the menu apps' result.
  - **`Session`** (`Environment::session`): Housekeeper's own variables and `PATH`, and the menu apps' from
    `Platform::menu_environment`. Each variable is marked `from_files` when a setting sets it, each folder when a
    worked-out `PATH` has it. Secret-looking values are dropped (D65).
  - **`Housekeeper::which`:** the aliases of a name, plus `who`'s answer for it (`Which`). Both come from one read of
    the sources (`who_reading`, `environment_from`).
- **Core traits:**
  - `Platform::login_path` and `Platform::menu_environment`.
  - `Host::vars`.
- **Linux:**
  - `login_path`: `ENV_PATH` in `/etc/login.defs` (with or without `PATH=`), else `/usr/local/bin:/usr/bin:/bin`.
  - `menu_environment`: `systemctl --user show-environment`, with `$'…'` values unescaped. It is asked only when
    `XDG_RUNTIME_DIR` is set, so containers and logins without a user session skip it.
- **Shell reader:** `case WORD in pattern) command` reads a first item written on the same line.
- **CLI:**
  - `housekeeper path [--shell bash-login|bash|zsh-login|zsh|sh|fish|menu] [--json]` prints two tables:
    - the running `PATH`, each folder with the line that adds it, notes (`no such folder`, `same folder as #N: never
      used`, `added by no line read`, `conditional`) and who added it;
    - the shell's worked-out `PATH`, with `not in this session` for folders the session lacks, followed by the lines
      that may change it.
  - `housekeeper which <command> [--json]`: `Alias:` lines, then `who`'s output. Exits with 2 when neither an alias
    nor a program has the name.
  - `housekeeper env NAME`: adds the value in this session and for the menu apps.
  - `housekeeper env`: ends with the variables the session and the menu apps have that no file read sets.
- **Packages test** (`scripts/test-package.sh`): `housekeeper path --shell sh --json` must work out a login sh's
  `PATH`, and `housekeeper which sh` must name who installed `sh`.
- **Docs:**
  - [Architecture](../architecture/README.md): the `Platform` row, the Environment section, D62 and D64 (below).
  - [Plan](../planning/plan.md): 8.2 ✅.
  - [README](../../README.md): usage, sections, privacy list, roadmap.
  - [CHANGELOG](../../CHANGELOG.md): the **Unreleased** entries.

## Why
Plan chunk 8.2, and the part of D62 that [0093](0093-read-environment.md) moved here: the running session beside the
files. Building it settled what D64 left open, now written into D64:
- **Where a terminal's shell starts.** D64 said every shell starts from "what the system gives a login". A terminal
  is started by the graphical session, so its shell starts from what the menu apps get; only logins (and the menu
  apps) start from `login`'s `PATH` and read `/etc/environment`. On this machine, GNOME's session has
  `~/.atuin/bin`, `~/.local/bin` and `~/.cargo/bin` before `/etc/environment`'s folders, which only `~/.profile` adds.
  That is why the session's own `PATH` is shown beside the worked-out one.
- **Lines that leave the `PATH` partial.** D64 named computed and conditional changes. Conditional changes are applied
  and marked. Computed ones are listed instead, and so are `PATH` changes in functions and commands such as `eval`:
  `eval "$(pyenv init -)"` is what puts pyenv's shims first.
- **Repeated folders** name the folder they repeat and are compared by real path. On merged-`/usr` systems `/bin`
  repeats `/usr/bin`, which a comparison by text would miss.
- **Asking the session manager** only with a user session: in a container `systemctl --user` fails, which would be a
  warning on every run.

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
  - **Each reader's `PATH`:**
    - a login bash through `/etc/environment`, `~/.profile` and `~/.cargo/env`, with a conditional folder and missing
      folders;
    - a terminal bash starting from the menu apps' result, with a repeated `/usr/bin` naming the first and an `eval`
      and a function listed;
  - **`which`:** the alias, and the program with its package, and nothing for an unknown name;
  - **the session:** folders marked against the files and repeats, secret values dropped (here and for the menu);
  - **Linux:**
    - `ENV_PATH` read from `login.defs`, or `login`'s own when it has none;
    - `systemctl --user show-environment` parsed and unescaped;
    - not asked without a user session.
- **On this machine** (Ubuntu 26.04, GNOME):
  - **`housekeeper path`:**
    - It listed the terminal's 31 folders, naming the line for each one a file adds: `~/.bashrc`, `~/.atuin/bin/env`,
      `~/.cargo/env`, `/etc/environment`. `~/.local/bin` came five times, each repeat naming #5; `/sbin` and `/bin`
      were the same folders as `/usr/sbin` and `/usr/bin`.
    - Folders added by no line read were pyenv's shims, zerobrew's two, nvm's node and Ghostty's snap folder.
    - The worked-out terminal `PATH` listed 12 lines that may change it, among them the `eval`s of pyenv, atuin and
      direnv, and nvm's functions.
  - **`housekeeper path --shell menu`:** compared the 14 folders `systemctl --user show-environment` gave with the menu
    apps' files.
  - **`housekeeper which`:**
    - `which ls` named the alias in `~/.bashrc:78` and `coreutils-from-uutils`;
    - `which node` named nvm;
    - `which nope-x` exited with 2.
  - **`housekeeper env`:**
    - `env JAVA_HOME` showed `This session: JAVA_HOME=/mnt/data/jdk` and `Menu apps now: not set`;
    - `env DISPLAY` showed both values and exited with 2.
- **In containers** (`fedora:latest`, `archlinux:latest`, `opensuse/tumbleweed:latest`, `debian:stable`), the debug
  binary ran:
  - `which sh` named bash (Fedora, Arch), bash-sh (Tumbleweed) and dash (Debian);
  - `path --shell sh --json` and `env --json` found the login sh and `/etc/profile`.

## Known limits and follow-ups
- **Only shell checks are evaluated.** A `PATH` worked out through a condition the files test (`[ -d "$HOME/bin" ]`) is
  shown with the folder marked conditional, whether or not the condition holds.
- **A conditional line that replaces `PATH`** drops the earlier folders from the worked-out result, as if it ran.
- **The session's `SET IN`** for a repeated folder names the first line that adds that folder, not the one that added
  the repeat.
- **`which` looks only in Housekeeper's own `PATH`.** It does not look in each shell's worked-out one, and it does not
  look at shell functions or builtins.
- **Suggested fixes for these findings:** 8.5.
