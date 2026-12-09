# Housekeeper

[![CI](https://github.com/mhsiddiqui/housekeeper/actions/workflows/ci.yml/badge.svg)](https://github.com/mhsiddiqui/housekeeper/actions/workflows/ci.yml)

*Every app, however it got here.*

Housekeeper shows every app installed on a Linux machine, whatever installed it: the distribution's package manager
(apt/dpkg, dnf/rpm, zypper, pacman), Flatpak, Snap, Homebrew, AppImage, npm, pipx, uv, pip, cargo, or a script you
ran once and forgot. It removes each one the way its own installer intended, and installs downloaded files the way
their format intends.

It is a front door to the native tools, not a replacement for them: it reads what they already know and, when it
changes something, it asks them to do it.

> **Status:** early development. Housekeeper lists software, removes it, and installs downloaded package files,
> Flatpak and Snap files and AppImages, from the command line or its desktop app; see the
> [build plan](docs/planning/plan.md).

## Why
Linux software arrives through many channels, and each keeps its own list. `apt list --installed` knows nothing about
your Flatpaks, `flatpak list` knows nothing about `npm -g`, and nothing knows about the tarball you unpacked into
`/opt` two years ago. Housekeeper asks every one of them and shows the answers in one list, with where each app came
from.

## What it finds
| Kind | Sources | How it reads them |
|---|---|---|
| Distribution packages | dpkg (Debian, Ubuntu…), rpm (Fedora, RHEL, openSUSE…), pacman (Arch…) | `dpkg-query`, `rpm --queryformat`, pacman's database files; apt, zypp and pacman marks tell apps you chose from dependencies |
| Image-based systems | rpm-ostree (Fedora Silverblue, Kinoite, Bazzite…) | packages you layered on top of the image count as yours |
| Universal formats | Flatpak (system, user and custom installations), Snap, Homebrew on Linux | `flatpak list`, snapd's API, Homebrew's Cellar and Caskroom |
| Portable apps | AppImage | the AppImage signature, in `~/Applications`, `~/Downloads`, `~/.local/bin`, `/opt` and similar folders |
| Language tools | npm globals (system Node, npm prefixes, every nvm and fnm version), pipx, `uv tool`, `pip install --user`, `cargo install` | their own metadata files; no interpreter is started |
| Installed by hand | `/opt`, `/usr/local/bin`, `~/.local/bin`, `~/bin`, and script installers such as rustup, nvm, pyenv, Bun, Deno, SDKMAN!, Volta, Homebrew, Oh My Zsh | what is left once every other source and the package manager have claimed their files |

Exactly one distribution package manager is used per system, chosen from `/etc/os-release`, so a stray `rpm` on
Ubuntu does not show up as a second system.

## Install
Download the package for your distribution from the
[latest release](https://github.com/mhsiddiqui/housekeeper/releases/latest) and install it with your package manager.
It holds the `housekeeper` command, its root helper and the desktop app (`housekeeper-desktop`, in your application
menu as **Housekeeper**):

| Distribution | Command |
|---|---|
| Debian, Ubuntu, Linux Mint, Pop!_OS | `sudo apt install ./housekeeper_*_amd64.deb` |
| Fedora, RHEL, AlmaLinux, Rocky Linux | `sudo dnf install ./housekeeper-*.x86_64.rpm` |
| openSUSE Leap, Tumbleweed | `sudo zypper install --allow-unsigned-rpm ./housekeeper-*.x86_64.rpm` |
| Arch Linux, EndeavourOS, Manjaro | `sudo pacman -U ./housekeeper-*-x86_64.pkg.tar.zst`, then `sudo pacman -S --needed webkit2gtk-4.1` for the desktop app; or build it from source with `makepkg` and `packaging/aur/PKGBUILD` (not on the AUR yet) |
| Fedora Silverblue and anything else | the AppImage for the desktop app, the tarball for the command, see below |

On 64-bit ARM (aarch64), take the files named `arm64` or `aarch64` instead. The packages are not signed yet; check
what you downloaded against the release's checksums:

```sh
sha256sum -c SHA256SUMS --ignore-missing
```

**The desktop app** needs WebKitGTK 4.1, which the `.deb` and `.rpm` packages recommend, so apt, dnf and zypper
install it with them (on Arch, install `webkit2gtk-4.1` as above). It runs on Debian 12 and newer, Ubuntu 22.04 and
newer, Fedora, openSUSE Leap 16 and Tumbleweed, and Arch. AlmaLinux and RHEL 9 and 10 have no WebKitGTK 4.1, so
there the package installs the command line only. A server installed with `--no-install-recommends` keeps the
command without the desktop's libraries; on a system that turns recommended packages off (as openSUSE's container
images do), add `--recommends` to `zypper install` (or `--setopt=install_weak_deps=True` to `dnf install`) for the app.

**AppImage.** `housekeeper-*-x86_64.AppImage` is the desktop app in one file, with WebKitGTK and GTK inside, for any
desktop distribution: `chmod +x` it and run it. Like every AppImage it uses the system's own graphics and font
libraries (X11 or Wayland, OpenGL, fontconfig, HarfBuzz), which every desktop has. It installs no root helper, so it
can show everything and remove or install what you own (Flatpaks, npm, pipx, AppImages…), but steps that need root
fail and say so unless Housekeeper's package is installed too.

**Tarball.** The command is one statically linked binary, so it runs on any distribution, old or new:

```sh
tar -xzf housekeeper-*-x86_64-linux.tar.gz
install -Dm755 housekeeper-*-x86_64-linux/housekeeper ~/.local/bin/housekeeper
```

The packages also install Housekeeper's root helper (`/usr/lib/housekeeper/housekeeper-helper`) and its polkit
action, which `housekeeper remove` and `housekeeper install` use for what needs root. Only `pkexec` starts it, asking
for an administrator's password each time, and it does nothing but remove checked, installed packages through the
system's own package tool, install a package file of the system's own format that is still the file you inspected,
and move a checked file outside every home folder (an AppImage in `/opt`) to root's Trash. The tarball carries both
files, and the desktop app with its menu entry and icons (`share/`); Housekeeper uses the helper only where the
packages put it, so install them there by hand to use it.

**Uninstall** the same way you installed: `sudo apt remove housekeeper`, `sudo dnf remove housekeeper`,
`sudo zypper remove housekeeper`, `sudo pacman -R housekeeper`, delete the AppImage, or delete
`~/.local/bin/housekeeper`.

## Use
```sh
housekeeper sources                            # which sources exist on this machine
housekeeper list                               # apps and commands someone installed on purpose
housekeeper list --all                         # plus dependencies, libraries, runtimes, components and system packages
housekeeper list --source flatpak --source snap  # only these sources (repeatable)
housekeeper list --search godot                # name, title or summary contains this text
housekeeper list --duplicates                  # apps installed more than once, grouped
housekeeper list --json                        # the whole scan as JSON
housekeeper who vim                            # which source and package a command or file comes from
housekeeper env                                # every variable, PATH change and alias your shells and apps get, and where
housekeeper env JAVA_HOME                      # only what sets this one, and what this session and menu apps have
housekeeper path                               # this session's PATH beside the one its shell's files work out
housekeeper which python3                      # its aliases, the program that runs, the copies behind it, who installed each
housekeeper env set JAVA_HOME /opt/jdk         # set it for your shells and menu apps, after showing the lines it writes
housekeeper alias set ll 'ls -l'               # an alias for your shells (an abbreviation in fish)
housekeeper path add ~/tools/bin --end         # put a folder on PATH (also `path move`, `path remove`)
housekeeper undo                               # put back the files the latest of these changes changed
housekeeper show code                          # everything about one item: files, what needs it, how it is removed
housekeeper remove --dry-run code              # how it would be removed and what it would leave behind; changes nothing
housekeeper remove code                        # remove it that way, after asking (root steps ask for a password)
housekeeper history                            # what Housekeeper changed on this computer
housekeeper storage                            # where the disk goes: each source and item, with its settings, caches and data
housekeeper storage --last                     # the last measurement again, at once
housekeeper leftovers                          # folders that apps no longer installed left behind; changes nothing
housekeeper leftovers --remove                 # move the caches nothing else uses to the Trash, after asking
housekeeper caches                             # package managers' caches and caches nothing installed uses; changes nothing
housekeeper caches --clean                     # empty the ticked ones (the system's tool's as root, the rest to the Trash)
housekeeper orphans                            # packages nothing needs any more, as each package manager says; changes nothing
housekeeper orphans --remove                   # remove them, after showing what it will run and asking
housekeeper startup                            # what starts when you log in, and who owns each; changes nothing
housekeeper defaults                           # which app opens each kind of file and link; changes nothing
housekeeper startup disable ID                 # turn off an autostart entry; `enable` turns it on; `undo` puts it back
housekeeper defaults set text/html firefox.desktop   # choose the app for a type
housekeeper updates                            # what the package manager could update, checked as you; changes nothing
housekeeper updates --last                     # the last check again, without asking anyone
housekeeper notes firefox                      # what is new in its update, from where its package manager keeps it
housekeeper update-source Obsidian --github obsidianmd/obsidian-releases  # where an AppImage's releases are published
housekeeper update --dry-run --all             # how every update would be installed, and what it takes; changes nothing
housekeeper update --all                       # install them that way, after asking (root steps ask for a password)
housekeeper hold firefox                       # keep it at its version with its package manager's own hold
housekeeper unhold firefox                     # let updates include it again
housekeeper inspect ~/Downloads/app.deb        # what a downloaded installer is, and whether it fits this system
housekeeper install ~/Downloads/app.deb        # install it the way its format intends, after asking
```

`housekeeper sources` shows what was detected:

```text
Ubuntu 26.04.1 LTS (debian, x86_64)

SOURCE                       ID        STATUS
Debian packages              dpkg      available, 1.23.7
Flatpak                      flatpak   available, 1.16.6
Homebrew                     homebrew  not available: Homebrew is not installed
Snap                         snap      available, 2.77.1+ubuntu26.04.2
AppImage                     appimage  available
cargo install                cargo     available
npm (global)                 npm       available
pip (user)                   pip       available
pipx                         pipx      available
uv tools                     uv        available
Installed by hand or script  manual    available
```

`housekeeper list` prints a table on standard output and a summary on standard error:

```text
NAME                VERSION             SOURCE   SIZE
Godot Engine        4.7.2               flatpak  171.8 MB
Visual Studio Code  1.141.0-1791276758  dpkg     1.1 GB

2 shown of 10 found (use --all to include dependencies, libraries, runtimes and components).
```

By default the list keeps what someone chose to install and a person uses: something with an entry in the
application menu or a command on the `PATH`. It hides what came along with it (dependencies, libraries, Flatpak
runtimes, snap bases) and components: packages of the distribution's package manager with neither a menu entry nor a
command, such as fonts, firmware, themes and data. Names come from the menu entry when the source has none
(`Visual Studio Code` for the `code` package). `--all` shows everything. The IDs in the `sources` table are the values
`--source` accepts.

Menu entries are the desktop entries in `applications/` under `$XDG_DATA_HOME` and `$XDG_DATA_DIRS`, the folders
your desktop's menu reads, so an entry a terminal session cannot see (Flatpak and Snap add their folders to
`XDG_DATA_DIRS` at login) is missing from the list too.

### Installed more than once
`housekeeper list --duplicates` groups the apps installed more than once: from several sources (Sublime Merge as a
`.deb` and as a snap), or twice from one (a tool installed with npm under two Node versions). The installs stay
separate rows; `FROM` tells them apart:

```text
APP            NAME           VERSION  SOURCE  SIZE     FROM
Sublime Merge  Sublime Merge  2136     dpkg    28.7 MB
               Sublime Merge  2136     snap    82.4 MB  Snap Store, Snapcrafters (verified), latest/stable
python-dotenv  python-dotenv  1.2.4    pip              pip, Python 3.14
               python-dotenv  1.0.1    pip              pip, Python 3.8
```

Installs are grouped when they share an AppStream ID (from the app's catalog entry in `/usr/share/metainfo`, its
Flatpak ID or its snap's `common-id`), a menu-entry ID, a name or title, or a command. Within one source only
packages of the same name count as two installs, so `vim` and `vim-common` stay apart. A group shows when any of its
installs passes the other filters, with all of its installs. The plain `list` says how many apps are installed
more than once.

### Everything about one item
`housekeeper show` takes an ID from `list --json` or `--duplicates` (`dpkg:code`, `snap:sublime-merge`), or a name or
title, and prints what Housekeeper knows about that one item:

```text
$ housekeeper show dpkg:sublime-merge
Sublime Merge
dpkg:sublime-merge

Summary:    Sublime Merge is a Git Client, from the makers of Sublime Text
Version:    2136
Source:     Debian packages
Known from: dpkg's database, through `dpkg-query --show`
Installed:  installed on purpose, for all users
Kind:       app
Size:       28.7 MB
Commands:   smerge
Launchers:  Sublime Merge (sublime_merge.desktop)
Also as:    Sublime Merge 2136 (snap:sublime-merge)
Same app:   shares the name sublimemerge
Files:      72 files, 28.7 MB, as the source records them (--files lists them)
Needed by:  nothing installed
Removal:    through its package manager
            as root, by Housekeeper's helper: apt-get remove --yes sublime-merge
```

- **Files** come from the package database (`dpkg-query --listfiles`, `rpm -ql`, pacman's database) or pip's `RECORD`
  when the source records them; otherwise they are everything in the item's install folder (Flatpak, Snap, npm,
  pipx, AppImage, hand installs). `--files` lists every one.
- **Needed by** lists the installed packages of the same source that directly depend on it (dpkg, rpm and pacman
  dependencies, Flatpak apps on a runtime, snaps on a base or using its content), up to 10; `--json` has all of them.
  Optional dependencies (Recommends, optdepends) do not count. "not known" means the source does not record
  dependencies.
- **Removal** is how the item would be removed the way its installer intended: its own uninstaller (`rustup self
  uninstall`), its package manager (apt, dnf, zypper, rpm-ostree or pacman for the system's packages; Flatpak, Snap,
  Homebrew, npm, pipx, uv, pip, cargo), its format's convention (an AppImage and the launchers that start it go to the
  Trash), a reviewed recipe for tools installed by their own script (nvm, pyenv, Bun, Deno, SDKMAN!, Volta, Atuin:
  their folder goes to the Trash), or "not known" (hand installs, Homebrew's and Oh My Zsh's own folders). Each step
  says whether it would run as you or as root through Housekeeper's helper, and what blocks it (a package of a
  Silverblue image, a system-wide npm install). For system packages it also lists
  what else would go: `apt-get --simulate remove` and `pacman --remove --print` answer on Debian, Ubuntu and Arch,
  and on Fedora and openSUSE the RPM database names every package that needs it, directly or through others (dnf
  and zypper remove those too, and their own simulation needs root). A refusal from the package manager, or a
  protected package among what would go, blocks the removal. `housekeeper remove` carries the plan out (below).
