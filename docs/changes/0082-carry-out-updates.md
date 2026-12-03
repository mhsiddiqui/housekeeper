# 0082: Install updates

- **Date:** 2026-12-03
- **Branch / PR:** `feat/carry-out-updates`, #72
- **Plan chunks:** 7.4 (see [plan](../planning/plan.md))
- **Commits:** `895a234` (ignore `.envrc`), `0c469c4`, and the commit list

## What changed
`housekeeper update <name>…` (or `--all`) now installs updates. It plans them as `--dry-run` does (0081), asks,
checks and plans again, and then updates one source after another. System packages and snaps go through the root
helper; Flatpak, Homebrew and npm steps run as the user (D59).

- **Core:**
  - **Helper operations:** two new ones, `upgrade-packages` (tool, `package`/`version` pairs, and the removals the plan
    showed) and `upgrade-system` (tool, the removals the plan showed, and `brings`, everything a simulated plan showed
    it installing).
    - The helper checks each name (`is_package_name`, installed) and each version (new `is_version`), at most
      `MAX_UPGRADES` (5000).
    - It finds the tool's new `PackageUpgrade` (through `Platform::package_upgrade`, or `Source::package_upgrade` for
      snapd), runs `refresh` within `CHECK_TIMEOUT`, and asks `simulate` as root.
    - It refuses when the update would remove anything not in `removes`, or, with `brings`, install a package or
      version not in it. Otherwise it runs the command it builds.
  - **Timeouts:** `REQUEST_TIMEOUT` (a step plus two checks) bounds a request; `pkexec`'s wait grew to match.
  - **Housekeeper:** `Housekeeper::update(&SourcePlan, …)` carries one source's plan out as a queue job and passes the
    plan's simulation to the helper. `Housekeeper::updates_still_as_reviewed` plans the same updates again and
    compares (D37).
  - **History:** a new change `update`. `HistoryEntry::versions` records each package's version before and the one
    reviewed.
  - **Simulation data:** `UpdateSimulation`'s upgrades and installs are now `VersionChange`s (package, from, to)
    instead of display strings, so the helper can compare them; `UpdateSimulation::brings` lists them as `UpgradeTo`.
- **Package tools:** each implements `PackageUpgrade`, and its plan shows the same command the helper runs.
  - **apt:** refreshes with `apt-get update`. Simulates against the system's lists (the user's plan uses Housekeeper's
    copy). Updates with `env DEBIAN_FRONTEND=noninteractive apt-get install --only-upgrade --yes -o
    Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold <id>=<version>…`, so no debconf or
    configuration-file question can stop it.
  - **dnf:** refreshes with `dnf makecache --refresh`; simulates with `dnf upgrade --assumeno`. The parser now also
    reads dnf4's table (`Transaction Summary` without a colon, names wrapped onto their own line).
  - **pacman:** refreshes with `pacman --sync --refresh`, simulates `--sysupgrade --print` against the system's
    databases, and runs `pacman --sync --sysupgrade --noconfirm`. Together these are `pacman -Syu`; the plan's command
    no longer has `--refresh`.
  - **zypper:** refreshes with `zypper refresh` and simulates with `zypper --xmlout update|dist-upgrade --dry-run`
    (new `install_summary` reader: `to-upgrade`, `to-install` and `to-remove` packages; patterns are left out). It
    updates the whole system on Tumbleweed and Slowroll and by name elsewhere; the other kind is refused.
  - **rpm-ostree:** `rpm-ostree upgrade`, with no simulation.
  - **snap:** `snap refresh <names>`. Plan versions drop the "(revision N)" the check adds, so they are plain versions.
- **CLI:**
  - `update` gains `--yes`. Without `--dry-run` it refuses a blocked plan (exit 1), nothing to update or an unmatched
    name (exit 2), no answer, no terminal or a changed plan (exit 3); it exits 4 when a step failed.
  - `--json` prints each source's history entry.
  - `history` shows `update` with the number of packages.
- **Desktop page:** the new step kinds and the `update` change are known (`types.ts`, `changes.ts`), so updates made
  with the CLI show in History.
- **Docs:** D59 rewritten (see below), a `PackageUpgrade` row and a paragraph under "Updates" in the architecture; the
  plan (7.4 ✅), README ("Installing updates") and CHANGELOG.
