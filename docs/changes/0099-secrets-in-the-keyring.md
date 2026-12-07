# 0099: Keep secrets in the system keyring, never in a file (`env set`, `env fix`)

- **Date:** 2026-12-07
- **Branch / PR:** `feat/env-secrets`, #89
- **Plan chunks:** 8.7 (see [plan](../planning/plan.md)), which ends Phase 8
- **Commits:** `048d748`, `6838402` (the package test's secret check, which first assumed `secret-tool` was
  installed), and the commit lists

## What changed
- **Setting a secret** (a variable whose name ends in `_KEY` or holds `TOKEN`, `SECRET` or `PASSWORD`) no longer
  blocks. The plan:
  1. Gives the value to the system keyring on standard input, as its first step (`Action::StoreSecret`).
  2. Takes out the user's lines that set it. A line Housekeeper may not change stays, with a caution.
  3. Writes Housekeeper's entry (`Entry::Secret`), which reads the value back as each shell starts:
     - `env.sh`: `NAME="$(secret-tool lookup application housekeeper variable NAME 2>/dev/null)" && export NAME || unset NAME`
     - fish: `set -gx NAME (…); or set -e NAME`

  A shell where the keyring is locked or out of reach gets no variable, not an empty one. `--for menu` is refused,
  since `environment.d` cannot run a command; `--for everywhere` says the menu apps do not get it.
- **The value is never written down:**
  - It is a `SecretValue`, which is not serialized and which `Debug` does not show. The plan shown, `--json`, the
    desktop page and `history.jsonl` name only the variable.
  - `EnvReview` serializes a secret's `set-variable` with `secret: true` in place of the value.
  - A line that sets a secret is shown without its value (`export GITHUB_TOKEN=…`). `EditLine` gained `sha256`, which
    the step checks instead of the line's text.
- **New suggested fix, `plain-secret`** (`Finding::PlainSecret`, `EnvChange::MoveToKeyring`):
  - It is offered for a secret that a line of the user's writes in plain text. A computed value such as
    `$(pass show …)` is not offered.
  - It keeps the value the lines give in the keyring and takes the lines out.
  - It is blocked when a line cannot be taken out, when lines give different values, or when a value names other
    variables.
- **Unsetting a secret** takes its line out and leaves the value in the keyring, so undo gives it back.
- **Cautions:** "undo puts the files back; the keyring keeps the value" appears only when the plan also changes files.
  The plan's note that each step keeps a copy of its file now shows only when a step changes one, in the CLI and the
  desktop.
- **Platform:**
  - `Platform::keyring` returns the new `Keyring` trait: `missing`, `store`, `lookup`.
  - On Linux, `SecretTool` uses libsecret's `secret-tool`. When it is not installed, plans say so and name Debian's
    and Ubuntu's `libsecret-tools`.
- **CLI:**
  - `housekeeper env set NAME` without a value reads it from standard input. On a terminal it asks, and does not echo
    a secret.
  - `env fix` describes the new finding, and step text names the keyring step.
- **Desktop:**
  - The variable form uses a password field for a secret and explains where the value goes, instead of offering who
    gets it.
  - Step and finding texts are added.
  - `isSecret` is now case-sensitive, as core's is.
- **Tests:** the fake runner can answer a command by what it reads on standard input (`command < input`), and the
  stub platform has a keyring.
- **Package test:** `scripts/test-package.sh` checks on every distribution that a plain-text secret is suggested, and
  that its value appears nowhere in the list, the plan, its JSON or `env --json`.
- **Dependencies:**
  - `rustix` (`termios`, already in the tree through `tempfile`) is now a direct dependency of the CLI, on Unix only,
    to turn terminal echo off while a secret is typed.
  - `serde_json` goes from 1.0.154 to 1.0.157 in both lock files, for RUSTSEC-2026-0649 and RUSTSEC-2026-0650, which
    `cargo deny` now reports.

## Why
Plan chunk 8.7 (D65): tokens and keys end up in plain-text startup files, where any program that reads them, and
every copy, has them. D65 is rewritten as built.

## How it was verified
- Workspace: `cargo fmt --all --check`, the `rustfmt --check` of sources and tools, `cargo clippy --workspace
  --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features` (384 passed, 0 failed),
  `cargo doc` with `-D warnings`, `cargo deny check` (after the `serde_json` update).
- New core tests:
  - **Setting a secret:** the value is kept first; the user's line comes out by checksum; `env.sh` gets the lookup;
    the menu file is untouched. The review's JSON and the history hold no value. The variable then reads as a secret
    from `env.sh`. Unsetting cautions about the keyring, and `--for menu` is refused.
  - **Moving a plain secret:** the value the line gives is kept. A computed line, a name that is not a secret, and
    two lines with different values are refused. A line edited after the review stays, its checksum not matching.
  - **The plain-secret finding:** it skips a computed value, and its JSON holds no value.
- Desktop: `npx tsc --noEmit`, `npm test` (60 passed), `npm audit --omit=dev`; `src-tauri` fmt, clippy, tests and
  `cargo deny`.
- **A real keyring in a container** (`rust:latest` with `libsecret-tools`, `gnome-keyring`, `dbus`, `zsh` and `fish`,
  a test user, `gnome-keyring-daemon --unlock` under `dbus-run-session`), with the CLI built there:
  - `env fix` listed `plain-secret:variable:HK_TOKEN` for `export HK_TOKEN=plain-old` in `.bashrc`.
  - Its plan showed `- export HK_TOKEN=…`. Carried out, it took the line out, wrote `env.sh` and fish's file, and
    `secret-tool lookup` gave `plain-old`.
  - bash, zsh and fish each printed `plain-old`.
  - `printf 'new-value\n' | housekeeper env set HK_TOKEN --yes` stored the new value, and bash and fish printed
    `new-value`.
  - Without the session bus, bash, zsh and fish had no `HK_TOKEN` at all.
  - `history.jsonl` held neither value; the backups were mode 600.
  - `env HK_TOKEN` showed it hidden for bash, zsh and fish.
  - `env unset --dry-run` cautioned that the keyring keeps the value.
  - `undo` put `.bashrc` back and removed `env.sh`.
- **The release desktop build on this Ubuntu 26.04 machine**, under Xvfb with a throwaway home whose `.bashrc` set
  `GITHUB_TOKEN` in plain text. `secret-tool` is not installed here, so a stand-in script on the app's `PATH` saved
  what `store` read on its standard input to a file.
  - The view suggested moving `GITHUB_TOKEN` into the keyring. Its review showed `- export GITHUB_TOKEN=…`, the lookup
    line for `env.sh` and the `secret-tool store` step.
  - Carried out, the stand-in got `ghp_plain_value`, the line left `.bashrc` and the suggestion went away.
  - "Set a variable…" with `GITHUB_TOKEN` showed a password field and the keyring note instead of who gets it. Its
    review had only the keyring step, without the note about copies. The stand-in then held the typed value.
  - `history.jsonl` held no value. History offered Undo on the move and not on the keyring-only change.

## Known limits and follow-ups
- A shell started where the keyring is locked or not on the session bus (often an SSH login) does not get the
  variable.
- A secret whose line takes its value from other variables (`TOKEN="$PREFIX-x"`) cannot be moved; the fix says so.
- Ctrl+C while the CLI asks for a hidden value is not caught, so the terminal's echo would stay off until `stty echo`
  (not tried).