- **Protected** says why removing the item could break the system, and blocks its removal: dpkg's Essential and
  Protected marks and Priority required, dnf's protected packages (`/etc/dnf/protected.d`, `protected_packages` in
  `dnf.conf`), Arch's `base` metapackage and what it depends on, the C library, init system, shell, core commands and
  package managers, snapd and the system's own snaps, and the running kernel (older kernels next to it are not
  protected).
- **Leftovers** counts the folders and shell lines the item would leave behind, without measuring them (a large
  folder takes seconds); `housekeeper remove --dry-run` measures and lists them (below).
- When a name matches several items, they are listed with their IDs and the command exits with 1; when nothing
  matches, it exits with 2. `--json` prints the same as a document.

### Removing an app
`housekeeper remove` takes the same IDs and names as `show`, prints the removal plan in full with what the item would
leave behind, asks, and then removes it the way its installer intended:

```text
$ housekeeper remove dpkg:housekeeper
housekeeper
dpkg:housekeeper

Removal:    through its package manager
            as root, by Housekeeper's helper: apt-get remove --yes housekeeper
            removes nothing else, says `apt-get --simulate remove`
Leftovers:  /home/me/.local/state/housekeeper (history and state, 8.8 kB; yours: kept unless you choose it)
            /home/me/.cache/housekeeper (cache, 2 B; goes to the Trash with it)

Remove housekeeper and move 1 leftover folder to the Trash? [y/N] y
Removing housekeeper…

done:     as root, by Housekeeper's helper: apt-get remove --yes housekeeper
done:     as you: move /home/me/.cache/housekeeper to the Trash
```

- **Steps that need root** go through Housekeeper's root helper: `pkexec` asks for an administrator's password (in a
  dialog, or on the terminal) each time. Steps in your own scope (pipx, npm, Flatpak, …) run as you.
- **Before anything changes** the plan is made again; if the item's version, its protection or what its removal would
  take changed since you saw the plan, nothing is done. While apt, dnf, zypper or pacman is busy, it waits and says
  who holds the lock.
- **Steps run in order** and stop at the first that fails. Leftovers and startup-file lines go only when every step
  was done.
- `--dry-run` shows the plan and changes nothing. `--yes` skips the question (needed without a terminal).
  `--leftovers caches` (the default) takes only the folders marked "goes to the Trash with it", `none` keeps them all,
  `all` takes your settings and data too. `--lines its-own` (the default) takes out the startup-file lines marked
  "comes out with it", `none` keeps them all, `all` takes every line that can come out on its own. `--json` prints the
  plan with `--dry-run`, otherwise what was done.
