# Housekeeper build plan

Housekeeper is built in small chunks. Each chunk is one reviewable change that compiles, passes CI, and leaves the
tool usable. Later phases only add capabilities; they never require rewriting earlier ones (see
[architecture](../architecture/README.md)).

Status: ✅ done · 🚧 in progress · ⬜ not started.

How work is done (see [CONTRIBUTING.md](../../CONTRIBUTING.md) and [AGENTS.md](../../AGENTS.md)): every chunk gets its
own branch and pull request; CI must pass before merging; each chunk adds a [change record](../changes/README.md) and
updates the docs it affects (this plan, README, CHANGELOG, architecture).

## Phase 0: Foundation ✅
| Chunk | Delivers |
|---|---|
| 0.1 ✅ | Cargo workspace (`core`, `linux`, `cli`), licence (GPL-3.0-or-later since change 0018; MIT before), README, docs, mockup (now under `docs/design/mockup/`) |
| 0.2 ✅ | CI: `cargo fmt --check`, `clippy -D warnings`, tests |
| 0.3 ✅ | Full test pipeline: lint, tests, minimum Rust version (1.85), docs, dependency audit (`cargo deny`), packages installed and removed on every supported distribution for x86_64 and aarch64, Silverblue image (29 jobs) |
| 0.4 ✅ | Releases: publishing a GitHub release builds static `.deb`, `.rpm`, Arch package and tarball for x86_64 and aarch64, tests them, and attaches them with `SHA256SUMS`. Build and tests run on every pull request; first published as [v0.1.0](https://github.com/mhsiddiqui/housekeeper/releases/tag/v0.1.0) (change 0031) |
| 0.5 ✅ | Merge gate: a single `ci-ok` check that is green only when every CI job passed, required by a ruleset on `main` (no bypass, branches up to date) |

## Phase 1: Inventory (read-only) ✅
Goal: `housekeeper list` shows every installed app on Ubuntu/Debian, Fedora, openSUSE, Arch and Silverblue, from every
source, without root and without changing anything.

| Chunk | Delivers |
|---|---|
| 1.1 ✅ | Core model (`Package`, `SourceInfo`), `Source` and `Platform` traits, `Host` (root prefix, home, env), `CommandRunner` with timeouts, parallel `Inventory` scan |
| 1.2 ✅ | Linux platform: `/etc/os-release` parsing, distro family, image-based detection, native backend selection; dpkg source |
| 1.3 ✅ | rpm source (incl. rpm-ostree layered packages), pacman source (local database files) |
| 1.4 ✅ | Flatpak source (CLI columns), Snap source (snapd REST API over `/run/snapd.socket`) |
| 1.5 ✅ | npm (all nvm/fnm/system prefixes), pipx (venv metadata), `uv tool`, `pip install --user`, cargo (`.crates2.json`) sources |
| 1.6 ✅ | AppImage source (magic bytes), manual source (`/opt`, `/usr/local/bin`, `~/.local/bin`, symlink farms grouped by install folder; native-owned paths left out), known script installers (rustup, nvm, pyenv, atuin, bun, deno, sdkman, Homebrew, Volta, oh-my-zsh) |
| 1.7 ✅ | CLI: `housekeeper sources`, `housekeeper list` (table/JSON, filters) |
| 1.8 ✅ | CI smoke test inside Debian, Ubuntu, Fedora, openSUSE Tumbleweed and Arch containers |
| 1.9 ✅ | Homebrew on Linux (formulae, taps, casks) and one-file providers: every file in `crates/platform/linux/src/sources/` registers itself; native package managers declare their distributions |

## Phase 2: Identity and ownership ✅
| Chunk | Delivers |
|---|---|
| 2.1 ✅ | Desktop entries: map `.desktop` files to packages; app vs library/runtime/system; display names, icons. Commands found in the native package database too; packages with neither are components, hidden by default (change 0033) |
| 2.2 ✅ | Group one app installed from several sources (AppStream ID, desktop ID, name) without merging the installs; also by command, and twice from one source; `housekeeper list --duplicates` (change 0034) |
| 2.3 ✅ | Ownership: `OwnerLookup` names the owning packages on native sources (dpkg, rpm, pacman); `housekeeper who <command or path>` follows symlinks and names the source, package and evidence (change 0032) |
| 2.4 ✅ | `housekeeper show <id>`: details, files, launchers, dependants; how the source knows it is installed, other installs of the same app (change 0035) |

## Phase 3: Removal planning (no changes made) ✅
| Chunk | Delivers |
|---|---|
| 3.1 ✅ | Package tools separate from the package databases (apt, dnf, zypper, rpm-ostree, pacman; decision D24); `Remover` capability and removal tiers 1–6 (own uninstaller → package manager → format convention → recipe → tracked manifest → unknown), each plan step marked as run by the user or by the root helper (D25); plans shown by `housekeeper show` (change 0036) |
| 3.2 ✅ | Protected packages (dpkg Essential/Protected/Priority required, pacman `base` and its dependencies, dnf `protected_packages`, the running kernel) block the plan, with the reason (change 0037) |
| 3.3 ✅ | Simulation without root of everything a removal would take: `apt-get --simulate`, `pacman --remove --print`, and for dnf and zypper (whose own simulation needs root on most releases) the RPM database's chain of what requires the package (D33); refusals and protected packages in the result block the plan (change 0038) |
| 3.4 ✅ | Recipe format (TOML) with an allowlisted action vocabulary (own uninstaller or trash inside the install), holding both detection and removal of a script-installed tool (D26, D34); the manual source's installer list moved into the first ten recipes (change 0039) |
| 3.5 ✅ | Leftover discovery (folders named after the item in the XDG config, cache, data and state folders and Flatpak's `~/.var/app`; shell startup lines that load it; D36) and `housekeeper remove --dry-run` (change 0041) |
| 3.6 ✅ | Leftover hardening, from a review of 3.5: (a) leftovers only in folders the item can use (a Flatpak's own `~/.var/app`, none in `~/.config` for sandboxed apps), folders every program shares never one item's (`dconf`), language packages' folders flagged as possibly used by unscanned copies, shell lines not matched inside longer paths (change 0042); (b) `show` stops measuring leftovers, `remove --dry-run` measures them within a budget of 50,000 files and folders per folder, and `remove` without `--dry-run` exits with 3 (change 0043) |

## Phase 4: Making changes safely ✅
| Chunk | Delivers |
|---|---|
| 4.1 ✅ | `housekeeper-helper`: privileged binary run through `pkexec`, polkit policy, one typed JSON operation on stdin, argv only, names checked against the package database (D25, D40); packaged with the CLI at `/usr/lib/housekeeper/` and tested by removing Housekeeper's own package on every distribution (change 0045) |
| 4.2 ✅ | Operation queue: one change per backend at a time, package-manager lock detection and waiting, cancellation (D41; change 0046) |
| 4.3 ✅ | History log (JSONL under `$XDG_STATE_HOME/housekeeper`), and a record of every item seen installed (key, name, AppStream and launcher IDs, source, when first and last seen), rewritten by each scan, so leftovers of apps removed outside Housekeeper can be named later (D39, D42); `housekeeper history` (change 0047) |
| 4.4 ✅ | Leftovers go to the freedesktop Trash, never `rm -rf`: only caches nothing else uses are preselected (D38), and each folder is checked again just before it moves (D37, D43); `remove --dry-run` marks which go (change 0048) |
| 4.5 ✅ | `housekeeper remove` executes the reviewed plan, checking each package again (version, protection, simulation) before anything changes (D37, D44); the helper also trashes system paths (D40); tested by Housekeeper removing its own package on every distribution (change 0049) |

## Phase 5: Install from file ✅
| Chunk | Delivers |
|---|---|
| 5.1 ✅ | File type detection: `.deb`, `.rpm`, `.pkg.tar.zst`, `.flatpakref`, `.flatpak`, `.snap`, AppImage, archives, `.run`/`.sh`, by name ending and first bytes, each format declared by its source and recognised on every distribution; what is inside (name, version, processor) and whether it fits this system; `housekeeper inspect` (D45, change 0051) |
| 5.2 ✅ | Install plans per type, shown by `housekeeper inspect`: `.deb`, `.rpm` and Arch packages through the system's package tool (dependencies resolved by it, simulated without root, refusals and protected packages it would remove block the plan; rpm-ostree after a restart), Flatpak references and bundles for the user, snaps acknowledged with their `.assert` or flagged `--dangerous`; the installed version it replaces (D46, change 0054) |
| 5.3 ✅ | AppImage integration: move to `~/Applications`, desktop entry, icon; removal reverses it (D48, change 0056) |
| 5.4 ✅ | Archives and scripts: refused with an explanation, why and what to do instead (D49, change 0057). The tracked terminal that was to run them was dropped (change 0114) |
| 5.5 ✅ | Carrying out install plans: the root helper's install operation (the file copied where only root can write and checked against the checksum it was inspected with before installing), `housekeeper install <file>` through the operation queue, history (added in 5.2, as 4.5 did for removal; D47, change 0055) |

## Phase 6: Desktop app (v1 release) ✅
| Chunk | Delivers |
|---|---|
| 6.1 ✅ | Tauri 2 shell, strict CSP, no remote scripts, minimal capabilities; port the mockup's Library view, which opens on the last scan and refreshes it in the background (D39). Its own Cargo workspace in `crates/desktop` with a React page built by Vite (D50); sources report a fingerprint of their database so the app names what changed since the last scan (change 0060) |
| 6.2 ✅ | Removing an item from the app (its plan, simulation and leftovers reviewed, carried out as reviewed through the root helper where it needs root), install from file (drag and drop, or the installer files in Downloads), Activity, History views (D51, change 0061) |
| 6.3 ✅ | First-run setup, settings, accessibility, light/dark themes; apps' own icons (D52, change 0062) |
| 6.4 ✅ | Desktop app packaging: the `.deb`, `.rpm` and Arch packages hold the CLI, the root helper and the desktop app, whose WebKitGTK they recommend; menu entry, AppStream metainfo and icons; AppImage (portable mode); AUR `PKGBUILD` (D53, change 0063) |

**v1 = Phases 1–6**: see every app, remove it the right way, install downloaded files.

## Phase 7: Updates and holds ✅
Goal: `housekeeper updates` shows what can be updated, from every source, without root and without changing
anything; `housekeeper update` carries out a reviewed update, following each distribution's rules; holds are the
tools' own. Decided in change 0078 (D57–D61).

| Chunk | Delivers |
|---|---|
| 7.1 ✅ | `Updater` ability (`Source::updater()`, a native source's from its package tool) and update checks for the native tools: apt against its own copy of the repository lists in Housekeeper's cache, dnf from the user's cache (with security advisories), pacman against its own copy of the sync databases (`fakeroot`, never `pacman -Sy` on the system's), zypper as root last refreshed it, with its age, rpm-ostree from its daemon's last look for a new image; `housekeeper updates` (table/JSON, `--last`); the last check kept in the cache for display (D57, change 0079) |
| 7.2 ✅ | Update checks for Flatpak (each installation, its cached summaries when a remote cannot be reached), Snap (snapd's `/v2/find?select=refresh`), Homebrew (`brew outdated --json=v2` of each prefix, no `brew update`, dated by its cached formula data) and npm (each Node installation with its own npm), each with a time limit and failing alone (D14, D57, change 0080) |
| 7.3 ✅ | Update plans, no changes made: `UpdatePlan` (steps, blockers, cautions, restart, what it upgrades, installs and removes); apt and dnf by name at the reviewed versions; Arch and Tumbleweed only as a whole system, rpm-ostree as a new deployment after a restart; simulation without root where the tool allows it (apt, pacman, dnf5), the check's list and a caution where it does not (dnf4, zypper); a plan that would remove a protected package is blocked; Flatpak, Snap, Homebrew and npm plans; `housekeeper update --dry-run` (D58, change 0081) |
| 7.4 ✅ | Carrying out updates: root helper operations `upgrade-packages` and `upgrade-system`, which refresh the system's repository data, simulate as root, and refuse a removal the plan did not show (and, for a whole-system update simulated as the user, anything else it would bring); checked again before running (D37); each source's plan one job in the queue, one after another (D41); history with versions before and after; `housekeeper update <id>…` and `--all` (D59, change 0082) |
| 7.5 ✅ | Holds: each tool's own holds read into the scan (`Package::held`, with how) and changed with that tool (apt-mark, dnf versionlock, zypper locks and snap holds through the helper; Flatpak masks and Homebrew pins as the user); pacman's `IgnorePkg` shown, never changed; a held package left out of "update all" and its update blocked when named, until released; `housekeeper hold` and `unhold` (D60, change 0083) |
| 7.6 ✅ | What's new before updating, from where each source keeps it (apt changelogs, dnf advisories, AppStream release notes in Flatpak remotes' and in Arch's and openSUSE's catalogs; snapd's listing has none), as plain text: `housekeeper notes` (D9, D61, change 0084) |
| 7.7 ✅ | Housekeeper's own web lookups: one HTTP client behind a trait (HTTPS only, the system's certificates, a `User-Agent`, no accounts, a time limit, answers cached with their `ETag`, a site's rate limit respected); update checks and plans for uv tools and pipx (PyPI) and cargo (crates.io's index); recipes may name where a newer version is published and the tool's own updater (`rustup update`, `bun upgrade`), moved here from 7.3 because a plan starts from a check and tools installed by a script have none before this chunk (D10, D58, D61, change 0085) |
| 7.8 ✅ | Update checks for apps from downloaded files: an AppImage's update information (`zsync`, `gh-releases-zsync`; a build is newer when its SHA-1 differs), or an update source the user sets (a GitHub repository and file name pattern, `housekeeper update-source`); split from 7.7 in change 0085 (D61, change 0086) |
| 7.9 ✅ | Updating apps from downloaded files: the new release downloaded into the download folder, checked against the checksum its release publishes, then installed through the install-from-file review (5.x), replacing the old copy (D61, change 0087) |
| 7.10 ✅ | Desktop app: Updates view (check, what's new, update one or all through Activity), holds in the item view, the last check shown at start; downloaded builds installed from Activity after their install review (change 0088) |
| 7.11 ✅ | Updates the root helper refuses because they now remove packages (Tumbleweed's `zypper dup`): the helper reports which, and the user can run the same update again allowing just those removals (`housekeeper update --allow-removal NAME`, and in Activity); chosen by the owner in change 0088 (D59, change 0089) |

## Phase 8: Environment ✅
Goal: one view of every variable, PATH entry and alias the user's shells and apps get, where each is set and who
added it, read from the files without running them; changes go into Housekeeper's own files (and an existing line
only when that entry is edited), each reviewed, backed up and undoable. Decided in change 0092 (D62–D66).

| Chunk | Delivers |
|---|---|
| 8.1 ✅ | Reading the environment: every place that sets variables, PATH entries and aliases for bash, zsh, sh, fish and apps started from the menu (the user's startup files, the files they source, `environment.d`, `/etc/environment`, `/etc/profile.d` and the shells' system files), each entry with its file and line, which shells or apps see it, and who added it (an installed item whose folder it names, a recipe); lines whose value is computed or conditional said to be so, not guessed; secrets masked; `housekeeper env` (D62, D65, change 0093) |
| 8.2 ✅ | PATH and "which command runs": each shell's PATH in order, worked out from the files, beside the session's (and the session's variables beside the files', D62); duplicates, missing folders, folders no file adds; `housekeeper path`, and `housekeeper which <command>` listing every copy on PATH in order, the alias that shadows it and who installed each (D64, change 0094) |
| 8.3 ✅ | Changing the environment: Housekeeper's own files (`~/.config/housekeeper/env.sh` for bash and zsh, a fish `conf.d` file, an `environment.d` file for apps started from the menu), one line added once to `.bashrc` and `.zshrc` to load `env.sh`, an existing line edited only when that entry is; every change reviewed, run as the user, backed up, recorded and undoable; `housekeeper env set/unset`, `alias set/unset`, `path add/remove/move`, `housekeeper undo` (D63, change 0095) |
| 8.4 ✅ | Removing an app also removes the lines it added (D36's shell lines): listed in the removal review, the ones that only point at the item's folder ticked, each removed with a backup (D66, change 0096) |
| 8.5 ✅ | Suggested fixes, each with its own reviewed plan: variables or aliases only bash sees while zsh is the login shell, variables apps started from the menu cannot see (`JAVA_HOME`, `ANDROID_HOME`), a global `LD_LIBRARY_PATH`, duplicate and missing PATH folders, an alias that hides a command or uses `fgrep`/`egrep`; `housekeeper env fix` (D64, change 0097) |
| 8.6 ✅ | Desktop app: Environment view (every entry with where it is set, PATH in order with its findings, which command runs, suggested fixes), changes reviewed and carried out through Activity, undo from History (D51, change 0098) |
| 8.7 ✅ | Secrets in the system keyring: a variable that looks like a secret is stored with `secret-tool` and loaded from it, never written to a file; an existing plain-text one can be moved there (D65, change 0099) |

## Phase order
Phase numbers are names, not the order: code comments and change records refer to them. Since change 0105 the order is
**10, then 9** (Phase 11, the tracked terminal, was dropped in change 0114, and Phase 12, backup and other platforms, in change 0120). Phase 9 was Discover until change 0123, which replaced it with Home.

## Phase 10: Housekeeping ✅
Goal: show where the disk goes and what Housekeeper can safely clean up, and take it out the way the rest of the app
does: found first, reviewed, carried out through the operation queue, nothing deleted (leftovers and caches go to the
Trash, D43; packages through their own tool, D41). Read-only chunks come first; each chunk that changes something
reuses a reviewed path that exists (D36–D38 leftovers, D37 and D44 carrying out, D40 the root helper, D63 backups).
Chunks 10.1 to 10.6 are the CLI and core; 10.7 shows them in the desktop app, and may be split as 6.x and 8.6 were.

| Chunk | Delivers |
|---|---|
| 10.1 ✅ | Storage, read-only: the size of each item (known today for most sources) plus the size of its per-user folders (config, cache, data, state; the leftover folders D36 already finds), by source and by item, biggest first; sizes cached in Housekeeper's state so a second look is instant and the desktop app can show them at start (the cache D39 and change 0043 left for this phase); `housekeeper storage` (table/JSON) (D67, change 0106) |
| 10.2 ✅ | Leftovers of apps no longer installed: items in the record of items seen (4.3) that a scan no longer finds, with the folders D36 would have named, found with the same rules and marked per D38; reviewed and moved to the Trash through the existing leftover path (D37, D43); `housekeeper leftovers` and `leftovers --remove` (D68, change 0107) |
| 10.3 ✅ | Caches: per-user cache folders nothing installed uses (D38's rule), and each package manager's own cache (apt archives, dnf, pacman, zypper, Flatpak, npm, pip, cargo, Homebrew) with its size; user-owned ones go to the Trash, the others are cleaned with the tool's own command, through the root helper where root is needed (D40); `housekeeper caches` and `caches --clean` (D69, change 0108) |
| 10.4 ✅ | Orphaned dependencies: what each tool says nothing needs any more (apt and dnf `autoremove` simulations, pacman's unrequired dependencies, unused Flatpak runtimes, Homebrew's `autoremove`), each as a reviewed removal plan with the tool's simulation, never one that would remove a protected package (D5, D32); `housekeeper orphans` and `orphans --remove` (D70, change 0109) |
| 10.5 ✅ | Startup apps and default apps, read-only: what starts at login (XDG autostart entries of the user and the system, user systemd units) and which app opens each file type and link (`mimeapps.list`, the desktop's defaults), each with the item that owns it; `housekeeper startup` and `defaults` (D71, change 0110) |
| 10.6 ✅ | Changing them: turn an autostart entry off or on (a copy of the user's `.desktop` file hiding it, never deleting the system's), set a default app; each change reviewed, backed up and undoable like the environment's (D63); `startup disable/enable`, `defaults set` (D72, change 0111) |
| 10.7 ✅ | Desktop app: Storage, Cleanup (leftovers, caches and orphans, reviewed and carried out through Activity) and Startup and defaults views; undo from History (D73, change 0112) |
| 10.8 ✅ | Unused apps: decided with the owner (D74): signs Housekeeper can read without watching the user, "last sign of use" (the latest write in an item's own folders, or the last time it opened a document), shown in `housekeeper storage` and `show` and in the desktop app's Storage view and item details, and nothing when there is no sign; never a reason to remove (D74, change 0113) |

## Phase 9: Home ✅
Discover (browse and install from Flathub, the Snap Store and the distribution's catalog) was designed with the owner
and put off (change 0123, D75): it needs a way to install by name from each tool's repositories, catalogs that differ
by distribution, and either network access or local catalogs that are missing on some systems. What replaces it is a
landing page built only from what Housekeeper already knows, plus the missing way to update Housekeeper itself.

| Chunk | Delivers |
|---|---|
| 9.1 ✅ | Home, the view the app opens on: how many apps from how many sources and how much disk they take, a search of the installed apps and "Install from file"; updates available (from the last check, with a button to check again); what Cleanup would free (its ticked caches and the cache folders of apps that are gone); the biggest apps (from the stored Storage result); what needs attention (security updates, apps installed more than once, orphaned packages, suggested environment fixes); the desktop entries that start at login; the last changes; a running task. Built from the scan, the last update check and reads that only look at files, never fetching anything; the quick reads are made each time Home is shown, the scanning ones once and again after a change, and a card that cannot be read says so on its own (D75, change 0125) |
| 9.2 ✅ | Housekeeper's own updates: a newer release of the project on GitHub is offered as an update of the installed Housekeeper, whichever source holds it (a package, or an AppImage Housekeeper keeps), in `housekeeper updates` and the Updates view, with the release's text as what's new; its plan downloads the release's file for that source, checks it against the release's signed checksums (D77) and installs it through the install review, so `housekeeper update housekeeper` and the desktop app's "Update Housekeeper…" take the place of downloading by hand (D76, change 0124) |

## Later: Discover ⬜ (not planned)
Flathub API, snapd `/v2/find`, distro AppStream (`appstreamcli`); the design notes and the findings behind the decision
are in [change 0123](../changes/0123-plan-home-instead-of-discover.md) and [spec §17](../product/spec.md#17-discover).

## Later: Website ⬜
A project website (what it does, install instructions, downloads from GitHub releases). Not started; planned once the
desktop app exists.