- **Also:** `.envrc` is ignored (the owner's local direnv file, which sets `OMP_PROFILE`).

## Why
Plan chunk 7.4. D59 as decided in 0078 could not be followed as written, so the owner chose how to change it:

- **Removals the plan showed are allowed.** D59 refused any update whose root simulation removed a package. On this
  machine, apt's plan for all 188 updates removes `linux-modules-nvidia-595-open-7.0.0-42-generic`, which the new
  kernel's modules replace, so the whole update would always be refused. Now the helper refuses only removals the plan
  did not show; protected packages still block the plan (D32).
- **One password prompt.** Where no user can simulate (Tumbleweed's `zypper dup`, dnf4), the helper's simulation is
  checked only for removals: none were shown, so any removal is refused, while extra upgrades are allowed, as the
  plan's caution says. The alternative was a second helper call before asking, which means a second password prompt
  (the polkit policy uses `auth_admin`, which does not remember the first).
- **Whole-system updates are held to the set shown when the user saw it simulated (pacman).** A by-name update may
  bring dependencies the user did not see; by-name updates pin versions, so they cannot drift.
- **Sources run one after another**, not in parallel as different backends could, so two password prompts never ask
  at once.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check`: clean, all pass.
  For the desktop app, `cargo clippy --all-targets -- -D warnings` in `src-tauri`, `npm test` (42 tests) and
  `tsc --noEmit` passed. New tests:
  - **helper:** an update runs after a fresh look when it removes only what the plan showed, and is refused, with
    nothing run, when the plan showed no removal. A whole-system update is refused when it now brings another version,
    goes ahead when it brings fewer, and goes ahead with no `brings` (Tumbleweed). Names and versions that could be
    read as options (`--force`, `2.0 rm`, `-vim`, empty) or an empty list are refused before anything runs.
  - **carry:** an update gives the helper the packages and the plan's removals, and records `update` with each
    version in the history.
  - **apt:** the user's simulation uses Housekeeper's lists and the helper's the system's.
  - **dnf:** dnf4's table, captured as root on AlmaLinux 9 (a wrapped name and a removal added).
  - **zypper:** the dry run's summary, captured as root on Tumbleweed (descriptions cut, a removal added). The helper
    builds the same commands as the plan and refuses the other kind.
- **Root dry runs, observed in containers before writing the readers:**
  - `zypper --xmlout dist-upgrade --dry-run` and `update --dry-run glibc.x86_64` on Tumbleweed.
  - `dnf upgrade --assumeno` as root on AlmaLinux 9, and with a version that does not exist ("No match for
    argument"). In Fedora 45 the same missing version gave "Failed to resolve the transaction:".
  - `dnf makecache --refresh` exited 0 on both.
- **Real updates through the helper**, in containers as root, with the musl build of `housekeeper` and the helper
  installed at `/usr/lib/housekeeper/housekeeper-helper` (Housekeeper runs it directly when it is root, as with
  `pkexec`), `housekeeper update --all --yes`:
  - **Fedora 45 (dnf5):** 31 updates done, exit 0. `housekeeper updates` afterwards found none; `history` showed
    `update  RPM packages (31 packages)  rpm  done`, with 31 versions in its JSON.
  - **AlmaLinux 9 (dnf4):** 13 updates done, exit 0; no updates left; history recorded 13 versions.
  - **Arch:** one `pacman --sync --sysupgrade --noconfirm` after the helper's refresh; 34 packages done, exit 0; no
    updates left; history recorded 34 versions.
  - **Debian stable (apt):** 9 updates done, exit 0; no updates left; history `update  Debian packages (9 packages)
    dpkg  done` with 9 versions. (A first run under `dash` did the same update, but the script's `PIPESTATUS` broke
    before it showed the exit code; it was run again under `bash`.)
  - **openSUSE Tumbleweed:** the helper refused, installing nothing: "the update would now also remove
    libcurl-mini4-8.23.0-3.1.x86_64, which the plan did not show; check for updates again". Exit 4, 20 updates still
    listed, history `failed`.
- **This machine (Ubuntu 26.04), as the user:**
  - `housekeeper update --dry-run rsync firefox` showed the apt and snap plans (in the README).
  - `housekeeper update rsync` without a terminal said "add --yes to install 1 update without being asked. Nothing was
    changed." and exited 3.
  - Nothing was installed on this machine.

## Known limits and follow-ups
- **Tumbleweed is refused when `zypper dup` would remove anything**, which a distribution upgrade often does (a
  package replaced by another, as `libcurl-mini4` was here). That is the one-prompt choice: the plan cannot show the
  removal without root. Making such updates possible needs one of:
  - the two-prompt flow (the helper asks before the user does);
  - a way for the user to accept removals the helper reported, on a second run.

  That is for the owner to decide.
- **Not run for real:** snaps (`snap refresh` through the helper), Flatpak, Homebrew, npm and rpm-ostree updates. Their
  steps are the ones 0081 showed; Flatpak, Homebrew and npm run as the user like any `Run` step.
- **`pkexec` itself was not exercised:** the containers ran as root, where Housekeeper starts the helper directly.
- **zypper on Leap** updates by name without a pinned version, so a version newer than the one reviewed may be
  installed; only removals are checked.
- **The desktop app** shows updates made with the CLI in History; updating from the app is 7.9.
