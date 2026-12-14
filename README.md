# Housekeeper

[![CI](https://github.com/mhsiddiqui/housekeeper/actions/workflows/ci.yml/badge.svg)](https://github.com/mhsiddiqui/housekeeper/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/mhsiddiqui/housekeeper)](https://github.com/mhsiddiqui/housekeeper/releases/latest) [![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)

**Every app, however it got here.** Housekeeper shows everything installed on your Linux machine in one list, from apt, dnf, pacman, Flatpak, Snap, Homebrew, AppImage, npm, pipx, cargo, uv, pip or a script you ran once, and updates, cleans up and removes each item the way its own installer intended. Every change shows its plan first and can be undone. No account, no telemetry.

![Housekeeper's Installed view: every app on the machine, from every source, in one list](docs/images/installed.png)

**Install on Debian or Ubuntu** (other distributions: [Install](#install)):

```bash
curl -fsSL https://api.github.com/repos/mhsiddiqui/housekeeper/releases/latest | grep -o 'https://[^"]*_amd64\.deb' | xargs curl -fsSLO && sudo apt install ./housekeeper_*_amd64.deb
```

Then open **Housekeeper** from your menu, or run `housekeeper list` in a terminal. Early software (pre-1.0), so read [Status and limits](#status-and-limits).

---

## What it does

### One list for every source
Linux software arrives through many channels and each keeps its own list: `apt list --installed` knows nothing about your Flatpaks, `flatpak list` knows nothing about `npm -g`, and nothing knows about the tarball you unpacked into `/opt` two years ago. Housekeeper asks **all of them** and shows where each app came from, what it takes on disk, and which apps are installed more than once.

### Updates, with the plan first
Check every source at once, read what is new in an update, hold a package at its version, and update one item or all of them. Root steps go through a helper that asks for your password. Housekeeper can also update itself, from a release it checks against a signed checksum list.

![Updates: every update from every source, security fixes marked](docs/images/updates.png)

### Remove it the way it was installed
Removal shows how the app will be removed (its own package manager, a recipe for the installer, or the Trash for files) and what it leaves behind, before anything changes.

![A removal plan: the exact command, run as administrator, before anything happens](docs/images/remove-plan.png)

### Where the disk goes, and what can go
**Storage** measures each app with the settings, caches and data folders named after it. **Cleanup** lists leftovers of apps that are gone, package caches, and packages nothing needs any more. Folders go to the Trash, not into the void.

![Storage: the disk by source, then app by app](docs/images/storage.png)

![Cleanup: leftovers, caches and orphaned dependencies, each reviewed before it goes](docs/images/cleanup.png)

### Your shell environment, and profiles
**Environment** reads your variables, aliases and `PATH` from the startup files (without running them), shows which file and which installed app set each one, and suggests fixes. Changes are written to files Housekeeper owns, copy every file first, and are undone from Activity.

**Profiles** are named sets of variables, aliases and `PATH` folders (Work, a client, a side project) that apply only while the profile is in use. Switching writes them where your shells and your menu apps read them; stopping brings the default back. Secrets go into the system keyring, never into a file. Profiles are not a replacement for [direnv](https://direnv.net/), which follows the directory you are in: a profile is a deliberate, whole-session switch that also reaches apps started from the menu.

![Environment: profiles as cards, the one in use marked, and an editor for its variables, folders and aliases](docs/images/environment-profiles.png)

### Install what you downloaded
`.deb`, `.rpm`, Flatpak, Snap and AppImage files are read first (what is it, does it fit this machine, how would it be installed), then installed the way their format intends. Right-click a download and choose **Open with → Housekeeper**.

---

## What it finds

| Category | Sources |
|----------|---------|
| **Distro packages** | dpkg (Debian/Ubuntu/Mint…), rpm (Fedora/RHEL/openSUSE…), pacman (Arch/Manjaro…) |
| **Image-based** | rpm-ostree (Fedora Silverblue, Kinoite, Bazzite…) — layered packages only |
| **Universal formats** | Flatpak (system/user/custom), Snap, Homebrew on Linux |
| **Portable apps** | AppImage (in `~/Applications`, `~/Downloads`, `~/.local/bin`, `/opt`…) |
| **Language tools** | npm globals (all Node versions), pipx, `uv tool`, `pip install --user`, `cargo install` |
| **Manual / scripts** | `/opt`, `/usr/local/bin`, `~/.local/bin`, and installers like rustup, nvm, pyenv, Bun, Deno, SDKMAN!, Volta, Oh My Zsh |

Exactly one distro package manager is used per system (detected from `/etc/os-release`), so a stray `rpm` on Ubuntu doesn't show up as a second system.

---

## Install

Download from the [latest release](https://github.com/mhsiddiqui/housekeeper/releases/latest) and install with your package manager:

| Distribution | Command |
|--------------|---------|
| Debian, Ubuntu, Linux Mint, Pop!_OS | `sudo apt install ./housekeeper_*_amd64.deb` |
| Fedora, RHEL, AlmaLinux, Rocky Linux | `sudo dnf install ./housekeeper-*.x86_64.rpm` |
| openSUSE Leap, Tumbleweed | `sudo zypper install --allow-unsigned-rpm ./housekeeper-*.x86_64.rpm` |
| Arch Linux, EndeavourOS, Manjaro | `sudo pacman -U ./housekeeper-*-x86_64.pkg.tar.zst` + `sudo pacman -S webkit2gtk-4.1` for the desktop app |
| Fedora Silverblue / others | AppImage (desktop) or tarball (CLI) — see below |

**ARM64 (aarch64):** use files named `arm64` or `aarch64`. Arch users can also build from `packaging/aur/PKGBUILD` with `makepkg` (there is no AUR package yet).

**Check your download.** Every release lists SHA-256 checksums and signs them with [minisign](https://jedisct1.github.io/minisign/): `minisign -Vm SHA256SUMS -p housekeeper-release.pub` (the key is `packaging/release/housekeeper-release.pub`), then `sha256sum -c SHA256SUMS --ignore-missing`. The packages themselves are not signed; the signed checksums are what vouches for them.

**Desktop app needs WebKitGTK 4.1.** The `.deb` and `.rpm` packages pull it in. AlmaLinux/RHEL 9 and 10 have none, so there the package installs the command line only; use the AppImage on a desktop. On Ubuntu 26.04 and other systems with apt 3.2, run `sudo apt update && sudo apt upgrade` first: apt does not upgrade installed libraries to pull WebKitGTK in, so on a system that is not up to date the app can install without it and fail to start; `sudo apt install libwebkit2gtk-4.1-0` adds it.

### Alternative formats

- **AppImage** — `chmod +x housekeeper-*.AppImage && ./housekeeper-*.AppImage` — runs on any desktop distro, includes WebKitGTK. No root helper (root steps fail unless the package is also installed).
- **Tarball** — statically linked CLI binary: `tar -xzf housekeeper-*-linux.tar.gz && install -Dm755 housekeeper-*-linux/housekeeper ~/.local/bin/housekeeper`

### Uninstall
Same way you installed: `apt/dnf/zypper/pacman remove housekeeper`, delete the AppImage, or delete `~/.local/bin/housekeeper`.

---

## Status and limits

Housekeeper is pre-1.0 and written by one person, so please read this before trusting it with a machine you care about.

- **Linux only**, x86_64 and aarch64. There are no Windows or macOS versions.
- **Tested in containers on every release** on the distributions below, and by hand on Ubuntu. It has had far less time on other hardware and distributions than the big package managers it drives; report what it gets wrong.
- **Not signed per package.** The release's `SHA256SUMS` is signed (see [Check your download](#install)); the `.deb`, `.rpm` and the others are not signed one by one.
- **Not in any distribution's repositories, on the AUR or on Flathub yet.** Housekeeper updates itself from its GitHub releases; otherwise download the new release. Flathub would not work anyway: a sandbox cannot manage the host's packages.
- **The desktop app needs WebKitGTK 4.1.** AlmaLinux/RHEL 9 and 10 have none, so there only the command line is installed (the AppImage works on a desktop).
- **Root steps need `pkexec` (polkit).** Without it Housekeeper shows the plan but cannot carry out steps that need an administrator.
- **JSON output may change between 0.x minor versions** (its `schema` field says when).
- **Profiles reach new shells and, for apps started from the menu, the next login.** A terminal that is already open keeps what it has.

---

## Quick start

```bash
housekeeper sources                    # what sources exist on this machine
housekeeper list                       # apps you installed on purpose
housekeeper list --all                 # everything including deps, libraries, runtimes
housekeeper list --search firefox      # search by name
housekeeper who vim                    # which source/package a command comes from
housekeeper show code                  # everything about one item: files, deps, how it's removed
housekeeper remove --dry-run code      # see the removal plan (changes nothing)
housekeeper remove code                # actually remove it (asks for password if root needed)
housekeeper updates                    # what can be updated (checked as you, no changes)
housekeeper update --dry-run --all     # see update plans (changes nothing)
housekeeper update --all               # install updates (asks, root steps ask for password)
housekeeper history                    # what Housekeeper changed on this computer
```

### Desktop app
Install the package (it includes the desktop app, in your menu as **Housekeeper**) or run the AppImage. Views: Home, Installed, Updates, Storage, Cleanup, Environment (with profiles) and Activity (what is running, and every past change with Undo). Every change shows its plan first, like the CLI does. Right-click a downloaded `.deb`, `.rpm`, `.flatpak`, `.flatpakref`, `.snap` or AppImage and choose **Open with → Housekeeper** to review it before installing (Arch's `.pkg.tar.zst` has no file type to offer; use *Choose a file…*).

---

## Safety & privacy

- **Changes only what you approve.** Everything that only reads (`list`, `show`, `who`, `inspect`, `which`, `history`, `updates`, `remove --dry-run`…) changes nothing. Anything that changes your system or files shows the plan first, asks, checks again just before acting, and is written to `housekeeper history`.
- **Root only when needed.** You run Housekeeper as yourself. Steps needing root go through a helper started by `pkexec` (asks for admin password each time). The helper only removes/installs via the system's own package tool.
- **Housekeeper deletes nothing itself.** Packages are removed by their own tool; leftover folders and AppImages go to the Trash, where you can restore them. Housekeeper writes only its own files (`~/.local/state/housekeeper`, `~/.cache/housekeeper`) and what a plan you reviewed says, and copies every startup file before changing it (`housekeeper undo` puts it back).
- **No account, no telemetry.** Network only when you ask: update checks, reading release notes, downloading AppImage updates. All HTTPS, no cookies, cached locally.

---

## Full command reference

| Command | Purpose |
|---------|---------|
| `sources` | List detected sources and their status |
| `list` | Installed apps (add `--all`, `--source`, `--search`, `--duplicates`, `--json`) |
| `who <cmd\|file>` | Which source/package owns a command or file |
| `show <id\|name>` | Full details: files, dependents, removal plan, leftovers, protection |
| `remove <id\|name>` | Remove with reviewed plan (`--dry-run`, `--yes`, `--leftovers`, `--lines`) |
| `inspect <file>` | Identify a downloaded installer (`.deb`, `.rpm`, `.flatpakref`, `.snap`, AppImage, etc.) |
| `install <file>` | Install a downloaded file after showing the plan |
| `updates` | Check for updates (`--last`, `--json`) |
| `update <name>…` | Install updates (`--dry-run`, `--all`, `--yes`, `--allow-removal`) |
| `notes <name>` | Show what's new in an update (changelog, advisories, release notes) |
| `hold <name>` / `unhold <name>` | Pin/unpin a package at its version (uses each tool's native hold) |
| `update-source <name> --github owner/repo` | Set where an AppImage's releases are published |
| `env` | List all variables, PATH changes, aliases from shell startup files |
| `env <NAME>` | Show what sets one variable/alias and its value in this session + menu apps |
| `env set <NAME> <VALUE>` | Set a variable for shells and/or menu apps (reviewed, backed up, undoable) |
| `alias set <NAME> <CMD>` | Set an alias (abbreviation in fish) |
| `path` | Show this session's PATH folder-by-folder beside the shell's computed PATH |
| `path add\|move\|remove <DIR>` | Modify PATH (reviewed, backed up, undoable) |
| `profile` | Profiles of the environment: sets of variables, aliases and PATH folders used only while the profile is active (`profile new\|rename\|delete\|use`; fill one with `env set`, `alias set`, `path add` and `--profile`) |
| `which <cmd>` | Aliases, the program that runs, copies behind it, who installed each |
| `undo [N]` | Undo the latest (or Nth) change to your environment |
| `history` | All changes Housekeeper made (numbered for `undo`) |
| `storage` | Disk usage per source and item (`--limit`, `--all`, `--folders`, `--last`) |
| `leftovers` | Folders from uninstalled apps (`--remove` to trash caches) |
| `caches` | Package manager caches + unused `~/.cache` folders (`--clean` to empty) |
| `orphans` | Packages nothing needs (`--remove` to remove them) |

Most commands take `--json` for machine-readable output (all but `alias` and `update-source`), and `--help` shows every option and exit code. `remove`, `update`, `install`, `leftovers --remove`, `caches --clean` and `orphans --remove` ask first; `--yes` skips the question.

---

## Supported distributions

Tested on every release: **Debian** (stable/oldstable), **Ubuntu** (22.04, 24.04, latest), **Fedora** (latest), **AlmaLinux** (9, 10), **openSUSE** (Leap, Tumbleweed), **Arch Linux** (x86_64), **Fedora Silverblue** (tarball, x86_64). Derivatives work via `ID_LIKE` (Mint, Pop!_OS, Rocky, EndeavourOS, Manjaro, CachyOS…).

---

## Help

- [GitHub Issues](https://github.com/mhsiddiqui/housekeeper/issues) — bug reports, questions
- [Releases](https://github.com/mhsiddiqui/housekeeper/releases) — downloads and changelog
- [CONTRIBUTING.md](CONTRIBUTING.md) — build from source, run the checks, send a pull request
- [SECURITY.md](SECURITY.md) — report a vulnerability privately

When something is listed wrongly, missing or shown twice, include the output of `housekeeper sources` and your `/etc/os-release`.

---

## License

Copyright (C) 2026 Muhammad Hassan Siddiqi.

Housekeeper is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License](LICENSE) version 3 or later. Anyone who distributes Housekeeper must make the source available under the same licence.