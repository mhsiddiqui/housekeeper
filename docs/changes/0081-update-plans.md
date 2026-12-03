# 0081: Plan updates without making them

- **Date:** 2026-12-02
- **Branch / PR:** `feat/update-plans`, #N
- **Plan chunks:** 7.3 (see [plan](../planning/plan.md))
- **Commits:** filled in after the pull request is opened

## What changed
`housekeeper update --dry-run <name>…` (or `--all`) checks for updates again, then shows, for each source, how the
chosen updates would be installed and what the package manager says that takes (D58). Nothing is installed: the new
steps are planned only, and installing them comes in 7.4.

- **Core:**
  - `Updater::plan(host, installed, updates)` returns an `UpdatePlan` (new `update_plan.rs`): the updates, the steps,
    blockers, cautions, `restart`, and `simulation`, an `UpdateSimulation` (what the package manager would upgrade,
    install and remove, and what it refuses).
  - `UpdatePlan::simulated` takes the result of asking the package manager. When it cannot be asked, that becomes a
    caution and the plan goes on without it.
  - `Updater::in_update_all()` says whether `--all` takes the source's updates (D58: the sources whose tools have
    holds, D60).
  - `Housekeeper::plan_updates(&UpdateChoice)` checks, picks the updates (`All`, or `Only` by `source:id`, id or name
    ignoring case), plans each source, and blocks a plan whose simulation is refused or removes a protected package
    (D32). It returns an `UpdateReview`: the check, each source's plan, the names that matched no update, and warnings.
  - Two new actions for the root helper: `UpgradePackages` (the tool, each package with the version reviewed, and the
    command) and `UpgradeSystem` (the tool and the command). Until 7.4 adds the helper's operations, `carry` reports
    them failed with "this version of Housekeeper plans updates but does not carry them out".
