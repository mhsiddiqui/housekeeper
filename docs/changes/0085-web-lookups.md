# 0085: Look updates up on the web: uv, pipx, cargo and script-installed tools

- **Date:** 2026-12-03
- **Branch / PR:** `feat/web-lookups`, #75
- **Plan chunks:** 7.7 (see [plan](../planning/plan.md))
- **Commits:** `55ec185`, and the commit list

## What changed
Housekeeper now looks some updates up on the web itself (D61). uv tools and pipx apps are checked on PyPI, `cargo
install` crates in crates.io's index, and four script-installed tools (rustup, Bun, Deno, Homebrew) against the version
their project publishes. Each updates with its own command, as the user.

- **Core:**
  - New `web.rs`:
    - `WebClient`, the one way Housekeeper makes a request; `Host` holds one like its `CommandRunner`.
      `Host::with_web` sets it, and `Host::local` gives the real one. Every other host is `Offline`.
    - `HttpsClient`: ureq over rustls with ring, trusting the system's certificate store (rustls-native-certs).
      HTTPS only, `User-Agent: housekeeper/<version> (+https://github.com/mhsiddiqui/housekeeper)`, a proxy from the
      environment, 30 seconds per lookup, answers up to 64 MiB. It reads the certificate store only on first use.
    - `Host::fetch(url)`:
      - Answers carrying an `ETag` are kept in `$XDG_CACHE_HOME/housekeeper/web/<sha256 of the URL>.json`, and the
        same URL is asked again with `If-None-Match`, so a `304` answer reuses the kept copy.
      - `404` and `410` mean the thing does not exist (`Fetched::Missing`).
      - A site that says its limit is used up is not asked again until the reset it gives. That is an answer with
        `x-ratelimit-remaining: 0` and `x-ratelimit-reset`, as GitHub sends, or a `429` with `retry-after`. The reset
        is kept in `web/limits/<site>`.
  - `SourceError::Web { url, reason }`.
  - `testing::FakeWeb` and `Fixture::host_with_web`: recorded answers. An unexpected lookup panics, as an unexpected
    command does in `FakeRunner`.
- **Linux, shared** (`published.rs`):
  - `pypi`: `info.version` of `https://pypi.org/pypi/<name>/json`.
  - `crates_io`: the sparse index; the newest release that is neither yanked nor a pre-release.
  - `github`: the latest release's tag without a prefix.
  - `toml_value`: a top-level key of a TOML file.
  - `Lookups`: gathers one check. A newer version is an update, a failed lookup is a warning, and only every lookup
    failing fails the check.
  - `compare_versions` moved here from the Homebrew source.
- **uv tools:** checked on PyPI.
  - Left out with a warning: tools from a Git repository, URL or folder (the receipt's `git`, `url`, `path`,
    `directory`, `editable`, or `name @ …`), and tools pinned with `==`.
  - Plan: `uv tool upgrade <tools>`, with a caution naming the requirement uv keeps to.
- **pipx apps:** checked on PyPI.
  - Left out with a warning: apps installed from a URL or folder, as editable, from another index (`pip_args`), or
    `pinned` by `pipx pin`.
  - Plan: `pipx upgrade <venv>`.
- **cargo:** crates from crates.io checked in its index; crates from Git, a folder or another registry are left out
  with a warning.
  - Plan: `cargo install --root <cargo home> <crate>` with the features, `--all-features`, `--no-default-features`
    and profile that `.crates2.json` recorded, by the cargo in the cargo home.
  - Caution: cargo builds from source.
  - Blocked for a cargo home outside the home folder (D25).
- **Recipes:** a new `[update]` section:
  - `version`, a program in the install that prints its version: the first word starting with a digit, after an
    optional `v`.
  - `published`: `{ github = "owner/name", tag_prefix }` (default `v`), or `{ toml = "https://…", key }`.
  - `updater`: the tool's own updater, run as the user.
  - The manual source's new `Updater` uses them.
  - The uninstaller and both new programs share one `Program` type.
  - Recipes given an `[update]`:

    | Recipe | `version` | Published at | `updater` |
    |---|---|---|---|
    | rustup | `rustup --version` | `release-stable.toml` (`version`) | `rustup update` |
    | Bun | `bun --version` | `oven-sh/bun`, tags `bun-v…` | `bun upgrade` |
    | Deno | `deno --version` | `denoland/deno` | `deno upgrade` |
    | Homebrew | `brew --version` | `Homebrew/brew`, plain tags | `brew update` |
