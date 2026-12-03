# 0083: Hold packages with each tool's own holds

- **Date:** 2026-12-03
- **Branch / PR:** `feat/holds`, #N
- **Plan chunks:** 7.5 (see [plan](../planning/plan.md))
- **Commits:** filled in after the pull request is opened

## What changed
Housekeeper now shows which packages their tools hold, and holds or releases one with that tool's own command
(D60). It keeps no holds of its own.

- **Core:**
  - New `hold.rs`: the `Holds` ability of an `Updater` (`Updater::holds`), which says which of the source's packages
    are held and how, and plans holding or releasing one (`HoldPlan`).
  - **Reading holds:** `Package::held` records how a package is held (`held with apt-mark`). The scan fills it after
    each source's inventory (`read_holds`, guarded like the inventory; a failure is a warning). Planning updates reads
    holds too.
  - **Holds and updates:** `plan_updates` leaves held packages out of "all" with a warning, and blocks a plan that
    names one. A named package that has no update because its tool hides held packages from its own list (apt, dnf,
    zypper do) gets a warning saying it is held.
  - **Planning a hold:** `Housekeeper::plan_hold(package, hold)` gives a `HoldReview`. Holding a held package,
    releasing one that is not held, or a package whose tool keeps no holds is blocked.
    `Housekeeper::hold_still_as_reviewed` checks again (D37); `Housekeeper::hold` carries the plan out as one queue
    job and records `hold` or `unhold` in the history.
  - **Helper:** a new action `HoldPackage` (tool, package, which way, command) and helper operation `hold-package`,
    through the new `PackageHold` (`Platform::package_hold`, or `Source::package_hold` for snapd). The helper checks
    the package is installed and named plainly, then runs the command it builds.
  - `text::wildcard_match` matches `*` and `?` patterns against whole names.