- Every removal is written to the history (`housekeeper history`). Exit codes: 0 removed, 1 the name matches several
  items, 2 nothing matches, 3 nothing was changed (blocked, not confirmed, changed since planned, cancelled), 4 a step
  failed.
- **Leftovers** are folders named after the item (its name, AppStream ID or menu-entry ID) in `~/.config`,
  `~/.cache`, `~/.local/share` and `~/.local/state` (or their `XDG_*_HOME` variables), or, for a Flatpak, its
  `~/.var/app/<id>` only (Flatpaks and strictly confined snaps keep their settings in their own folders). A cache that
  nothing else may use "goes to the Trash with it"; everything else (settings and data, which are yours, and any folder
  another installed item or a copy in a project or virtual environment could use, which says so) is kept unless you
  choose it. Folders go to the Trash, never deleted, and only after they are checked again: a folder that became a
  symbolic link, or was replaced, stays where it is. Folders holding installs and folders every program shares
  (`fonts`, `dconf`…) are never listed. Sizes count at most 50,000 files and folders per folder; a bigger one (a
  package manager's cache) shows "at least" its size.
- **Shell** lines are lines in `~/.bashrc`, `~/.profile`, the zsh files, fish's and `environment.d`'s files that
  mention the item's own install folder (nvm's `export NVM_DIR="$HOME/.nvm"`), or that its installer added (Bun's
  `export PATH="$BUN_INSTALL/bin:$PATH"`, as its recipe names them). A line that only puts the item's folder on
  `PATH`, sets a variable to it or loads a file of its, or that its installer added, "comes out with it"; a line that
  does more stays unless you choose it. A line inside an `if`, a loop or a function, one that goes on over several
  lines, and one in Housekeeper's own files (`housekeeper path remove` takes those out) always stays, and says why.
  Each file is copied to `~/.local/state/housekeeper/backups` before a line comes out of it, and a line that changed
  since the plan was made stays:

  ```text
  Shell:      /home/me/.bashrc line 206: export BUN_INSTALL="$HOME/.bun" (sets BUN_INSTALL to its folder: comes out with it)
              /home/me/.bashrc line 207: export PATH="$BUN_INSTALL/bin:$PATH" (its installer added it: comes out with it)
  ```

### What can be updated?
`housekeeper updates` asks each package manager, as you, which installed packages have a newer version: the version
you have, the one available, where it comes from, and whether it fixes a security problem. It reaches the same
repositories and stores `apt update`, `flatpak update` or `npm outdated` would; nothing is installed and nothing about
you is sent.

```text
$ housekeeper updates
NAME      INSTALLED             AVAILABLE                   SOURCE  FROM                                                            NOTE
rsync     3.4.1+ds1-7ubuntu0.3  3.5.2+ds1-2ubuntu0.26.04.1  dpkg    Ubuntu:26.04/resolute-updates, Ubuntu:26.04/resolute-security  security fix
snapd     2.77.1+ubuntu26.04.2  2.78+ubuntu26.04            dpkg    Ubuntu:26.04/resolute-updates
…

Debian packages: 166 updates, against repository data from just now.
102 updates fix security problems.
```

- **apt** fetches its own copy of the package lists into `~/.cache/housekeeper/apt` (the system's lists, which only
  root may refresh, are left alone) and asks what a full upgrade would bring.
- **pacman** does the same with its sync databases in `~/.cache/housekeeper/pacman`, as `checkupdates` does; it needs
  `fakeroot` for that. Refreshing the system's own databases alone would set up a partial upgrade, which Arch forbids.
- **dnf** answers from your own copy of the repository metadata (`~/.cache/libdnf5`, or `/var/tmp` with dnf4),
  refreshed first, and names the packages its security advisories fix.
- **zypper** and **rpm-ostree** can only read what root last fetched, so the result is as old as that. On Fedora
  Silverblue and its siblings it is the new image rpm-ostree last found (`rpm-ostree upgrade --check`, or its automatic
  update policy).
