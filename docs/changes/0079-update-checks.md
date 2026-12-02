# 0079: Check what the native package manager could update

- **Date:** 2026-12-02
- **Branch / PR:** `feat/update-checks`, #69
- **Plan chunks:** 7.1 (see [plan](../planning/plan.md))
- **Commits:** `e555d03`, and the commit list

## What changed
`housekeeper updates` lists what the distribution's package manager could update: the installed version, the
available one, where it comes from, and whether it fixes a security problem. Everything is asked as the user and
nothing is installed (D57).

- **Core:**
  - A new module, `update.rs`. It holds `Updater`, the optional ability a source offers through `Source::updater()`,
    and `Checked`, what one check found. `Update` is one newer version. `UpdateCheck` is every source's answer, and
    `CheckReport` / `CheckStatus` say how each source's check went.
  - `Housekeeper::check_updates` asks every available source that has an updater, all at once. A failing or
    panicking source is reported and does not hide the others. Each check is stored in
    `$XDG_CACHE_HOME/housekeeper/updates.json`, which `Housekeeper::last_update_check` reads back.
  - `CHECK_TIMEOUT` (15 minutes) bounds each fetch.
  - `Host::symlink` creates a symbolic link. pacman's copy of the sync databases needs one.
- **Linux:**
  - `PackageTool::updater()`. The dpkg, rpm and pacman sources hand over their tool's updater, as they do its remover.
  - **apt:** writes `~/.cache/housekeeper/apt/apt.conf`. It puts `Dir::State::Lists` and `Dir::Cache` there and
    `#clear`s the system's `APT::Update` hooks. apt then runs `apt-get -c <it> update` and
    `apt-get -c <it> --simulate dist-upgrade`. Every `Inst` line with an installed version is an update. An archive
    whose suite ends in `-security` marks a security fix.
  - **pacman:** runs `fakeroot -- pacman --sync --refresh --dbpath ~/.cache/housekeeper/pacman/db`, with `local`
    linked to the system's, then `pacman --query --upgrades` against that copy.
  - **apt and pacman fallback** (shared `tools::use_copy`): when fetching fails (offline, no `fakeroot`), they compare
    against the copy fetched earlier, dated by its `fetched` file. With no earlier copy they use the system's own data,
    dated by the folder root's refresh last changed. The check says which.
  - **dnf:** runs `dnf repoquery --refresh --upgrades --latest-limit 1` with real tabs in the query format (dnf5 does
    not expand `\t`). If dnf cannot refresh, it reads `--cacheonly` and warns; without a cache, the refresh error is
    reported. Security fixes are the packages that `dnf updateinfo list --security` names.
  - **zypper:** runs `zypper --xmlout list-updates`, with the repository's alias as the origin and zypper's warnings
    passed on. The data is dated by the repository in `/var/cache/zypp/raw` that was refreshed longest ago.
  - **rpm-ostree:** reads `cached-update.rpm-diff.upgraded` from `rpm-ostree status --json`. With no cached update, a
    warning says that nothing has looked for a new image yet.
  - `xml.rs`: AppStream's small XML scanner (`tagged`, `attribute`, `unescape`, `without_comments`) moved here so
    zypper can use it too, plus `first_tag` for self-closing elements such as `<source …/>`.
  - `files::mtime`: a file's modification time in seconds.
- **CLI:** `housekeeper updates [--last] [--json]`. It prints a table of updates. Standard error says, for each source,
  how many updates there are and how old the data is, plus its warnings and how many updates fix security problems.
  `--last` shows the stored check without asking anyone.
- **CI:** `scripts/test-package.sh` runs `housekeeper updates --json` on every distribution it tests. Except on
  rpm-ostree, which has no daemon in a container, it fails unless the native source's check answered. One retry covers
  a flaky mirror.
- **Docs:**
  - D57 now describes what was built, with the time limit raised to 15 minutes.
  - The architecture gains an `Updater` row and an "Updates" section.
  - Also updated: the guide's `Source` sketch and package-tool box, the README ("What can be updated?" and what
    Housekeeper keeps), and the CHANGELOG.

## Why
Plan chunk 7.1, the first part of Phase 7 ([0078](0078-phase-7-plan.md)). Update plans (7.3) and carrying updates out
(7.4) build on the check.

What 0078 left open:

- **dnf's query format:** dnf5 printed `\t` literally. Real tab characters work on dnf4 and dnf5 (both tried).
- **apt's hooks:** `-o APT::Update::Post-Invoke::=` only appends an empty hook. A configuration file given with `-c`
  and `#clear APT::Update::Post-Invoke;` empties the list (checked with `apt-config -c … dump` on Ubuntu 24.04).
- **apt offline:** on Debian 13, `apt-get update` with no network exits 0. It reports the failure only in `Err:`
  lines and `W: Failed to fetch` warnings. The first container run without a network therefore took the empty lists
  as fresh ("0 updates, against repository data from just now"). Those lines now count as a failed fetch.
