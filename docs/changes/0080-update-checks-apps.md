# 0080: Check Flatpak, Snap, Homebrew and npm for updates

- **Date:** 2026-12-02
- **Branch / PR:** `feat/update-checks-apps`, #70
- **Plan chunks:** 7.2 (see [plan](../planning/plan.md))
- **Commits:** `ba8d241`, the commit list (`c661f93`), and `b9c957d` (the yanked crate)

## What changed
`housekeeper updates` also lists what Flatpak, Snap, Homebrew and npm could update. As with 7.1 ([0079](0079-update-checks.md)),
everything is asked as the user and nothing is installed (D57). Each source's file in `crates/platform/linux/src/sources/`
gains `Source::updater()` and an `impl Updater`:

- **Flatpak:** `flatpak remote-ls <installation> --updates --columns=ref,version,origin,commit` for each installation that
  holds something (`--user`, `--system`, `--installation=<name>`), matched to the installed ref by
  `<installation>/<ref>`.
  - A ref whose catalog data names no version shows its new commit (`commit 5aa20f21ab8b`).
  - flatpak fails the whole installation when one of its remotes cannot be reached. The check then asks again with
    `--cached` and warns; the result is then of unknown age. An installation that cannot answer even from its cache is
    a warning.
  - `installation_flag` is now shared by the remover and the check.
- **Snap:** snapd's `/v2/find?select=refresh`, which asks the store about the channel each snap tracks (what
  `snap refresh --list` asks). A new revision that keeps its version string shows as `<version> (revision N)`. The
  request may take up to `CHECK_TIMEOUT`; `get_within` sets that time limit, and `get` keeps its 30 seconds.
- **Homebrew:** `env HOMEBREW_NO_AUTO_UPDATE=1 <prefix>/bin/brew outdated --json=v2` for each prefix. Formulae of other
  taps come back as `user/tap/name` and are matched by their last part. The check is dated by Homebrew's cached
  `api/formula.jws.json` (and `cask.jws.json`) in `$HOMEBREW_CACHE` or `~/.cache/Homebrew`, because `brew outdated`
  does not fetch newer data when a copy exists. `prefix_of` is now shared by the remover and the check.
- **npm:** `<prefix>/bin/npm outdated --global --json --prefix <prefix>` for each Node installation that holds global
  packages, with that installation's own npm, or the `npm` on the `PATH` when it has none.
  - npm exits 1 when something is outdated, so exit 1 with a JSON object is an answer. `{"error": {"summary": …}}` is a
    failure.
  - Packages without a registry version (`"latest": "linked"`) are left out.
- **One part failing:** for Flatpak, Homebrew and npm, an installation or prefix that cannot answer is a warning naming
  it, and the others still count. Only when every one fails does the source's check fail.
- **Core:** `SourceError::reason()`, what a failed command said without its command line. dnf's own copy of it is gone,
  and the new warnings use it.
- **Docs:** D57 and the `Updater` row name the new sources and their fallbacks; the plan, the README ("What can be
  updated?") and the CHANGELOG are updated too.
- **Desktop lock file:** `pin-project-lite` 0.2.18 → 0.2.19. 0.2.18 (like 0.2.16 and 0.2.17) was yanked from crates.io
  during the day, which failed the `dependencies` job (cargo-deny's `yanked = "deny"`) on this pull request and on
  `main` after #69.

## Why
Plan chunk 7.2: a check that covers only the distribution's packages misses the apps most desktops get from Flatpak or
Snap, and the developer tools from Homebrew and npm.

Found while building it:

- npm 10 exits 1 when it lists outdated packages (`npm outdated -g --prefix /tmp/np --json` with cowsay 1.5.0
  installed). Exit 1 alone cannot mean failure.
- A flatpak remote that cannot be reached fails `remote-ls` for the whole installation, as seen on this machine when
  Flathub timed out. That is why the check falls back to `--cached` per installation.
- Homebrew 4.6 `brew outdated --json=v2` with nothing outdated printed `{"formulae": [], "casks": []}` and exited 0. It
  also did so with no cached formula data and the API unreachable, which would be a false "no updates". The data's age
  is therefore shown, and with no cached data it is unknown. Homebrew's `cmd/outdated.rb` sets a failure only when
  formulae are named.
- The first version dated the Flatpak and npm checks from when the check started. On this machine apt took three
  minutes first, so freshly fetched data showed as "3 minutes ago". The time is now taken after the source has
  answered.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo test --workspace --all-features`:
  clean, all pass. New tests:
  - Flatpak: three installations from the scan's real listing. The system installation gives updates, including a
    runtime known only by its commit. The user installation falls back to its cache (warning, unknown age). A custom
    installation that cannot answer at all becomes a warning.
  - Snap: the store's candidates are matched to installed snaps, a revision with the same version is marked, and
    snapd's 500 "cannot list updates" fails the check with its reason.
  - Homebrew: formulae, a formula of another tap by full name, and a cask; the check is dated by the cached formula
    data.
  - npm: two nvm installations, one with its own npm and outdated packages (a linked one left out), one whose npm
    answers with an error, which becomes a warning naming it.
- **This machine (Ubuntu 26.04), as the user, with a slow network:** `housekeeper updates` reported:
  - Debian packages: 169 updates.
  - npm: 1 update (`@anthropic-ai/claude-code` 2.1.266 → 2.1.334). One Node installation's npm timed out reaching the
    registry and was named in a warning.
  - Flatpak: 0 updates.
  - Snap failed with snapd's reason (the store's DNS lookup timed out); the other sources still showed.
- **Flatpak against a local repository**, built with `flatpak build-export` (a runtime and an app, the app exported
  again with a new commit) in a separate `HOME`, run through `housekeeper updates`:
  - `org.test.App` showed as `commit 5aa20f21ab8b` from `testrepo`.
  - The system installation's Flathub summary timed out, and the check fell back to flatpak's cache with the warning
    "could not fetch the remotes of the system installation (While fetching https://dl.flathub.org/repo/summaries/….gz:
    [28] Timeout was reached); compared against flatpak's cached copy".
  - The data was reported as "of unknown age".
- **Snap's answer shape:** `/v2/find?select=refresh` answered on this machine earlier in the day, with firefox
  161.0-1 and six other snaps, and the test uses that shape.
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`: clean.
- **The yanked crate:** CI's `dependencies` job failed on this pull request twice and on `main`'s last push; the job's
  log was not readable without signing in. Local `cargo deny check` (0.21.0 and 0.22.2) passed, presumably against a
  stale copy of the crates.io index. Asking the sparse index (`index.crates.io`) for registry crates of the desktop's
  lock file found `pin-project-lite 0.2.18` yanked. After the update, of the 430 registry crates in both lock files 428
  answered "not yanked", one gave no answer the script could match, and tauri 2.13.0, which timed out, was asked again
  and is not yanked.

## Known limits and follow-ups
- **Homebrew:** never run against a real outdated formula. Installing one in the `homebrew/brew` container failed
  because the network was too slow to fetch formula data. The test's entries follow Homebrew's `cmd/outdated.rb`; only
  the empty answer was observed.
- **Snap:** no age beyond "just now", and no security marks (the store has none). Held snaps are whatever snapd
  leaves out; holds come in 7.5.
- **npm:**
  - The npm of an installation is a Node script, so it runs with the `node` first on the `PATH`, which may be another
    version. npm works across versions.
  - Packages from another registry are checked against whichever registry npm is configured to use.
- **Flatpak:** versions come from the remote's catalog data; refs without any show their commit.
- **Still to come:** uv, pipx and cargo (7.7), whose tools have no machine-readable answer.