- **Flatpak** asks the remotes of each installation (yours, the system's, and any other) with `flatpak remote-ls
  --updates`; when a remote cannot be reached, it compares against the copy flatpak cached.
- **Snap** asks snapd, which asks the Snap Store, as `snap refresh --list` does.
- **Homebrew** runs each installation's own `brew outdated`, without `brew update`, so it compares against the formula
  and cask data Homebrew fetched last, and says how old that is.
- **npm** runs `npm outdated --global` with the npm of each Node installation that holds global packages (nvm, fnm,
  the system's, your npm prefix).
- **uv tools** and **pipx apps** are looked up on PyPI, and **cargo install** crates in crates.io's index, by
  Housekeeper itself: none of those tools can say what is newer. A package from somewhere else (a Git repository, a
  folder, another index) or pinned to a version (`pipx pin`, `uv tool install 'x==1.2'`) is not looked up, and the
  check says so.
- **Script-installed tools** whose installer Housekeeper knows say their own version, which is compared with the newest
  their project publishes: rustup, Bun, Deno and Homebrew itself.
- **AppImages** are looked up where their own update information says (a `.zsync` file, or one in a GitHub release):
  a build whose checksum differs from your file is newer, as AppImageUpdate decides. For an AppImage that says
  nowhere, `housekeeper update-source <name> --github owner/name` names the GitHub repository whose latest release
  carries it (`--pattern` names its file there, by default the current file's name with the version as `*`); a newer
  release version is then an update. `--clear` forgets it. `housekeeper update` downloads the new build into your
  download folder and checks it against the checksum its publisher gives (GitHub's for the release file, a checksum
  file in the release, or the `.zsync` file's); one that does not match is removed. The new file's install plan is
  then shown, as `housekeeper install` shows it, and once you agree it takes the old copy's place: the old file, its
  menu entry and its icon go to the Trash.
- **Housekeeper itself** is checked too (decisions D76, D77): when the installed Housekeeper is a package (`.deb`,
  `.rpm`, Arch package) or an AppImage kept by Housekeeper, the project's latest GitHub release is asked about, and a
  newer one is listed as an update of Housekeeper with the release's text as "what's new". `housekeeper update
  housekeeper` downloads the release's file for how Housekeeper was installed into your download folder, shows its
  install plan as `housekeeper install` does, and installs it in place of the old one; the program you have open keeps
  running the old version until you start it again. Every release is signed: its `SHA256SUMS` carries a
  [minisign](https://jedisct1.github.io/minisign/) signature, `SHA256SUMS.minisig`, by a key built into Housekeeper
  ([packaging/release/housekeeper-release.pub](packaging/release/housekeeper-release.pub)), and the download is checked
  against the checksum in that signed list. A release without a valid signature is not installed, whatever else it
  carries; the plan says why. To check a download yourself: `minisign -Vm SHA256SUMS -p housekeeper-release.pub`
  (or `rsign verify -p housekeeper-release.pub -x SHA256SUMS.minisig SHA256SUMS`), then `sha256sum -c SHA256SUMS`. A
  Housekeeper installed any other way (the tarball, `cargo install`) is not checked: download the release by hand.
- **Housekeeper's own lookups** use HTTPS only, trust the certificates your system trusts, follow `HTTPS_PROXY`, send
  no account or cookie, and keep each answer in `~/.cache/housekeeper/web` so an unchanged one is not sent again.
  GitHub answers 60 lookups an hour without an account; when that is used up, Housekeeper waits until it resets.
- **Offline**, apt and pacman compare against the copy they fetched last time, or else against the system's own data,
  and say which and how old it is. A source that cannot answer at all is named with the reason; the others still show,
  and so do the other Node installations, Flatpak installations or Homebrew prefixes of a source when one of them
  cannot answer.

Each check is kept for `housekeeper updates --last`.

### Installing updates
`housekeeper update <name>…` installs the updates you name; `--all` takes every update of the system packages,
Flatpak, Snap and Homebrew (npm, uv, pipx, cargo and script-installed tools only when named). It checks for updates,
shows how each would be installed by the rules of its package manager and what the package manager says that takes,
asks, checks again, and then updates one source after another. `--dry-run` stops after showing the plans and changes
nothing.

```text
$ housekeeper update --dry-run rsync firefox
Debian packages: 1 update
  NAME   INSTALLED             AVAILABLE                   NOTE
  rsync  3.4.1+ds1-7ubuntu0.3  3.5.2+ds1-2ubuntu0.26.04.1  security fix
  as root, by Housekeeper's helper: env DEBIAN_FRONTEND=noninteractive apt-get install --only-upgrade --yes -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold rsync=3.5.2+ds1-2ubuntu0.26.04.1
  checked with `apt-get --simulate install --only-upgrade`:
    updates 1 package: rsync 3.4.1+ds1-7ubuntu0.3 → 3.5.2+ds1-2ubuntu0.26.04.1

Snap: 1 update
  NAME     INSTALLED  AVAILABLE  NOTE
  firefox  159.0.1-1  161.0-1
  as root, by Housekeeper's helper: snap refresh firefox

Nothing was changed: this is a dry run.
```

- **apt** and **dnf** install each package at the version the check found, by name. apt and dnf5 say as you what else
  that brings or removes; dnf4 and zypper only tell root.
- **Arch** and **openSUSE Tumbleweed** are updated only as a whole: choosing one package plans the whole system's
  update, and says why. pacman says, against its own copy of the databases, everything that would change.
- **Fedora Silverblue** and other image-based systems get a new image, used after a restart.
- **Flatpak**, **Homebrew** and **npm** update as you; system packages and snaps through Housekeeper's root helper,
  which asks for an administrator's password once per source.
- **uv**, **pipx** and **cargo** update as you with their own command (`uv tool upgrade`, `pipx upgrade`,
  `cargo install` with the features the crate was built with; cargo builds from source, which takes a while), and
  script-installed tools with their own updater (`rustup update`, `bun upgrade`, `deno upgrade`, `brew update`).
- A plan the package manager refuses, or one that would remove a package the system needs, is blocked.
- **Before installing**, the root helper refreshes the system's repository data and asks the package manager again.
  If the update would now remove a package the plan did not show (or, where the plan showed everything a whole-system
  update brings, anything else), it stops and installs nothing; check again with `housekeeper update`. On Ubuntu, an
  update of the NVIDIA drivers may remove the old kernel's modules package: the plan shows it, and it goes only if you
  said yes to that plan.
- **When the package manager tells only root what an update removes** (openSUSE Tumbleweed's `zypper dup`, which
  often replaces one package with another, such as `libcurl-mini4` with `libcurl4`), the plan cannot show it. The root
  helper then stops, names the packages, and Housekeeper prints the command that tries again allowing just those:
  `housekeeper update --all --allow-removal libcurl-mini4-8.23.0-3.1.x86_64`. The desktop app's Activity offers
  "Update again, allowing this…". A protected package is never allowed.
- Each source's update appears in `housekeeper history`, with each package's version before and after.

The exit status is 0 when every update was installed (with `--dry-run`, when every plan could go ahead), 1 when a plan
is blocked, 2 when there is nothing to update or a name has no update, 3 when nothing was changed (you said no, there
is no terminal to ask on and no `--yes`, or the updates changed since they were planned), and 4 when a step failed.

### What's new before updating
`housekeeper notes <name>` shows what is new in an update found by the last check, as plain text, from where the
package manager keeps it:

- **apt:** the package's changelog, as `apt-get changelog` fetches it, cut to the entries newer than the installed
  version.
- **dnf:** the repositories' advisories for it (`dnf advisory info`, `dnf updateinfo info` on dnf4). Many packages,
  and every package from a repository that publishes no advisories, have none.
- **Flatpak:** the release notes in the remote's catalog data that flatpak keeps.
- **Arch** and **openSUSE:** the release notes in the distribution's AppStream catalog, for packages that ship an app:
  Arch's needs `archlinux-appstream-data`; zypper downloads its own with each repository.
- **Snap**, **Homebrew**, **npm** and image-based systems (rpm-ostree) keep no release notes Housekeeper can read.

The exit status is 0 when notes were shown, 1 when the name matches several updates (name one as `source:id`), 2 when
no update has that name, and 3 when there are no notes for it or they could not be read.

### Holding a package back
`housekeeper hold <name>` keeps an item at the version it has, with its package manager's own hold, so every updater
leaves it alone, not only Housekeeper: `apt-mark hold`, `dnf versionlock`, `zypper addlock`, `snap refresh --hold`,
`flatpak mask` or `brew pin`. `housekeeper unhold <name>` releases it. Both show the command first and ask;
`--dry-run` only shows it. System packages and snaps are held through Housekeeper's root helper, Flatpak and Homebrew
as you.

`housekeeper show` says whether an item is held and how (including holds you made yourself), `housekeeper update
--all` leaves held items out, and naming one to `housekeeper update` is refused until it is released.

- **Arch:** packages in `IgnorePkg` in `/etc/pacman.conf` are shown as held, but Housekeeper does not edit that file;
  holding one package back on Arch is a partial upgrade.
- **dnf4** (RHEL and AlmaLinux 9) holds only with its versionlock plugin, `python3-dnf-plugin-versionlock`.
- **Patterns:** a zypper lock or Flatpak mask written as a pattern (`libz*`) holds every package it matches. Releasing a
  Flatpak app removes the masks that cover it, and says so; a zypper pattern lock is left for you to remove.
- **Homebrew** pins formulae only, not casks.

### Leftovers of apps that are gone
`housekeeper leftovers` names apps that are no longer installed but left folders behind: settings, caches, data and
state in your XDG folders (and Flatpak's `~/.var/app`), named after the app. An app is "gone" when an earlier scan saw
it installed (the record in `seen.jsonl`) and the current scan does not find it, and its source was read completely.
It lists each app with when it was last seen and each folder with its size, and changes nothing.

```text
$ housekeeper leftovers
2 apps no longer installed have left 2 folders behind, 116.2 MB in all.

orca (dpkg:orca), last seen installed 5 days ago
  ~/.config/orca  settings, 116.2 MB; yours: kept unless you choose --which all

kimi-gw (manual:/home/me/.local/bin/kimi-gw), last seen installed 6 days ago
  ~/.cache/kimi-gw  cache, 213 B; goes to the Trash with --remove
```

`housekeeper leftovers --remove` moves the caches nothing else uses to the Trash and asks first; `--which all` moves
every folder listed, your settings and data too; `--yes` does not ask; naming an app (`leftovers kimi-gw --remove`)
limits it to that one. Folders go to the Trash, never deleted, and each is checked again just before it moves: the app
must still be gone, no installed app may now name the folder, and it must be the same folder that was listed. One that
fails stays, with the reason. Every app is one `leftovers` entry in `housekeeper history`. Exit codes: 0 listed or a
folder moved, 2 no such app is listed, 3 nothing was changed, 4 a step failed.

- **Matching is by name**, as for any removal: a folder called `orca` may be another app's. That is why settings and
  data are never moved unless you choose them.
- **Only apps a scan saw installed are named.** One removed before Housekeeper ever scanned is not.
- **Housekeeper's own folders** are never listed, whatever is installed.

### Startup apps and default apps
`housekeeper startup` lists what starts when you log in, read from files (nothing is run to ask): the desktop entries in
the XDG autostart folders (`~/.config/autostart` and `/etc/xdg/autostart`, yours replacing the system's of the same
name) and the units your systemd runs for your session (those enabled in `~/.config/systemd/user`, `/etc/systemd/user`
and `/usr/lib/systemd/user`; a masked unit does not start). Each has whether it starts, why not when it does not
(`Hidden=true`, `X-GNOME-Autostart-enabled=false`, `OnlyShowIn`/`NotShowIn` for your desktop, a `TryExec` program that
is not installed), who made the file (you or the system), the item whose package owns the file, and its command. An entry
with no owner was made by you or by a program.

```text
$ housekeeper startup
ID                                    NAME            STARTS  FROM    OWNER                           COMMAND
autostart:dropbox.desktop             Dropbox         yes     you     -                               dropbox start -i
autostart:org.gnome.Software.desktop  GNOME Software  yes     system  Software (dpkg:gnome-software)  /usr/bin/gnome-software --gapplication-service
```

`housekeeper defaults` says which app opens each kind of file and link, as the MIME applications specification reads
`mimeapps.list` (your `~/.config`, the desktop's own `<desktop>-mimeapps.list`, `/etc/xdg`, the data folders) and the
menu's `mimeinfo.cache`: the app now, whether a file chose it or nobody did (then it is the first app that says it opens
the type), the item that app belongs to and the others that could. It lists the types you chose an app for and the
common ones (`text/html`, `x-scheme-handler/https`, `application/pdf`...); `housekeeper defaults text/html` names a
type; `--all` lists every type an app says it opens.

```text
$ housekeeper defaults text/html x-scheme-handler/https
TYPE                    OPENED BY          ITEM                CHOSEN BY                OTHERS
text/html               Brave Web Browser  dpkg:brave-browser  ~/.config/mimeapps.list  Firefox
x-scheme-handler/https  Brave Web Browser  dpkg:brave-browser  ~/.config/mimeapps.list  Firefox
```

`--json` gives the data with a `schema` field.

`housekeeper startup disable autostart:foo.desktop` turns a desktop entry off and `startup enable` turns it on, the way
the autostart specification does it: for an entry of yours, `Hidden=true` is added to your file (and taken out again);
for the system's, you get a copy of it in `~/.config/autostart` with `Hidden=true`, which replaces the system's, and
the system's file is never touched; enabling takes that copy away again. An entry that does not start for another
reason (it is for another desktop, its program is missing) is not changed, and a unit of your systemd is not either
(`systemctl --user disable` does that). `housekeeper defaults set TYPE APP` puts `TYPE=APP;` under `[Default
Applications]` in `~/.config/mimeapps.list`, as `xdg-mime default` does, and takes the app off the type's removed
associations; it says when the app does not list the type among those it opens. `--dry-run` shows the plan, a change
asks first (`--yes` does not), plans again just before, copies the file first and goes into `housekeeper history`;
`housekeeper undo` puts the file back. Exit codes as for `env set`.

### Orphaned dependencies
`housekeeper orphans` lists the packages that were installed to satisfy another package and that nothing needs any more,
as each package manager itself says: apt's `autoremove`, dnf's `repoquery --unneeded`, pacman's unrequired
dependencies, Flatpak's unused runtimes and Homebrew's `autoremove`. Each source's are one removal plan, with the
tool's own simulation of removing exactly those packages where it can give one without root (apt, pacman, and for dnf
the RPM database), and the commands it would run.

```text
$ housekeeper orphans
dpkg: 2 packages nothing needs any more, 2.5 MB (`apt-get --simulate autoremove`)
  libold1  1.0  2.0 MB
  oldtool  2.0  500 kB
  kept: linux-image-6.8.0-45-generic (the running kernel)
  would: as root, by Housekeeper's helper: apt-get remove --yes libold1 oldtool
```

A protected package (the running kernel, a package the system needs) is never in a plan: it is listed as kept. A plan
is blocked, and not carried out, when the tool's simulation would also remove a package it did not list or refuses.
`housekeeper orphans --remove` shows the plan, asks (`--yes` does not), plans again just before and refuses if the list
or the plan changed since it was shown, then removes through the root helper (or as you, for Flatpak and Homebrew); one
`orphans` entry goes to `housekeeper history`. Naming a source (`orphans flatpak --remove`) limits it to that one. To
keep a package, mark it as installed on purpose with its package manager first (`apt-mark manual`); the package
manager then stops listing it. Exit codes as for `leftovers`. dnf's, pacman's, Flatpak's and Homebrew's answers are
read from their documented output and were tested against samples of it, not on those systems.

### Caches
`housekeeper caches` lists what package managers and programs keep downloaded and make again, measured, biggest first:

- **A package manager's own cache**: apt's archives (`/var/cache/apt/archives`), dnf's, zypper's and pacman's, and in
  your home folder npm's (`~/.npm/_cacache`), pip's, pipx's, uv's, cargo's downloaded crates, Homebrew's and Flatpak's.
  All are ticked: what they hold is downloaded again when needed.
- **A folder in `~/.cache` that no installed app is named after** and that no program shares (`fonts`), listed with when
  anything in it was last written. It is ticked only when nothing in it was written for 90 days and it was counted to
  the end. Folders of apps that were removed are in `housekeeper leftovers`, not here.

```text
$ housekeeper caches --limit 3
71 caches take 6.3 GB in all; 4.2 GB of it is ticked, which `housekeeper caches --clean` cleans.

[x] uv  1.6 GB  uv's cache
      ~/.cache/uv
      goes to the Trash
[ ] folder:BraveSoftware  978.9 MB  BraveSoftware; no installed app is named after it, last written just now
      ~/.cache/BraveSoftware
      goes to the Trash
[x] apt  726.4 MB  apt's cache of packages
      /var/cache/apt/archives
      emptied with `apt-get clean` as root, by Housekeeper's helper (asks for your password)
```

`housekeeper caches --clean` cleans the ticked ones after showing what it will do and asking (`--yes` does not ask);
`--which all` cleans every cache listed, and naming caches (`caches npm --clean`, `caches folder:goimports --clean`)
cleans exactly those. The system's tool empties its own cache with its own command (`apt-get clean`, `dnf clean all`,
`zypper clean --all`, `pacman --sync --clean`, which keeps what is installed) through the root helper, which asks for
your administrator's password; everything else goes to the Trash, so the space comes back when the Trash is emptied.
Each folder is checked again just before it moves: it must still be a cache of a package manager or one nothing
installed names, and the same folder. A change of caches is recorded in `housekeeper history` as `caches`. Exit codes as
for `leftovers`. Image-based systems (Silverblue, MicroOS) have no system cache listed.

### Where the disk goes
`housekeeper storage` measures what each installed item takes: its own files, as its source reports them (npm, cargo and
uv report none, which shows as `-`, not `0 B`), and the folders named after it in your settings, cache, data and state
folders, found by the same rules as an item's leftovers. It prints the total, each source's share and the 20 biggest
items; `--limit N` and `--all` change how many, and `--folders` lists the folders under each item.

```text
$ housekeeper storage --limit 2 --folders
Installed items take 26.4 GB in their own files and 5.8 GB in the folders named after them (settings, caches and data): 32.2 GB in all.
Of the own files, 9.5 GB are the apps and tools `housekeeper list` shows (the size the desktop app's sidebar and Installed add up) and 16.8 GB are libraries, runtimes and other components.

SOURCE           ITEMS  INSTALLED  FOLDERS   TOTAL
Debian packages  2136   14.2 GB    3.2 GB    17.3 GB
…
ITEM                INSTALLED  FOLDERS  TOTAL   LAST SIGN OF USE          ID
Visual Studio Code  1.1 GB     2.0 GB   3.1 GB  2026-12-07 (its folders)  dpkg:code
kf6-core24          1.7 GB     -        1.7 GB  -                         snap:kf6-core24

Visual Studio Code (dpkg:code)
  ~/.config/Code  settings, 2.0 GB
  ~/.cache/Code  cache, 456.5 kB
```

- **Two sizes, one total.** The total counts every installed item, libraries, runtimes and components included. The
  desktop app's sidebar, Home and Installed add up only the own files of the apps and tools they list, which is the
  "9.5 GB are the apps and tools" part of the second line; the rest of the own files is what those apps need.
- **Only folders named after an item** are counted. The rest of your cache and data folders belongs to no item
  Housekeeper can name; cleaning them is for a later release.
- **A folder two items name** (the same app from a `.deb` and a snap) is in the total of each, and once in the totals
  and in the first item's source.
- **A very large folder** is counted up to 500,000 files and then reported as "at least" its size.
- **Last sign of use** is the latest write in an item's own folders (not a folder two items share, and only one counted
  to the end), or the last time the item opened a document, from `~/.local/share/recently-used.xbel`, whichever is
  later; `housekeeper show` has the same line, and the desktop app shows it in Storage and in an item's details. Linux
  keeps no "last launched", so it is a sign and nothing more: `-` means there is no sign, not that the item is
  unused, and Housekeeper never offers to remove anything because of it.
- **It changes nothing.** A measurement takes a few seconds, and is kept for `--last`; `--json` prints it whole.

### What Housekeeper keeps
Housekeeper keeps its records in `~/.local/state/housekeeper` (or `$XDG_STATE_HOME/housekeeper`) and the rest in
`~/.cache/housekeeper` (or `$XDG_CACHE_HOME/housekeeper`), and nothing leaves the computer:

- `history.jsonl`: every change it carried out or tried, with each step and how it went. `housekeeper history` lists
  them (`--json` prints them whole), numbered as `housekeeper undo` takes them.
- `backups/`: a copy of every file a change to your environment or a removal changed, made just before (readable only
  by you). `housekeeper undo` puts back those of a change to the environment; deleting one means the change it was
  made for can no longer be undone.
- `environment.json`: the variables, aliases and `PATH` folders you set with Housekeeper, from which it writes its
  own startup files, with what each of those files held when it last wrote it.
- `seen.jsonl`: every item a scan found (its ID, name, AppStream and menu-entry IDs) with when it was first and last
  seen. Each `list` or `show` refreshes it. An item that is no longer installed stays with its last date, so that the
  folders it left behind can still be named after it was removed some other way; one not seen for a year is dropped.
- `scan.json`: the last scan of every source, which the desktop app shows at once when it starts while it scans
  again. Each `list` (without `--source`) or `show` replaces it, and so does the app's own scan. Nothing that changes
  the system uses it; deleting it is harmless.
- `storage.json`: the last `housekeeper storage`, shown again by `--last`; deleting it is harmless.
- `updates.json`: the last `housekeeper updates`, shown again by `--last`. Next to it, `apt/` or `pacman/` hold the
  copy of the repository data the check compared against; deleting them only means the next check fetches it whole.

The desktop app's own settings (theme, which sources Installed shows, whether components show) stay in the folder its
web view keeps, `~/.local/share/io.github.mhsiddiqui.housekeeper`; deleting it only resets them.

### Who installed this?
`housekeeper who` takes a command on your `PATH` or a path to a file, follows its symlinks, and names the source
and package it belongs to, with the evidence:

```text
$ housekeeper who vim
/usr/bin/vim → /etc/alternatives/vim → /usr/bin/vim.basic
Owner:   Debian packages · vim 2:9.1.2141-1ubuntu4.10 (installed on purpose, for all users)
Because: Debian packages lists /usr/bin/vim.basic as a file of vim
```

The evidence is one of: the package manager lists the file (`dpkg-query --search`, `rpm -qf`, `pacman -Qo`), the
file is inside a package's install folder (a pipx venv, an npm package, an `/opt` folder, nvm…), or it is inside a
folder a source installs into (`/snap`, Flatpak exports…). When a command exists more than once on the `PATH`, the
others are shown as `Hidden:` behind the one that runs. `--json` prints the same as a document.

It exits with 0 when an owner is found, 1 when the file exists but nothing on the machine accounts for it (copied
by hand or by a script, outside the folders Housekeeper reads), and 2 when there is no such command or file.

### Environment variables, PATH and aliases
`housekeeper env` reads the startup files of your shells (bash, zsh, sh and fish) and of the apps started from the
menu (`/etc/environment` and `environment.d`), in the order each reads them, and lists every variable, `PATH` change
and alias they set: the file and line, the line that loads that file (`. "$HOME/.cargo/env"`), which shells or apps
read it, and the installed app or known tool that added it.

```text
$ housekeeper env PATH
PATH
CHANGE                     FOR               SET IN                               NOTE         ADDED BY
~/.cargo/bin at the front  bash, sh (login)  ~/.cargo/env:9 (from ~/.profile:27)  conditional  rustup
~/.bun/bin at the front    bash              ~/.bashrc:207 (from ~/.profile:15)                Bun
/snap/bin at the end       menu apps         /usr/lib/environment.d/990-snapd.conf:1

This session's PATH, folder by folder: `housekeeper path`.
```

The files are read, never run. A value that only running the line would tell (`$(…)`, a variable no file sets) is
shown as written and marked `computed`; a line inside `if`, `case`, a loop or a function, or after `&&`, is marked
`conditional`; `eval "$(tool init)"` and the like are listed under the commands that may set more. Values of variables
whose names look like secrets (`*_KEY`, or holding `TOKEN`, `SECRET` or `PASSWORD`) are never shown, nor are the lines
that set them, in the tables or in `--json`. `housekeeper env NAME` shows only what sets that variable or alias, then
its value in this session and for the apps started from the menu (as their session manager gives it), and exits with
2 when no file sets it. Without a name, it ends with the variables this session and the menu apps have that no
startup file read sets (the terminal, the login or a program set them).

`housekeeper path` shows the `PATH` of this session, folder by folder, with the line that adds each, beside the
`PATH` its shell works out from its startup files in order (a terminal's shell starts from what the menu apps get). It
notes a folder listed again (only the first counts, compared by real path, so `/bin` after `/usr/bin` is the same),
one that does not exist, one no line read adds, and one the files add that this session lacks; then the lines that
may change it in ways only running them would tell (`eval "$(pyenv init -)"`, a function that changes `PATH` when
called). `--shell bash-login|bash|zsh-login|zsh|sh|fish|menu` picks another shell, or the apps started from the menu.

```text
$ housekeeper path
PATH of this session (the terminal Housekeeper runs in)
#   FOLDER          SET IN              NOTE                           ADDED BY
1   ~/.bun/bin      ~/.bashrc:207                                      Bun
2   ~/.local/bin    ~/.bashrc:228
3   ~/.pyenv/shims                      added by no line read
4   ~/.local/bin    ~/.bashrc:228       same folder as #2: never used
5   /usr/local/bin  /etc/environment:1
…
```

`housekeeper which NAME` says what runs for a command: its aliases in your shells' startup files, then the program on
the `PATH` that runs, the copies behind it, and who installed each, as `housekeeper who` says. It exits with 2 when no
alias and no program has that name.

#### Changing them
`housekeeper env set NAME VALUE` sets a variable, `env unset NAME` takes it away; `alias set NAME COMMAND` and
`alias unset NAME` do the same for an alias (an abbreviation in fish); `path add FOLDER` puts a folder at the front of
`PATH` (`--end` at the end), `path move FOLDER --front|--end` moves it there and out of your other lines, and `path
remove FOLDER` takes it off. Each shows the lines it would write, change or take out, file by file, asks, checks
again, then changes the files as you:

```text
$ housekeeper env set EDITOR nvim
Set EDITOR to nvim

~/.bashrc:42
  - export EDITOR=vim
  + export EDITOR='nvim'

Plan:       as you: change line 42 of /home/ana/.bashrc
            each step that changes a file keeps a copy of it first, which `housekeeper undo` puts back
            note: shells started from now on get it; those open now keep what they have
```

A line of yours that sets the variable, alias or folder plainly (on a line of its own, not under a condition, its
value written out) is changed where it is. Anything new goes into Housekeeper's own files, which it writes whole:
`~/.config/housekeeper/env.sh` for bash and zsh, loaded by one line it adds once to `~/.bashrc` and `.zshrc`; fish's
`~/.config/fish/conf.d/housekeeper.fish`; and `~/.config/environment.d/60-housekeeper.conf` for the apps started from
the menu, which read it at your next login. `--for shells`, `--for menu` or `--for everywhere` (the default for
something new) says who gets it. If you edit Housekeeper's files by hand, it stops writing them until you move your
lines to your own files. Files outside your home folder (`/etc/environment`, `/etc/profile.d`) are never changed, and
a variable whose name looks like a secret is never written to a file (see Secrets below).

Every file is copied to `~/.local/state/housekeeper/backups` just before it changes. `housekeeper undo` undoes the
latest change to the environment by putting those copies back; `housekeeper undo N` undoes change `N` of
`housekeeper history` (undoing an undo puts the change back). It refuses when a file changed since, since putting the
copy back would lose that.

#### Suggested fixes
`housekeeper env fix` lists what the startup files set that likely does not do what you expect, each with an ID and
the change that fixes it; `housekeeper env fix ID` shows that change's plan, asks and makes it like `env set` (so
`housekeeper undo` takes it back):

- **Only bash gets it:** a variable or alias your bash files set, while your shell is zsh (`$SHELL`). The fix gives it
  to every shell through Housekeeper's file, which `.zshrc` then loads; your bash lines stay. Variables only bash uses
  (`HIST*`, `PS1`, `PROMPT_COMMAND`…) are left out.
- **The menu apps lack it:** `JAVA_HOME`, `ANDROID_HOME`, `GOPATH` and other variables development tools look for, set
  for the shells only, so an IDE started from the menu does not see them. The fix copies the value into the
  `environment.d` file, for your next login.
- **A global `LD_LIBRARY_PATH`:** every program then loads libraries from its folders first, which can break programs
  built for other versions. The fix takes it out of your lines.
- **`PATH` folders:** a folder put on `PATH` again where an earlier copy already is (taken out of the lines whose copy
  never counts for any shell that reads them), and one that does not exist or is a file (taken off `PATH`).
- **Aliases:** one named like a program on `PATH` that runs something else (`alias cat=batcat` hides `/usr/bin/cat`
  when you type it; the fix unsets it), and one that runs `fgrep` or `egrep`, which GNU grep calls obsolescent (the fix
  writes `grep -F` or `grep -E`).
- **Secrets in plain text:** a line of yours that writes out the value of a variable whose name looks like a secret.
  The fix moves the value into the keyring and takes the line out (see Secrets below).

```text
$ housekeeper env fix
menu-lacks:variable:JAVA_HOME
Found:      apps started from the menu (an IDE, an editor) do not get JAVA_HOME, which development tools look for; only shells set it
Lines:      ~/.bashrc:232
Fix:        Give the apps started from the menu JAVA_HOME

repeated:path:/home/ana/.local/bin
Found:      ~/.local/bin is put on PATH again where an earlier copy already is, so it never counts
Lines:      ~/.bashrc:133, ~/.bashrc:201
Fix:        Take the repeats of /home/ana/.local/bin off PATH
…
```

A fix is offered only when a line in your home folder is involved; one whose plan is blocked (its line is computed or
runs under a condition) says why. `--json` prints the list, or with an ID and `--dry-run`, the plan.

#### Secrets
A variable whose name looks like a secret (`*_KEY`, or holding `TOKEN`, `SECRET` or `PASSWORD`) is never written to a
file: its value goes into the system keyring, through libsecret's `secret-tool` (GNOME Keyring, KWallet, KeePassXC;
Debian and Ubuntu have it in `libsecret-tools`). `housekeeper env set GITHUB_TOKEN` without a value asks for it and
does not show what you type, or reads it from standard input (then with `--yes`), so it stays out of your shell's
history. Housekeeper's files read it from the keyring as each shell starts and set it only when the keyring answers:
a shell where the keyring is locked or cannot be reached (an SSH login, often) does not get it. Lines of yours that
set it are taken out. The apps started from the menu cannot get a secret, since their file cannot run a command. The
value never shows in a plan, its JSON or `housekeeper history`, and lines that hold one are shown without it.
`housekeeper env unset` takes the line out and leaves the value in the keyring, so `housekeeper undo` gives it back; a
passwords app deletes it. A secret already written in a line of yours is a suggested fix:

```text
$ housekeeper env fix plain-secret:variable:GITHUB_TOKEN
…
Move GITHUB_TOKEN into the keyring

~/.bashrc:2
  - export GITHUB_TOKEN=…

~/.config/housekeeper/env.sh
  + GITHUB_TOKEN="$(secret-tool lookup application housekeeper variable GITHUB_TOKEN 2>/dev/null)" && export GITHUB_TOKEN || unset GITHUB_TOKEN
…
Plan:       as you: keep GITHUB_TOKEN's value in the keyring: secret-tool store '--label=GITHUB_TOKEN, an environment variable set with Housekeeper' application housekeeper variable GITHUB_TOKEN
            as you: take line 2 out of /home/ana/.bashrc
            …
```

#### In the desktop app
The desktop app's Environment view shows the same: each variable and alias with where it is set, which shells or
apps read it and who added it; each shell's `PATH` in order, with the folders that are missing, repeated or not given
to the running apps yet; what runs for a command; and the suggested fixes. Setting a variable or an alias, putting a
folder on `PATH` or moving it to the front or the end, taking one out, and each fix show the lines they would change,
file by file, before anything changes, then run in Activity. History offers undoing each change to the environment.
A secret's value is hidden as you type it and goes into the keyring, as with `env set`.

### What is this file?
`housekeeper inspect` takes a file you downloaded and says what it is, what is inside, whether it is made for this
system and how it would be installed, before anything installs it. It knows `.deb`, `.rpm`, Arch packages
(`.pkg.tar.zst`), `.flatpakref`, Flatpak bundles, `.snap`, AppImages, archives (`.tar.*`, `.zip`), scripts and `.run`
programs, by their name and their first bytes, so a renamed file is still told apart. It reads the package's name,
version and processor from the file or with the format's own tool where the system has it (`dpkg-deb`, `rpm`,
`bsdtar`, `unsquashfs`); it never runs or unpacks the file.

```text
$ housekeeper inspect ~/Downloads/cowsay.rpm
/home/me/Downloads/cowsay.rpm
Format:    RPM package
Told by:   RPM's lead (`ED AB EE DB`), marked as a binary package
SHA-256:   5c4b7e9f0e0d1f3a2b6c8d9e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c
Package:   cowsay 3.8.4-3.fc43
Source:    RPM packages
Fits:      yes
Install:   as root, by Housekeeper's helper: dnf install --assumeyes /home/me/Downloads/cowsay.rpm
           checked with the RPM database (`rpm -U --test`):
             installs 1 package: cowsay 3.8.4-3.fc43
             needs from the repositories 8 requirements: /usr/bin/perl, perl(Cwd), perl(File::Basename), …
```

For a file that fits, the plan is the one its format calls for: the distribution's package tool for `.deb`, `.rpm` and
Arch packages (as root, through Housekeeper's helper; on Silverblue `rpm-ostree install`, after a restart),
`flatpak install --user` for Flatpak files, and `snap install` for snaps, also through the helper: with the store's
`.assert` file next to it (as `snap download` saves it) it is acknowledged first, without one only `--dangerous`
installs it, which the plan flags. The package manager is asked, without root, what would come with it: apt and pacman
name every package, the RPM database names what the repositories must supply. The plan also says which installed
version it would replace.
An AppImage is kept in `~/Applications` with a menu entry and its icon (below). Archives, scripts and `.run` programs
are not installed: the plan says why (nothing in them records where their files go, so nothing could remove them) and
what to do instead. `SHA-256` is the file's checksum, to compare with the one its publisher gives.

It exits with 0 when the file fits and nothing blocks installing it, 1 when it does not fit (another distribution's
package, a `.snap` without snapd, a program built for another processor) or the package manager refuses (a conflict,
a newer version installed) or it would remove a protected package, and 2 when there is no such file or Housekeeper
does not know its format. `--json` prints the same as a document, with the plan as `install`.

### Installing a downloaded file
`housekeeper install` shows what `inspect` shows, asks, and then carries the plan out:

```text
$ housekeeper install ~/Downloads/cowsay.rpm
…
Install cowsay? [y/N] y
Installing cowsay…

done:     as root, by Housekeeper's helper: dnf install --assumeyes /home/me/Downloads/cowsay.rpm
```

- A file that does not fit, or whose plan is blocked, is not installed. Without a terminal to ask on it needs `--yes`.
- Just before acting, the file is inspected again: if its checksum, whether it fits or its plan changed since you
  saw it, nothing is installed.
- A package file is installed by the root helper from its own copy, in a folder only root can change, and only when
  the copy has the checksum the inspection showed, so a file swapped after you reviewed it is never installed. zypper
  installs a package nobody signed only with `--allow-unsigned-rpm`, which the plan says before you are asked.
- Flatpak files are installed as you, and Flatpak asks for a password itself when it needs one. Snap files are
  installed by the root helper, like package files.
- An AppImage is installed as you: moved into `~/Applications`, made executable, and given a menu entry made from the
  one it carries (`~/.local/share/applications/appimage-<name>.desktop`), with its icon taken out of it into
  `~/.local/share/icons/appimage/<name>`. That needs `unsquashfs`, from squashfs-tools, which the packages recommend.
  An AppImage whose files are in a DwarFS image (as uruntime builds them, the "anylinux" AppImages among them) cannot
  be read that way: after you confirm, Housekeeper runs the AppImage's own `--appimage-extract .DirIcon` once to take
  out its icon, and the plan says so first. When no icon can be had, the entry uses your desktop's generic one.
  Nothing already there is replaced, and other copies of the app stay where they are; `housekeeper remove` takes the
  AppImage, its entry and its icon away together.
- Archives, scripts and `.run` programs are refused with an explanation: unpack an archive yourself and follow its
  instructions, read a script before you run it, look for an installer program's own uninstaller. What a script
  installs is found afterwards when Housekeeper knows the tool (rustup, nvm, Homebrew…); other scripts you run yourself,
  and what they install is listed as installed by hand when it lands in a folder Housekeeper looks at.
- Every install is written to the history (`housekeeper history`). Exit codes: 0 installed, 2 no such file or an
  unknown format, 3 nothing was changed (it does not fit, has no plan, is blocked, you declined, or it changed since it
  was inspected), 4 a step failed. `--json` prints what was done, as the history keeps it.

### JSON output
`housekeeper list --json` prints one document with the machine (`system`), every source's outcome (`sources`, with
`state` `ok`, `unavailable` or `failed`, and any warnings), every package (`packages`: source, id, name, title,
version, summary, kind (`app`, `runtime`, `library`, `component` or `unknown`), install reason, scope, size, install
time, origin, location, commands, launchers with their id, name, icon, file and program, icon, AppStream IDs as
`app_ids`, and `protected`: why removing it could break the system, or `null`), the apps installed more than once
(`groups`: name, the installs' `source:id` keys, and what they share) and problems that belong to no one source
(`warnings`, left out when empty). The `schema` field is `2` (it was `1` while `protected` was `true` or `false`); it
changes when a field is removed or changes meaning. Filters apply to `packages` only, except with `--duplicates`,
which keeps the groups it shows and their installs.

### When a source is missing or fails
- **not available** in `housekeeper sources` means the tool is not on this machine (or, for Snap, snapd is not
  running). That source is skipped.
- **warning: could not read …** after `housekeeper list` means a source was found but failed, for example a package
  manager that did not answer within 60 seconds. The other sources are still listed.
- **warning: Installed by hand or script: could not ask …** means the package manager could not say which entries of
  `/opt` and `/usr/local/bin` it owns; those entries are left out rather than listed twice.

## Privacy and safety
- **Changes only what you approve.** `list`, `show`, `who`, `inspect`, `env`, `path`, `which`, `history` and
  `remove --dry-run` only read the system: package databases, metadata files, startup files and the package managers'
  and session manager's query commands, each with a timeout.
  `housekeeper remove`, `install`, `update`, `hold` and `unhold` are the commands that change the system;
  `env set` and `unset`, `alias set` and `unset`, `path add`, `move` and `remove`, and `undo` change your startup
  files; and in the desktop app also a new icon for an app. They show the plan first, ask (unless `--yes`), check the
  plan again just before acting, and run the steps the way the item's installer (or the file's format) intends.
- **Root only when a step needs it.** Run Housekeeper as yourself. A step that needs root goes through its root
  helper, which `pkexec` starts after asking for an administrator's password, every time. The helper takes one
  request, removes only installed packages through the system's own package tool, installs only its own copy of a
  package file that still has the checksum you reviewed, or moves a file outside every home folder to root's Trash; it
  does nothing else.
- **Housekeeper deletes nothing itself.** Packages are removed by their own tool (apt, dnf, Flatpak, npm…), and
  leftover folders and AppImages go to the Trash, where you can restore them. Housekeeper writes only its own files in
  `~/.local/state/housekeeper` (the history of every change and the record of items each scan saw) and
  `~/.cache/housekeeper` (the last scan); and, while it installs a package file, the root helper's copy of it in
  `/var/cache/housekeeper`, removed afterwards. Besides these, it writes what a plan you reviewed says: an AppImage's
  menu entry and icon, or a copy of an app's menu entry with the icon you chose in `~/.local/share/applications`, and
  that image in `~/.local/share/icons/housekeeper`; for a change to your environment, its own startup files, the
  lines of yours the plan showed and a secret's value in your keyring (never in a file), and for a removal, the lines
  of your startup files you chose, each file copied first (undoing a change removes a file it created, after copying
  it too).
- **No account, no telemetry, and the network only when you ask.** Housekeeper has no account and sends nothing about
  your computer anywhere. Listing, showing, planning, removing and changing your environment need no network. It
  reaches the network only for what you ask: `housekeeper updates` and the desktop app's Updates view (the package
  tools it runs, such as apt, dnf and Flatpak, talk to their own repositories; for tools installed with pip, uv,
  pipx, cargo or from a downloaded file, and for Housekeeper itself, Housekeeper asks PyPI, the crates.io index, GitHub's
  releases or the address an AppImage's update information names), reading what is new in an update, and updating (which may download
  a new AppImage). Its own lookups are HTTPS GET requests that name no more than the project they ask about, and it
  identifies itself as `housekeeper` with its address in the request's user agent.

## Supported distributions
Every release is installed, run and removed on these, for x86_64 and aarch64, before it is published:

Debian (stable, oldstable) · Ubuntu 22.04, 24.04 and the latest release · Fedora (latest) · AlmaLinux 9 and 10 ·
openSUSE Leap and Tumbleweed · Arch Linux (x86_64 only) · Fedora Silverblue (tarball, x86_64 only).

Derivatives work through `ID_LIKE` in `/etc/os-release` (Linux Mint, Pop!_OS, Rocky Linux, EndeavourOS, Manjaro,
CachyOS…). On a distribution none of the package managers claims, Housekeeper uses whichever of dpkg, rpm or pacman
is installed, and every other source works as usual.

## Build from source
You need Rust 1.85 or newer.

```sh
git clone https://github.com/mhsiddiqui/housekeeper.git
cd housekeeper
cargo build --release -p housekeeper-cli
./target/release/housekeeper list
```

`scripts/build-desktop.sh` then `scripts/package.sh` build the same packages and AppImage as a release (they need
the `x86_64-unknown-linux-musl` Rust target, the musl C compiler (`musl-tools` on Debian and Ubuntu),
[nfpm](https://nfpm.goreleaser.com), and what the desktop app needs below). Running the checks and contributing are
described in [CONTRIBUTING.md](CONTRIBUTING.md).

To build only the desktop app you need Rust 1.92 or newer, Node.js 22 and WebKitGTK's development files
(`sudo apt install libwebkit2gtk-4.1-dev librsvg2-dev` on Debian and Ubuntu):

```sh
cd crates/desktop
npm ci
npm run tauri build -- --no-bundle
./src-tauri/target/release/housekeeper-desktop
```

The desktop app opens on the list of everything installed, the same as `housekeeper list`: search, filters by source,
sorting by any column (click its header; again to turn it around), and the details of each item. It shows the last
scan at once and scans again in the background, naming the sources whose package database changed since. "Remove…" in
an item's details shows the same plan as `housekeeper remove --dry-run` (steps, what else would go, leftover folders and
startup-file lines to tick), and "Install from file" takes a file you drop on the window or choose with "Choose a
file…" from anywhere on the computer, as `housekeeper inspect` and `install` would. "Change icon…" in an item's
details gives the app's menu entry an image you choose (PNG or SVG): a copy of its entry with that icon goes into
`~/.local/share/applications`, which menus read first, and "Restore original icon" moves that copy and the image to
the Trash again; removing the
app takes them too. Updates shows the last update check at once and checks again only when you ask ("Check now"); you
can read what is new in an update, then update chosen items, one, or all ("Update all" takes the package managers that
keep holds, as `housekeeper update --all` does), after the same review `housekeeper update` shows. A new build of an
AppImage is downloaded first; Activity then offers its install review, and installing it replaces the old copy. An
item's details offer "Hold at this version…" or "Release hold…" where its package manager keeps holds. Changes run one
at a time; Activity follows them and History lists every change made so far, with each updated package's versions.
Storage shows where the disk goes, as `housekeeper storage` does (the last result at once, measured again in the
background); Cleanup lists the leftovers of apps that are gone, the caches and the orphaned dependencies, each with its
own ticks and a review before anything is queued (`housekeeper leftovers`, `caches` and `orphans`); and Startup &
defaults lists what starts at login and which app opens each kind of file, and turns an entry off or on or chooses
another app after a review (`housekeeper startup` and `defaults`). History offers "Undo" for those changes too.
Steps that need root use the
root helper that Housekeeper's packages install (`/usr/lib/housekeeper/housekeeper-helper`); without it, those steps
fail and say so, and the app warns before you start one. On first start it says what it found on this computer and
whether that helper is ready. Settings has the theme (follow the system, dark or light) and which sources Installed
shows; Help & about has the keyboard shortcuts (`?` anywhere), the command line, this computer's sources and where
Housekeeper keeps its files.

## Roadmap
The [build plan](docs/planning/plan.md) has the details. Done: the inventory, identity and ownership (`who`, `show`,
duplicates), removal planning (the way each installer intended, simulated, protected packages blocked, leftovers
listed), removing safely (`housekeeper remove`: a root helper started through polkit, an operation queue that waits
for busy package managers, leftovers moved to the Trash, a history), installing downloaded files (`housekeeper
inspect`, `housekeeper install`: package, Flatpak and Snap files and AppImages; archives and scripts refused with why),
and the desktop app, packaged with the command line, as an AppImage and for the AUR (v1); updates and holds, from
the command line and the desktop app; and every variable, PATH change and alias the startup files set, with each
shell's PATH and what runs for a command (`housekeeper env`, `path`, `which`), changing them with a copy of every file
and undo (`env set`, `alias set`, `path add`, `undo`), taking an app's lines out when it is removed, and suggested
fixes (`env fix`), with the desktop app's Environment view, and secrets kept in the system keyring; and, from
Housekeeping, where the disk goes (`housekeeper storage`), the leftovers of apps that are gone (`housekeeper leftovers`),
caches (`housekeeper caches`), orphaned dependencies (`housekeeper orphans`), what starts at login and which app opens
what (`housekeeper startup`, `defaults`) and each item's last sign of use, with the desktop app's views for them. Next: discovery.

## Documentation
All documentation lives in [docs/](docs/README.md), grouped by section:

- **Product**: [spec](docs/product/spec.md), [interactive mockup](docs/design/mockup/index.html) (open in a browser).
- **Architecture**: [overview and decisions](docs/architecture/README.md),
  [illustrated guide](docs/architecture/guide.html) (how to add a distribution or operating system).
- **Planning**: [build plan](docs/planning/plan.md), phases and chunks with status.
- **Development**: [contributing](CONTRIBUTING.md), [releasing](docs/development/releasing.md).
- **History**: [change records](docs/changes/README.md) (one per change), [changelog](CHANGELOG.md) (per release).

Working on the code with an AI agent? It follows [AGENTS.md](AGENTS.md).

## Contributing
Bug reports and pull requests are welcome on [GitHub](https://github.com/mhsiddiqui/housekeeper/issues). When
something is listed wrongly, missing, or shown twice, the output of `housekeeper sources` and your distribution's
`/etc/os-release` help a lot. How to work on the code is in [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence
Copyright (C) 2026 Muhammad Hassan Siddiqi.

Housekeeper is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License](LICENSE) as published by the Free Software Foundation, either version 3 of the License,
or (at your option) any later version (`GPL-3.0-or-later`). Anyone who distributes Housekeeper, modified or not, must
make the source available under the same licence.