- **Package tools** (`crates/platform/linux/src/tools/`):
  - **apt:** `apt-get install --only-upgrade --yes <name>=<version>…`. It is simulated as the user with
    `apt-get --simulate install --only-upgrade …`, against Housekeeper's own lists when the check fetched them.
    `Inst` lines are upgrades (with the installed version in brackets) or installs; `Remv` lines are removals. Exit 100
    with `E:` lines is a refusal.
  - **dnf:** `dnf upgrade --assumeyes <name>-<evr>.<arch>…`. It is simulated with `dnf upgrade --assumeno` on the same
    packages: dnf5 resolves the transaction as the user and prints its table, which `transaction()` reads (Upgrading,
    Installing, Removing, and "Failed to resolve the transaction" as a refusal). dnf4 answers only root ("superuser
    privileges"), and the plan says so.
  - **pacman:** the whole system (`pacman --sync --refresh --sysupgrade --noconfirm`), with a caution saying why. It is
    simulated as the user with `pacman --sync --sysupgrade --print --print-format "%n %v"` against the check's copy of
    the sync databases. Only `:: ` lines (unsatisfied dependencies, conflicts) count as a refusal; an `error:` alone
    means pacman could not be asked.
  - **zypper:** Tumbleweed and Slowroll (`ID` in `os-release`) update as a whole (`zypper --non-interactive
    dist-upgrade`); other systems by name (`zypper --non-interactive update <name>.<arch>…`). Both carry a caution that
    zypper answers only root.
  - **rpm-ostree:** `rpm-ostree upgrade`, after a restart, with a caution that the whole image is updated.
  - `rpm_upgrade_to` in `tools/mod.rs` names an RPM update as `name.arch` for dnf and zypper.
- **Sources** (`crates/platform/linux/src/sources/`):
  - **Flatpak:** one `flatpak update --noninteractive <installation> <refs>` per installation, as the user.
  - **Snap:** `snap refresh <names>` through the root helper.
  - **Homebrew:** one `<prefix>/bin/brew upgrade [--cask] <names>` per prefix, formulae and casks apart, as the user.
  - **npm:** one `<prefix's npm> install --global --prefix <prefix> <name>@<version>…` per Node installation, as the
    user. A package installed for every user (a prefix only root may change) blocks the plan. npm is not in `--all`.
- **CLI:**
  - New `housekeeper update [<id or name>…] [--all] --dry-run [--json]`.
  - Text output: each source's updates, steps, what the package manager says, notes and blocks, then "Nothing was
    changed: this is a dry run." The check's warnings go to stderr, as with `housekeeper updates`.
  - Exit 0 when every plan could go ahead, 1 when one is blocked, 2 when there is nothing to update or a name has no
    update, 3 without `--dry-run`.
- **Docs:**
  - D58 now says that the simulation is part of the plan, that dnf5 simulates as the user, how npm is blocked, and
    `in_update_all`.
  - Architecture: the `Updater` row and a paragraph under "Updates".
  - Plan: 7.3 ✅. Recipe updaters (`rustup update`) moved to 7.7.
  - README ("How would they be installed?") and CHANGELOG.

## Why
Plan chunk 7.3. A reviewed plan has to exist before 7.4 can carry one out, and the plan should say before anything
runs what the package manager would add or take away (D31, D58).

Decisions and findings while building it:

- **The simulation is asked inside `Updater::plan`, not through a separate trait.** Only the tool knows how to ask (and
  against which copy of the repository data), and a failure to ask is a caution in the plan, not a failed plan.
- **dnf5 simulates as the user.** In a Fedora 45 container, as a `useradd` user, `dnf upgrade --assumeno
  curl-8.21.0-9.fc45.x86_64 …` printed the full transaction table (with "replacing" lines and weak dependencies) and
  "Operation aborted by the user". D58 had listed only apt and pacman.
- **apt prints the CPU architecture in brackets too** (`Inst linux-image-… (… Debian:13.8/stable [amd64])`). The first
  version read that as the installed version and showed new packages as upgrades. On this machine that turned 10 new
  kernel packages into "updates 198 packages". The installed version is now read only from the brackets right after
  the name.
- **Recipe updaters moved to 7.7.** A plan starts from a check, and tools installed by a script have no check before
  7.7's lookups. Planning `rustup update` without knowing whether there is anything to update would be a step without a
  reason.
- **pacman's error alone is no refusal.** In the first Arch container run, the simulation said "error: failed to
  prepare transaction (could not find database)" and the plan was blocked. That is pacman not being asked, not pacman
  refusing the update. Only `:: ` detail lines now count as a refusal, and the rest becomes a caution.
- **`update --dry-run` hid the check's warnings.** It printed only failed sources, so the first Arch run gave no hint
  whether the fetch had worked. It now prints each source's warnings as `housekeeper updates` does.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`, `cargo deny check`, and the desktop
  crate's clippy: clean, all pass. New tests:
  - core: `--all` takes only the sources in "update all" while named items match any source; a refused simulation, or
    one that removes a protected package, blocks the plan.
  - apt: the plan's command at the checked versions; upgrades, a new package and a removal read from `Inst`/`Remv`
    lines; apt's "Version … was not found" as a refusal.
  - dnf: dnf5's table (captured in Fedora 45, cut to two packages); dnf4's "superuser privileges" as a caution; an
    unresolvable transaction as a refusal.
  - pacman: one package chosen gives the whole-system plan with everything `--print` lists; an unsatisfied dependency
    blocks; "could not find database" is a caution.
  - zypper: Tumbleweed as a whole, Leap by name. rpm-ostree: a restart.
  - Flatpak (one step per installation), Snap, Homebrew (formulae and casks apart), npm (per prefix; a package under
    `/usr` blocks).
- **This machine (Ubuntu 26.04), as the user:**
  - `housekeeper update --dry-run --all` exited 0 and planned two sources (Flatpak had no updates).
    - Debian packages: 188 updates in one `apt-get install --only-upgrade` step. apt's simulation said it updates 188
      packages, installs 10 (a new kernel and its modules), and removes 1 (`linux-modules-nvidia-595-open-7.0.0-42-generic`).
    - Snap: 7 updates in one `snap refresh` step.
  - `housekeeper update --dry-run rsync firefox` gave the output shown in the README.
- **Containers, as a `useradd` user, with a static musl build:**
  - Debian stable: `--all` planned 9 updates, and apt's simulation listed the same 9; `libc6` alone brought `libc-bin`
    along; `no-such-thing` exited 2 with "no update found"; without `--dry-run` it exited 3 with the explanation.
  - Fedora 45 (dnf5): `--all` planned 30 updates; the simulation listed 30 upgrades and 1 weak dependency to install.
    `curl` alone brought `libcurl` along.
  - AlmaLinux 9 (dnf4): 13 updates, by name, with the caution that dnf answers only root.
  - openSUSE Tumbleweed: 15 updates as one `zypper --non-interactive dist-upgrade`, with both cautions; one named
    package gave the same whole-system step.
  - Arch: the first run's plans were blocked by "could not find database" (before the change above, and with the
    check's warnings hidden, so the cause was not found). A second run in a fresh container planned
    `pacman --sync --refresh --sysupgrade --noconfirm` for one chosen package, and the simulation listed 32 upgrades.
    The same `pacman --sync --sysupgrade --print` run by hand against the copy gave the same list.

## Known limits and follow-ups
- **Nothing is installed yet.** `UpgradePackages` and `UpgradeSystem` need the helper's operations (7.4).
- **apt may remove a package to complete an update.** On this machine, the new NVIDIA kernel modules replace the
  running kernel's (`linux-modules-nvidia-595-open-7.0.0-42-generic`). The plan shows it. D59 has the helper refuse
  an update whose simulation removes a package, which would refuse this one, so 7.4 has to decide how such a removal
  is reviewed.
- **dnf4 and zypper** say what else an update takes only as root; the helper asks them in 7.4.
- **pacman's "could not find database"** was not reproduced, so its cause is unknown. A partial fetch of the copy is
  the likeliest cause. It is now a caution, and the check's warning, if any, is shown.
- **Long commands:** a plan for many packages prints them all on the step's line.
- **Recipe updaters** (`rustup update`): 7.7. **Holds** are not shown or honoured beyond what each tool does: 7.5.