- **Tools and sources:**
  - **apt:** reads dpkg's selection state (`dpkg-query … ${db:Status-Want}` = `hold`); holds with `apt-mark hold` and
    `unhold`.
  - **dnf:** reads dnf5's `/etc/dnf/versionlock.toml` (`name` of each `[[packages]]`) and dnf4's plugin's
    `/etc/dnf/plugins/versionlock.list` (`name-epoch:version-release.*`, excludes left out); holds with
    `dnf versionlock add` and `delete`. dnf4 without its plugin is blocked, naming `python3-dnf-plugin-versionlock`.
  - **zypper:** reads `/etc/zypp/locks` (package locks' `solvable_name`, patterns allowed); holds with `addlock` and
    `removelock`. Releasing a package locked by a pattern that may cover others is left to the user.
  - **pacman:** reads `IgnorePkg` in `[options]` of `/etc/pacman.conf` (patterns allowed) and shows it; holding or
    releasing is blocked: the file is not Housekeeper's, and holding back is a partial upgrade.
  - **snap:** reads snapd's `hold` in `/v2/snaps` ("until <day>", or none for a hold without an end); holds with
    `snap refresh --hold` and `--unhold` through the helper (D54).
  - **Flatpak:** reads `flatpak mask` of each installation; holds as the user with `flatpak mask <flag> <id>`.
    Releasing removes every mask that covers the app or runtime, with a caution for a pattern.
  - **Homebrew:** reads each prefix's `var/homebrew/pinned`; pins and unpins formulae with the prefix's own `brew`.
    Casks are blocked.
- **CLI:**
  - New `housekeeper hold <id or name>` and `unhold` (`--dry-run`, `--yes`, `--json`). Exit codes as `remove`: 0 done,
    1 several match, 2 none matches, 3 nothing changed, 4 failed.
  - `show` prints `Held`; `history` shows `hold` and `unhold`.
- **Desktop page:** the item drawer says when an item is held; History knows the `hold-package` step and the `hold`
  and `unhold` changes.
- **Docs:** D60 gains what 7.5 decided; `Holds` and `PackageHold` rows and a paragraph under "Updates" in the
  architecture; the plan (7.5 ✅), README ("Holding a package back") and CHANGELOG.

## Why
Plan chunk 7.5, following D60: each tool honours only its own holds, so Housekeeper reads and changes those.

Decisions taken while building it:

- **Holds are read from the tools' files where possible**, not from commands: dnf's version lock files and zypper's
  locks are readable by anyone. `dnf versionlock list` would load the repositories, which took minutes in a Fedora
  container when `dnf versionlock add` did.
- **Patterns match whole names**, as the tools do, so `IgnorePkg = linux*` holds `linux-lts` but not `util-linux`.
- **A zypper pattern lock is not removed for one package.** `zypper removelock 'libz*'` would release every package the
  pattern covers, and the helper only takes plain package names. A Flatpak mask pattern is removed (with a caution)
  because Flatpak changes run as the user and the user sees the command.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check`: clean, all pass.
  The desktop app's `tsc --noEmit`, `npm test` and `cargo clippy --all-targets -- -D warnings` passed. New tests:
  - **core:** the scan marks a held package; holding it again is blocked; holding another goes to the helper as
    `hold-package` (tool, package, which way) and is recorded in the history. A source whose tool keeps no holds
    cannot hold. A held package is left out of "all" with a warning, blocks a plan that names it, and a named held
    package without a listed update gets a warning. The helper holds an installed package with the tool's command and
    refuses one that is not installed or not a plain name. Wildcards match as the shell does.
  - **tools:**
    - apt: a `hold` selection is held, a held package that is not installed is left out, and release is
      `apt-mark unhold`.
    - dnf: dnf5's and dnf4's lock files as written in Fedora 45 and AlmaLinux 9 (an exclude added). dnf4 without its
      plugin is blocked; dnf5 locks by name.
    - zypper: `/etc/zypp/locks` as written on Tumbleweed (a pattern lock added); a pattern lock is left to the user.
    - pacman: only `[options]` counts, and patterns match whole names.
  - **sources:**
    - Flatpak: masks as `flatpak mask` prints them; releasing removes the covering pattern, with a caution.
    - Homebrew: a pinned formula and its `unpin`.
    - snap: how a hold with and without an end reads, and that the helper holds.
- **Formats observed in containers before writing the readers:**
  - `dnf versionlock add curl` and `delete` as root on Fedora 45, with `/etc/dnf/versionlock.toml` afterwards.
  - The same on AlmaLinux 9: "No such command: versionlock" without the plugin; with it, `versionlock.list`.
  - `zypper addlock curl`, `addlock 'libz*'` and `removelock curl` on Tumbleweed, with `/etc/zypp/locks`.
  - `flatpak mask --user`, its listing and `--remove`, in a separate `HOME` on this machine (Flatpak 1.16.6).
- **Real holds through the helper**, in containers as root with the musl build and the helper installed:
  `hold --dry-run`, `hold --yes`, `show`, `update --dry-run`, `unhold --yes`, `history`.
  - **Debian (apt), `base-files`:** `apt-mark hold base-files` done; `show` said `Held: yes: held with apt-mark`;
    `apt-mark unhold` done; history `hold` and `unhold`, both `done`.
  - **Fedora 45 (dnf5), `curl`:** `dnf versionlock add curl` done; `locked with dnf versionlock`;
    `dnf versionlock delete curl` done; both in the history.
  - **Tumbleweed (zypper), `glibc`:** `zypper --non-interactive addlock glibc` done; `locked in /etc/zypp/locks`;
    `removelock` done; both in the history.
  - **AlmaLinux 9 (dnf4 without its plugin), `expat`:** both the dry run and the hold were blocked, naming
    `python3-dnf-plugin-versionlock`; nothing in the history.
  - **Arch, `zlib` in `IgnorePkg`:**
    - `show` said `Held: yes: IgnorePkg in /etc/pacman.conf`, and holding again was blocked.
    - `update --dry-run --all` warned "zlib is held (IgnorePkg in /etc/pacman.conf), so it is left out".
    - `update --dry-run zlib` was blocked with "`housekeeper unhold pacman:zlib` releases it".
    - `unhold` was blocked: Housekeeper does not edit `pacman.conf`.
  - **Found in that run:** on Debian, Fedora and Tumbleweed a held package's update was missing from the tool's own
    list, so `update --dry-run <name>` said only "no update found". The warning for a named held package was added
    then.
- **A second run after that change**, with the exit codes:
  - **Debian, `base-files`:** `hold --yes` exited 0. `update --dry-run base-files` exited 2 with "base-files is held
    (held with apt-mark), so its tool lists no update for it; `housekeeper unhold dpkg:base-files` releases it".
    `unhold --yes` exited 0, after which the same dry run exited 0 with the update 13.8+deb13u7 → 13.8+deb13u8.
    A second `unhold` exited 3: "it is not held".
  - **AlmaLinux 9 with `python3-dnf-plugin-versionlock`, `expat`:** `dnf versionlock add expat` done (exit 0),
    `locked with dnf versionlock`. dnf4 still lists the update, so `update --dry-run expat` was blocked (exit 1).
    After `dnf versionlock delete expat`, the dry run exited 0 with the security fix 2.5.0-9.el9_9.4 →
    2.5.0-9.el9_9.8.
- **This machine (Ubuntu 26.04), as the user:** `housekeeper hold --dry-run snap:firefox` showed `Held: no` and
  `snap refresh --hold firefox` for the helper, and `housekeeper list` gave no warning about reading holds (dpkg,
  snapd and both Flatpak installations were read). Nothing was held.

## Known limits and follow-ups
- **Not run for real:** snap, Flatpak and Homebrew holds (their tests use the formats observed or documented), and
  the `pkexec` path.
- **Group holds are not read:** pacman's `IgnoreGroup` and a `snap refresh --hold` of all snaps (which has no snap
  name).
- **A Flatpak mask written as a partial ref** (`org.gnome.Platform//48`) is not matched; masks by ID or whole ref are.
- **The desktop app** shows holds; holding from the app is 7.9.