- **None of these sources is in `update --all`;** they update when named.
- **Build:**
  - `scripts/package.sh` builds ring's C with `musl-gcc` (`CC_<target>`, overridable), and the packages workflow
    installs `musl-tools`.
  - The AUR package's PKGBUILD sets `options=('!lto')`: makepkg's `-flto=auto` makes ring's C into GCC LTO objects,
    which the release link of the Rust binaries cannot use.
- **Dependencies:** `ureq` 3.5 (without default features: no gzip, no Mozilla roots), `rustls` 0.23 (ring, no
  aws-lc), `rustls-native-certs` 0.8. `deny.toml` allows ISC (`ring`, `rustls-webpki`, `untrusted`), which is
  GPL-compatible.
- **Docs:**
  - Plan: 7.7 ✅; its downloaded-apps checks are now 7.8; updating downloaded apps moved to 7.9 and the desktop app
    to 7.10. Records 0082–0084 call the desktop app chunk 7.9.
  - D61 gains what 7.7 decided; `WebClient` row and a paragraph under "Updates" in the architecture.
  - README "What can be updated?" and "Installing updates", the build prerequisites in README, CONTRIBUTING and
    AGENTS.md, and the CHANGELOG.

## Why
Plan chunk 7.7, following D61: uv, pipx and cargo cannot say what is newer, and a tool installed by a script has no
package manager to ask.

Decisions taken while building it, the first three chosen by the owner:

- **The chunk is split.** Update checks for apps from downloaded files (AppImage update information, GitHub releases,
  a source the user sets) are the new 7.8, so this pull request stays reviewable.
- **The system's certificate store** is trusted rather than Mozilla's roots compiled in, so certificates an
  administrator adds (a company proxy) work.
- **The Tumbleweed question from 7.4** (a `zypper dup` that removes a package is refused) waits until the desktop
  Updates view.
- **The client lives in core**, so every front end and source gets the same cache and limits, and core still builds
  everywhere (ureq and rustls do).
- **What the tool would not do is not reported.** A tool's own upgrade keeps a pin, so a pinned package is a warning
  instead of an update `update` could not install. pipx does not keep `name==version` (it upgraded `pycowsay==0.0.0.1`
  to 0.0.0.2 in a container), so only `pipx pin` counts as pinned there; the first build treated `==` as a pin and
  was corrected.
- **cargo rebuilds with the recorded features**, since `cargo install <crate>` alone would drop them.
- **rustup's own version is compared**, from the file `rustup self update` reads. Toolchain updates are what
  `rustup update` also installs; comparing them is left out.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check` (both
  workspaces): clean, all pass. The desktop crate's `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`
  pass. New tests:
  - **core:** an answer kept with its `ETag` is asked for with `If-None-Match` and reused on `304`; `404` is missing;
    `http://` is refused; a used-up limit stops lookups to that site until the reset, which the error names.
  - **published:** crates.io's index skips yanked releases and pre-releases (as `index.crates.io/2/sd` answered),
    with the index paths for 2, 3 and longer names; PyPI by normalised name, and a missing project; a GitHub tag
    prefix; a TOML key. A newer version is an update, an equal or older one is not, one failed lookup is a warning,
    all failing is an error.
  - **uv:** a tool from Git is a warning; a tool with `>=0.6` is checked and its plan carries the caution.
  - **pipx:** a folder install is a warning, `pinned` is a warning, an install as `name==version` is checked; the plan
    is `pipx upgrade <venv>`.
  - **cargo:** Git and folder crates are warnings; the plan rebuilds with the recorded features.
  - **manual:** rustup 1.28.2 against `release-stable.toml` is an update planned as `rustup update`; Bun at the
    published version is not.
