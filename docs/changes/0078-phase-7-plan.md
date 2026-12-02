# 0078: Plan Phase 7 (updates and holds) and decide how it works

- **Date:** 2026-12-02
- **Branch / PR:** `docs/phase-7-plan`, #68
- **Plan chunks:** Phase 7 split into 7.1–7.9; nothing built
- **Commits:** `f0164bb`, and the commit list

## What changed
This change adds a plan and decisions only, as [0044](0044-phase-4-safety.md) did for Phase 4.

- **[Plan](../planning/plan.md):** Phase 7 is in progress (🚧), with nine chunks:
  - 7.1 update checks for the native package tools and `housekeeper updates`;
  - 7.2 update checks for Flatpak, Snap, Homebrew and npm;
  - 7.3 update plans, without changing anything (`housekeeper update --dry-run`);
  - 7.4 carrying updates out through the root helper and the queue;
  - 7.5 holds;
  - 7.6 release notes ("what's new");
  - 7.7 Housekeeper's own web lookups: uv, pipx and cargo, and apps installed from downloaded files;
  - 7.8 updating apps installed from downloaded files;
  - 7.9 the desktop app's Updates view.
- **New decisions in the [architecture](../architecture/README.md#decisions):**
  - **D57: checking for updates.** Checks run as the user, take no lock and write nothing outside Housekeeper's own
    cache. apt and pacman get their own copy of the repository data there, so the system's copy is never refreshed
    (for pacman, refreshing it alone would be a partial upgrade). Each check fails on its own, and the last result
    is kept for display only.
  - **D58: update plans and each distribution's rules.**
    - Arch and Tumbleweed update only as a whole system. Image-based systems get a new deployment, used after a
      restart.
    - apt and dnf update named packages at the versions that were reviewed.
    - A plan that would remove a protected package is blocked.
    - "Update all" only takes sources whose tools have holds.
  - **D59: carrying updates out.**
    - Before starting, Housekeeper checks again as the user.
    - The helper has two new operations: `upgrade-packages` and `upgrade-system`.
    - Before changing anything, the helper refreshes the system's repository data. Where the user could not simulate,
      it simulates as root, and it refuses anything that was not reviewed.
    - The history records each package's version before and after.
  - **D60: holds are the tools' own.** Housekeeper keeps no holds of its own. pacman's `IgnorePkg` is shown, never
    changed.
  - **D61: release notes and Housekeeper's own web lookups.**
    - Housekeeper uses one HTTP client, behind a trait, with answers cached.
    - It never signs in to anything and sends no tokens.
    - An app installed from a downloaded file is updated only through the existing install-from-file review.
- **Decision range:** D1–D61 in AGENTS.md and docs/README.md. AGENTS.md names the update checks' copies of
  repository data among the files Housekeeper writes.

## Why
Phase 7 was one line in the plan. The design questions below change what 7.1 builds, so they are decided before any
code is written:

- **Root:** apt, zypper and pacman refresh their system repository data only as root.
- **Partial upgrades:** on Arch, refreshing the sync databases alone (`pacman -Sy`) is a partial upgrade.
- **Simulating without root:** zypper cannot simulate an update without root (`zypper dup --dry-run`).
- **Two existing rules:** Housekeeper writes nothing but its own files (D42), and nothing reviewed is trusted when it
  is carried out (D37).

Each rule in the new decisions rests on how the tools behaved when tried as an ordinary user (next section).

## How it was verified
Docs only: no code changed, so the Rust checks were not run.

Each tool was run in a container of its distribution, as a user made with `useradd`, after root had refreshed the
repository data once:

| System | Run as the user | Observed |
|---|---|---|
| Debian 13, Ubuntu 24.04 | `apt list --upgradable`, `apt-get --simulate dist-upgrade` | Worked against the system's lists: 9 and 5 upgrades |
| Debian 13, Ubuntu 24.04 | `apt-get -o Dir::State::Lists=~/l -o Dir::Cache=~/c update` | Fetched a private copy of the lists. Simulating against it gave the same 9 and 5 upgrades. Ubuntu printed one harmless `rm` warning about `/var/cache/apt/archives/partial`, so 7.1 also sets the archives folder |
| Debian 13, Ubuntu 24.04 | `apt-get update` | `Could not open lock file /var/lib/apt/lists/lock` (needs root) |
| Debian 13, Ubuntu 24.04 | `apt-mark showhold` | Listed the package root had held |
| Fedora (dnf5) | `dnf check-upgrade`, `dnf repoquery --upgrades`, `dnf updateinfo list` | All answered, from the user's own cache (`~/.cache/libdnf5`). `dnf versionlock list` is a built-in command |
| AlmaLinux 9 (dnf4) | The same commands | All answered, from `/var/tmp/dnf-u-*`. `updateinfo` marked security advisories (`Important/Sec.`). `versionlock`: "No such command", because its plugin is not installed |
| Arch | `pacman -Qu` | Answered from the system's sync databases, however old they are |
| Arch | `pacman -Sy --dbpath ~/db` | "you cannot perform this operation unless you are root" |
| Arch | `fakeroot -- pacman -Sy --dbpath ~/db` | Synced a private copy of the sync databases. `pacman -Qu --dbpath ~/db` then listed 32 updates |
| Arch | `pacman -Su --print --dbpath ~/db`, `checkupdates` (pacman-contrib) | Both answered |
| openSUSE Tumbleweed | `zypper --xmlout list-updates` | Answered with XML (name, edition, old edition) from the repository data as root had last refreshed it |
| openSUSE Tumbleweed | `zypper refresh`, `zypper dup --dry-run` | "Root privileges are required to run this command" |
| openSUSE Tumbleweed | `zypper locks` | Listed the lock root had added. `/etc/zypp/locks` can be read by anyone |
| Ubuntu 26.04 (this machine) | `flatpak remote-ls --updates` | Answered as the user (no updates) |
| Ubuntu 26.04 (this machine) | `snap refresh --list`, snapd's `/v2/find?select=refresh` | The request was accepted as the user, but the store timed out: a network failure, not a permission one |
| Ubuntu 26.04 (this machine) | `snap refresh --hold`, without a terminal | `access denied (try with sudo)`, as D54 found for removals |
| Ubuntu 26.04 (this machine) | `npm outdated -g --json` | Answered |
| Ubuntu 26.04 (this machine) | `uv tool list --outdated`, `rustup check` | Timed out reaching PyPI and static.rust-lang.org. That is why D57 gives each check a time limit and lets it fail on its own |

## Known limits and follow-ups
- **Design only.** Each chunk builds its part and adds its own record.
- **Not tried yet**, so the chunk that needs it checks first:
  - `rpm-ostree upgrade --check` and `--preview` as the user (7.1, on the Silverblue image CI already runs);
  - `apt-get changelog` (7.6): in the containers, every attempt ended `Ign` and no changelog was shown;
  - whether uv has a machine-readable answer about newer versions (7.7). Until then, uv is checked against PyPI like
    pipx.
- **The AUR is left out.** Packages from no repository (`pacman -Qm`) get no update checks or plans in Phase 7. AUR
  helpers run as the user and need their `PKGBUILD` reviewed first (spec), which is a later chunk.
- **zypper's data can be old.** Its checks show the repository data as root last refreshed it, and say how old it is.
  The update itself refreshes first, and then refuses if the result differs from the plan (D59).