- **How old the system's data is:**
  - apt renames each new list into `/var/lib/apt/lists`, so that folder changes only when the data does. A second
    `apt-get update` with nothing new left it as it was.
  - `pacman -Sy` touches `/var/lib/pacman/sync` every time.
  - zypper touches each repository's folder in `/var/cache/zypp/raw` when it refreshes that repository.
- **Time limit:** in parallel with six other containers, AlmaLinux 9's first metadata download as the user ran past a
  5-minute limit. The limit is now 15 minutes, and the refresh error is reported when there is no cache to fall back
  on. Before, the error was the cache-only query's "no cache for 'appstream'", which hid the reason.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools, and
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
- `cargo test --workspace --all-features`: all pass. The new tests:
  - core: every source that can tell is asked, and one failing does not hide the others; the last check is kept, and
    a damaged or other-schema file is ignored;
  - apt: a fresh copy gives each upgrade with its archives, security fixes and a second architecture's package, and
    leaves out a package it would only add; offline, it compares against the earlier copy or the system's lists and
    says which;
  - pacman: the copy is refreshed with `fakeroot`, `local` is linked, and an `[ignored]` package is still listed;
    without `fakeroot` it reads the system's databases, and exit 1 with no output means no updates;
  - dnf: the dnf5 and dnf4 advisory layouts, epochs, the newest of two installed kernels, and the `--cacheonly`
    fallback with its warning;
  - zypper: real `list-updates` XML from Tumbleweed, cut to two updates, with the data dated by the oldest repository;
  - rpm-ostree: `cached-update`, and none.
- **This machine (Ubuntu 26.04), as the user:** `housekeeper updates` listed 166 updates, 102 of them security fixes,
  "against repository data from just now". `--last` and `--json` showed the stored check.
- **Containers, a static musl build run as a user made with `useradd`:**

| System | Updates | Data | Notes |
|---|---|---|---|
| Debian 13 | 9 | just now | 4 security fixes (`Debian-Security:13/stable-security`) |
| Ubuntu 24.04 | 5 | just now | 2 security fixes |
| Fedora (dnf5) | 30 | just now | 16 security fixes |
| Arch, with `fakeroot` | 32 | just now | `~/.cache/housekeeper/pacman/{db,fetched}` written |
| Arch, without `fakeroot` | 32 | just now (root had just run `pacman -Sy`) | warned that `fakeroot` is not installed |
| openSUSE Tumbleweed | 15 | 8 minutes ago (root's refresh) | — |
| AlmaLinux 9 (dnf4), first run | none | — | failed: the timeout above |
| AlmaLinux 9 (dnf4), after the fixes | 13 | just now | 8 security fixes (`Important/Sec.` advisories) |

  `~/.cache/housekeeper` held only `updates.json`, plus `apt/` (`apt.conf`, `lists/`, `cache/`, `fetched`) on Debian
  and Ubuntu, and `pacman/` (`db/`, `fetched`) on Arch with `fakeroot`.
- **Without a network**, after the fixes:
  - Debian 13 (`docker run --network none`): "0 updates, against repository data from 27 days ago", with the warning
    "could not fetch the repository data (failed to fetch http://deb.debian.org/debian/dists/stable/InRelease
    Temporary failure resolving 'deb.debian.org'); compared against the system's, as root last fetched it". The image
    ships without lists, so there was nothing to compare; 27 days is when its lists folder last changed.
  - Debian 13, checked online first and then with `deb.debian.org` pointed at `127.0.0.1`: the same 9 updates, with
    the warning that ends "compared against the copy fetched earlier".
  - AlmaLinux 9: "could not check RPM packages: `dnf repoquery --refresh --upgrades` failed with exit code 1: Error:
    Failed to download metadata for repo 'appstream': … Could not resolve host: mirrors.almalinux.org".
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check`: clean. In the
  desktop app's workspace, `cargo clippy --all-targets -- -D warnings`: clean.
- Not run locally: the change to `scripts/test-package.sh`, which runs in CI on every supported release.

## Known limits and follow-ups
- **Not run on a real system:**
  - rpm-ostree: the `cached-update` format comes from rpm-ostree's source (`a(us(ss)(ss))` serialized by json-glib),
    not from a run, because a container has no rpm-ostree daemon. The CI smoke test only requires that
    `housekeeper updates` runs there.
  - zypper's out-of-date warning in the test is written in zypper's form, not captured.
- **zypper:**
  - No security marks: Tumbleweed has no patches. On Leap they would come from `zypper list-patches --category
    security`, which nothing reads yet.
  - Tumbleweed's whole-system update (`zypper dup`) is planned in 7.3; the check lists what `zypper list-updates`
    reports.
- **Origins:**
  - pacman: none, because `pacman -Qu` does not say which repository.
  - rpm-ostree: the new image's version.
- **Freshness:**
  - dnf says nothing about how old its cache is when it cannot refresh.
  - The system's apt lists are dated by when they last changed, which can be earlier than root's last refresh.
- **`fakeroot`:** as root, pacman could sync the copy without it. The check asks for `fakeroot` anyway, because checks
  run as the user.
- **Still to come:** Flatpak, Snap, Homebrew and npm in 7.2; uv, pipx and cargo in 7.7.