- **The static build:** `cargo build --release --target x86_64-unknown-linux-musl` fails without a musl C compiler
  (`failed to find tool "x86_64-linux-musl-gcc"`). With `CC_x86_64_unknown_linux_musl=musl-gcc`, in a `rust:latest`
  container with `musl-tools`, it built a `static-pie linked` binary.
- **The AUR package:**
  - On this pull request, CI's `packages / test (aur, x86_64)` failed and every other job passed. The log was not
    readable without signing in to GitHub.
  - Reproduced in an `archlinux:latest` container with makepkg's flags: with `LTOFLAGS` (`-flto=auto`) in `CFLAGS`,
    `cargo build --release -p housekeeper-cli` failed (`linking with x86_64-linux-gnu-gcc failed`), and
    `cargo test -p housekeeper-core` passed. Without them, the build passed.
  - With `options=('!lto')`, `scripts/test-aur.sh` ended "OK: the AUR package builds, installs and removes on Arch
    Linux".
- **This machine (Ubuntu 26.04), as the user, `housekeeper updates`:** after the debug build, about 16 seconds in
  all. It found:
  - cargo-deny 0.21.0 → 0.22.3 and rmux 0.8.0 → 0.11.0 (cargo);
  - graphifyy 0.9.100 → 0.9.125 (uv);
  - Bun 1.4.4 → 1.4.5 and rustup 1.28.2 → 1.29.3 (manual).

  Six answers were kept in `~/.cache/housekeeper/web`. `update --dry-run rustup cargo-deny graphifyy` showed the three
  plans. Nothing was updated here.
- **Ubuntu 24.04 container, as a user, with the musl build:**
  - **Installed old versions:**
    - uv: ruff 0.5.0, with `==0.5.0` taken out of its receipt as if it had been the newest; httpie `==3.2.3`.
    - pipx 1.19.2 (installed with uv): pycowsay 0.0.0.1, and a second venv `pycowsay@pinned` pinned with `pipx pin`.
    - Bun 1.4.0, Deno 2.9.0, rustup 1.28.2 with no toolchain.
    - cargo: a `.crates2.json` entry for sd 0.7.6 with a feature.
  - **What the tools do with a pinned version:** `uv tool upgrade httpie` kept 3.2.3 ("pinned … installed with an exact
    version pin"). In the first run, Ubuntu 24.04's own pipx upgraded a venv installed as `pycowsay==0.0.0.1` to
    0.0.0.2, which showed that pipx does not keep `==`.
  - **`housekeeper updates`:**
    - It found sd 0.7.6 → 1.0.0, pycowsay 0.0.0.1 → 0.0.0.2, ruff 0.5.0 → 0.17.6, Bun 1.4.0 → 1.4.5,
      Deno 2.9.0 → 2.9.8 and rustup 1.28.2 → 1.29.3.
    - It warned that the pinned pipx venv and httpie (`==3.2.3`) are not checked.
  - **`housekeeper update --yes pycowsay ruff bun deno rustup`:** exit 0. It ran, as the user, `pipx upgrade pycowsay`,
    `uv tool upgrade ruff`, `bun upgrade`, `deno upgrade` and `rustup update`, each `done`.
    - Afterwards: ruff 0.17.6, pycowsay 0.0.0.2 (the pinned venv still 0.0.0.1), Bun 1.4.5, Deno 2.9.8, rustup 1.29.3.
    - `housekeeper history` listed three `update` entries, one per source.
    - A new check listed only sd, and the web cache held 7 answers.
  - **The run before it**, with an earlier build, also showed `update --yes` exiting 2 and changing nothing when names
    without an update (pycowsay, then treated as pinned, and Deno, whose installer had failed) were among those asked,
    as `update` does for any source.

## Known limits and follow-ups
- **Another index is not asked:** a uv or pipx index set in uv's or pip's configuration (not in the install's own
  record) is not seen, and such packages are looked up on PyPI.
- **Versions are compared as dotted numbers**, not by PEP 440 or semver rules, so a local version (`1.0+local`) or an
  unusual scheme may compare wrongly.
- **Not run for real:** `cargo install` (the container had no toolchain to build with) and Homebrew's `brew update`.
- **Downloaded apps' checks** are 7.8.
