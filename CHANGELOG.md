# Changelog

All notable changes to Housekeeper. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
the project uses [Semantic Versioning](https://semver.org/).

## Unreleased

## 0.10.0 (2026-12-14)

Profiles of the environment, an update that installs and restarts by itself, and Startup & defaults removed.

### Added
- Profiles of the environment. Make a profile (Work, a client, a project), put variables, aliases and PATH folders in it,
  and use it when you need them: while it is in use its values replace the default's, and when you stop, the default
  comes back. Nothing in your files changes until you use the profile; each switch is reviewed like every other
  change to the environment and can be undone from Activity. Secrets in a profile go into the keyring. In the desktop
  app, Environment has a Profiles section with a card for the default and each profile and an editor for the one
  you open; on the command line, `housekeeper profile` and the `--profile` option of `env set`, `env unset`,
  `alias set`, `alias unset`, `path add` and `path remove`.

### Removed
- Startup & defaults is gone: the desktop view, the "Starts at login" card on Home and the `housekeeper startup` and
  `housekeeper defaults` commands (turning an autostart entry off, choosing the app that opens a type). Earlier changes
  of those kinds stay in Activity as "Earlier" entries and can no longer be undone.

### Changed
- Desktop app: Environment no longer reads the startup files every time you open it. It keeps its last result, shows
  it at once with "Checked N ago", and reads again after a change to the environment, when you press Read again, or
  after ten minutes. Home shares the same result.
- Desktop app: updating Housekeeper now ends with "Install and restart". When the new version is downloaded, a window
  offers to install it, shows how the install goes, and starts the new version by itself when it is done (it waits for
  other changes that are running). It used to ask you to close and open Housekeeper by hand.
- Files an update downloads (Housekeeper's own and an AppImage's) now go to a folder of Housekeeper's own in the cache
  instead of `~/Downloads`, and are removed once installed.

## 0.9.2 (2026-12-14)

A faster Check for updates in Help & about, and Storage and Cleanup that no longer reload every time.

### Changed
- Desktop app: "Check for updates" in Help & about now looks only at Housekeeper's own releases, so it takes about a
  second instead of asking every package manager, and says so. "Update Housekeeper…" no longer checks everything else
  first. When Housekeeper was not installed as a package or an AppImage it keeps (a tarball, `cargo install`), the card
  says it cannot tell instead of "no newer version".
- Desktop app: Storage and Cleanup no longer start loading every time you open them. They keep their last result while
  you use other views, show it at once, and read it again only after a change, when you press Refresh or Measure again,
  or when it is older than ten minutes. Cleanup says how old each list is.

## 0.9.1 (2026-12-13)

Updating Housekeeper from the app no longer loses the update when you close the app before installing it.

### Fixed
- Updating Housekeeper (or an AppImage) from the app only downloaded the new file: installing it was a second step in
  Activity, and closing the app before that step lost it, leaving the old version and no update offered. The update now
  stays offered until the new file is installed, and the install review opens as soon as the download is done.

## 0.9.0 (2026-12-10)

Open installers with Housekeeper from your file manager, one Activity view, and an About card with a check for updates.

### Changed
- Desktop app: Activity and History are one view, Activity. It lists what is running or waiting for you first, then every
  past change with its steps and Undo, so a change no longer shows up in two places.

### Added
- Desktop app: Help & about starts with an About Housekeeper card: the version, a Check for updates button, and an
  "Update Housekeeper…" button when a newer version is found.
- Housekeeper is offered under "Open with" for installers in your file manager: `.deb`, `.rpm`, `.flatpak`, `.flatpakref`,
  `.snap` and AppImages. Choosing it opens the desktop app on Install from file with that file reviewed, exactly as if
  you had dropped it; nothing is installed until you choose Install. It is only listed, never made the default. Arch's
  `.pkg.tar.zst` is not offered: it has no file type of its own.
- The desktop app opens one window at a time: starting it again (an "Open with" while it is open) shows the file in the
  window that is open, and brings that window forward.

### Fixed
- Desktop app, Storage: the notes under the tables no longer touch the table above them.

## 0.8.0 (2026-12-09)

Home, self-update, signed releases, tidier desktop tables, and the AppImage icon fix.

### Fixed
- An AppImage removed after changing its icon left its extracted icon folder behind, and installing it again was blocked
  ("…/icons/appimage/<name> is there already"). Removing now takes that folder too, and installing moves such a leftover to
  the Trash instead of stopping.

### Changed
- Desktop app: Updates lists the updates of apps and puts libraries and components behind "Show libraries and components",
  with "Security fixes only"; the Startup table has fewer columns and lists your entries first; Environment shows the
  settings of your own startup files and keeps the system's behind "Show the system's files".
- The disk figures now say what they count: `housekeeper storage` and the desktop app's Storage view split the own files into
  the apps and tools the list shows and the libraries, runtimes and components they need; the sidebar, Home and
  Installed say "own files". The stored storage result is measured again once (its format gained a field).

### Security
- Releases are signed: `SHA256SUMS` carries a minisign signature (`SHA256SUMS.minisig`) by the release key in
  `packaging/release/housekeeper-release.pub`, and Housekeeper installs a newer Housekeeper only from a release with a
  valid one.

### Added
- Desktop app: Home, the page it opens on: updates, what Cleanup could free, the biggest apps, what needs attention, what
  starts at login and the last changes, each from what Housekeeper has already read, with a search of the installed apps.
- Housekeeper updates itself: a newer release on GitHub is offered as an update of the installed Housekeeper (a package or
  an AppImage kept by Housekeeper) in `housekeeper updates` and the Updates view, with what is new; `housekeeper update
  housekeeper` or "Update Housekeeper…" downloads the release's file, checks it against the release's signed checksums, and installs it after
  you review it, as installing a file does.
- Desktop app: the Updates view has a search box and a "Choose all" box; in Installed, an app with an update in the
  last check is tagged "update available" (with an "Updates available" filter), and its details show the versions with
  "Update…" and "What's new".

## 0.7.1 (2026-12-08)

The desktop app's Housekeeping views, which did not work in 0.7.0.

### Fixed
- Desktop app: the Storage, Cleanup and Startup & defaults views (and the "Last sign of use" row of an item's details)
  failed with "Command storage not allowed by ACL" in 0.7.0: the window's capability did not list their commands.

## 0.7.0 (2026-12-08)

Housekeeping: where the disk goes, what is left behind or no longer needed, what starts at login and which app opens
what, from the command line and the desktop app.

### Added
- `housekeeper storage`, `housekeeper show` and the desktop app's Storage view and item details show each item's last
  sign of use: the latest write in its own folders, or the last time it opened a document (`recently-used.xbel`).
  Where there is no sign they say nothing; it is never a reason to remove anything.
- The desktop app has Storage (where the disk goes), Cleanup (leftovers of apps that are gone, caches and orphaned
  dependencies, each reviewed and queued through Activity) and Startup & defaults (what starts at login and which app
  opens each kind of file, with changes reviewed the same way) views; History offers "Undo" for changes to startup
  entries and default apps.
- `housekeeper startup disable` and `enable` turn a desktop entry that starts at login off and on (a system entry gets
  your own hiding copy; the system's file is never touched), and `housekeeper defaults set TYPE APP` chooses the app
  that opens a type in your `~/.config/mimeapps.list`. Each is reviewed, copies the file first, goes into
  `housekeeper history` and is undone by `housekeeper undo`, which now undoes these too.
- `housekeeper startup` lists what starts when you log in (XDG autostart entries, yours and the system's, and the
  enabled units of your systemd), each with whether it starts, why not, the item that owns its file and its command;
  `housekeeper defaults` says which app opens each kind of file and link, how it came to be, the item the app belongs to
  and the others that could. Both only read.
- `housekeeper orphans` lists the packages nothing needs any more, as each package manager says (apt, dnf, pacman,
  Flatpak's unused runtimes, Homebrew), as one reviewed removal plan per source with the tool's simulation; a protected
  package is kept out. `--remove` removes them after asking, planning again just before; it is recorded in
  `housekeeper history` as `orphans`.
- `housekeeper caches` lists what package managers and programs keep downloaded: apt's, dnf's, zypper's and pacman's
  caches, npm's, pip's, pipx's, uv's, cargo's, Homebrew's and Flatpak's, and folders in `~/.cache` that no installed
  app is named after (ticked when nothing in them was written for 90 days), each with its size. `--clean` empties the
  system's tool's cache with the tool's own command through the root helper and moves the others to the Trash, after
  asking; each folder is checked again just before it moves, and it is recorded in `housekeeper history` as `caches`.
- `housekeeper leftovers` names apps that are no longer installed but left settings, caches or data behind (apps a
  scan saw installed and the current one does not find), with each folder's size, and `--remove` moves the caches
  nothing else uses to the Trash after asking (`--which all` also your settings and data). Each folder is checked
  again just before it goes, and each app is one `leftovers` entry in `housekeeper history`.
- `housekeeper storage` shows where the disk goes: what each installed item takes in its own files (where its source
  reports a size) and in the settings, cache, data and state folders named after it, by source and by item, biggest
  first (`--limit`, `--all`, `--folders`). A folder two items name is counted once in the totals. The result is kept
  for `--last`, and `--json` prints it whole.

## 0.6.1 (2026-12-07)

The desktop app's layout, counts and wording, fixed after a walk through the running app.

### Fixed
- Desktop app: a source label too long for its column ("Installed by hand or script") ends in an ellipsis; at the
  smallest window width the Installed table drops Scope and Installed instead of overprinting its columns; the
  Environment tables give Value and Set in the width, break paths at a `/`, and stack their cells in a narrow window.
- Desktop app: each view opens at its top; the search box is on Installed alone and says how many matches there are;
  the source chips count the matches; Updates says what "Update all" leaves out; names sort in the page's language
  even in a webview started with the C locale.
- Desktop app: Install from file no longer offers installing the version that is installed already as the main
  action; reviews stay put as their plan arrives, and a slow wait counts its seconds.

## 0.6.0 (2026-12-07)

Your environment: Housekeeper shows every variable, `PATH` change and alias your shells and apps get and where each is
set, suggests fixes, changes them with a copy of every file and undo, and keeps secrets in the system keyring, from
the command line and the desktop app.

### Added
- `housekeeper env` lists every environment variable, `PATH` change and alias your shells (bash, zsh, sh, fish) and
  the apps started from the menu get from their startup files: where each is set (file and line, and the line that
  loads that file), which shells or apps read it, and the installed app or known tool that added it (nvm, rustup,
  Bun…). The files are read, never run: what only running a line would tell is shown as written, marked computed,
  and a line that runs only under a condition is marked conditional. Values of variables whose names look like
  secrets (`*_KEY`, or holding `TOKEN`, `SECRET` or `PASSWORD`) are never shown. `housekeeper env NAME` shows what
  sets one variable or alias (`PATH`: every change to `PATH`) and its value in this session and for the apps started
  from the menu; without a name it ends with the variables they have that no startup file sets. `--json` prints it all.
- `housekeeper path` shows this session's `PATH` folder by folder, with the line that adds each, beside the `PATH` its
  shell works out from its startup files: folders listed twice (only the first counts), missing ones, ones no line
  adds, and the lines (`eval "$(pyenv init -)"`, functions) that may change it in ways only running them would tell.
  `--shell` picks a login shell, another shell, or the apps started from the menu.
- `housekeeper which <command>` shows what runs for a command: its aliases, the program on the `PATH` that runs, the
  copies hidden behind it, and who installed each.
- `housekeeper env set NAME VALUE` and `env unset NAME`, `housekeeper alias set NAME COMMAND` and `alias unset NAME`,
  and `housekeeper path add|move|remove FOLDER` change your environment after showing the lines they would write,
  change or take out, file by file. A line of yours that sets the variable, alias or folder plainly is changed in
  place; anything new goes into Housekeeper's own files: `~/.config/housekeeper/env.sh` for bash and zsh (loaded by
  one line added once to `~/.bashrc` and `.zshrc`), fish's `conf.d/housekeeper.fish`, and
  `~/.config/environment.d/60-housekeeper.conf` for the apps started from the menu (`--for shells|menu|everywhere`).
  Every file is copied to `~/.local/state/housekeeper/backups` (readable only by you) before it changes, nothing
  outside your home folder is written, and variables whose names look like secrets are not written.
- `housekeeper undo` undoes the latest change to the environment by putting back the copies of the files it changed,
  or the change numbered in `housekeeper history`; it refuses when a file changed since.
- Removing an app takes the lines it added to your shell startup files out with it: those that only put its folder on
  `PATH`, set a variable to it or load a file of its, and the ones its installer is known to add (Bun, nvm, pyenv,
  SDKMAN!, Atuin, Volta). `housekeeper remove` lists every line that names the app, with what each does, and
  `--lines its-own|none|all` picks which come out; the desktop app's removal review ticks them. A line inside a
  block, or going on over several lines, stays, and each file is copied to `~/.local/state/housekeeper/backups` first.
- `housekeeper env fix` suggests fixes for what the startup files set, each with an ID: a variable or alias only bash
  gets while your shell is zsh, `JAVA_HOME`, `ANDROID_HOME` and the like that apps started from the menu do not get, a
  global `LD_LIBRARY_PATH`, folders on `PATH` again or missing, and aliases that hide a program or run `fgrep` or
  `egrep`. `housekeeper env fix ID` shows the fix's plan, asks, and makes it with a copy of every file, so
  `housekeeper undo` takes it back.
- The desktop app has an Environment view: every variable and alias with where it is set, which shells or apps read
  it and who added it; each shell's `PATH` in order with the folders that are missing, repeated or not given to the
  running apps yet; what runs for a command; and the suggested fixes. Setting a variable or an alias, putting a folder
  on `PATH`, moving it to the front or the end, taking one out and each fix show the lines they would change before
  they run in Activity, and History offers undoing each change to the environment.
- A variable whose name looks like a secret (`*_KEY`, or holding `TOKEN`, `SECRET` or `PASSWORD`) goes into the
  system keyring, never into a file: `housekeeper env set GITHUB_TOKEN` keeps the value with `secret-tool` (GNOME
  Keyring, KWallet, KeePassXC), Housekeeper's file reads it from there as each shell starts, and lines of yours that
  set it are taken out. Without a value, `env set` asks for one (a secret's not shown as you type it) or reads it
  from standard input, so it stays out of your shell's history. `housekeeper env fix` suggests moving a secret written
  in plain text into the keyring. The value never appears in a plan, its JSON output or the history, and the desktop
  app hides it as you type it.

### Changed
- The shell lines `housekeeper show` lists as an item's leftovers are also looked for in fish's `conf.d` files and
  `~/.config/environment.d`.
- `housekeeper history` numbers each change, as `housekeeper undo` takes them.
- A line that loads a file right after testing that it is there (`[ -f ~/.fzf.bash ] && . ~/.fzf.bash`) no longer
  makes what that file sets conditional in `housekeeper env` and `path`.
- The README's privacy section no longer says Housekeeper makes no network connections: it says when it does (update
  checks, what's new, and updates). Housekeeper's own web lookups were added in 0.5.0.

## 0.5.0 (2026-12-05)

Updates and holds: Housekeeper checks every source for updates, shows what is new, installs reviewed updates, and keeps
packages at their version with their package manager's own hold, from the command line and the desktop app.

### Added
- `housekeeper updates` lists what the distribution's package manager could update: the version installed, the one
  available, the repository it comes from, and whether it fixes a security problem (apt and dnf say). It asks apt,
  dnf, pacman, zypper or rpm-ostree as you and installs nothing; apt and pacman fetch their own copy of the package
  lists into `~/.cache/housekeeper` for it, so the system's lists stay as root left them, and every source says how
  old the data it compared against is. `--last` shows the last check again; `--json` prints it whole.
- `housekeeper updates` also asks Flatpak (each installation's remotes, or flatpak's cached copy when they cannot be
  reached), Snap (through snapd, as `snap refresh --list` does), Homebrew (`brew outdated` of each installation,
  without `brew update`) and npm (the npm of each Node installation that holds global packages).
- `housekeeper update --dry-run <name>…` (or `--all`) shows how updates would be installed, by each package
  manager's rules, and changes nothing. apt and dnf update the named packages at the versions checked; Arch and
  openSUSE Tumbleweed update only the whole system, and Fedora Silverblue a new image after a restart; Flatpak,
  Homebrew and npm update as you, the rest through the root helper. Where the package manager can say so as you (apt,
  pacman, dnf5), the plan shows what else the update upgrades, installs or removes; a plan it refuses, or that would
  remove a package the system needs, is blocked. `--all` takes the system packages, Flatpak, Snap and Homebrew; npm
  packages are updated only when named.
- `housekeeper update <name>…` (or `--all`) installs the updates after showing the plan and asking (`--yes` skips the
  question). It checks again first, then updates one source after another. For system packages and snaps, Housekeeper's
  root helper refreshes the repository data, asks the package manager again what the update takes, and stops, installing
  nothing, if it would now remove a package the plan did not show (or, on Arch, bring anything else). Each source's
  update is recorded in `housekeeper history` with each package's version before and after.
- `housekeeper hold <name>` and `unhold <name>` keep an item at its version, or release it, with its package
  manager's own hold (`apt-mark`, `dnf versionlock`, `zypper addlock`, `snap refresh --hold`, `flatpak mask`,
  `brew pin`), so every updater respects it. `housekeeper show` says whether and how an item is held, including holds
  made outside Housekeeper; `update --all` leaves held items out, and naming one to `update` is refused until it is
  released. On Arch, `IgnorePkg` in `pacman.conf` is shown but not changed.
- `housekeeper notes <name>` shows what is new in an update, as plain text, from where its package manager keeps it:
  apt's changelog (only the entries newer than the installed version), dnf's advisories, the release notes in a
  Flatpak remote's catalog, and on Arch and openSUSE the release notes in the distribution's AppStream catalog for
  packages that ship an app.
- `housekeeper updates` and `update` cover uv tools and pipx apps (looked up on PyPI), `cargo install` crates (looked
  up in crates.io's index) and the script-installed rustup, Bun, Deno and Homebrew (against the version their project
  publishes). Housekeeper makes these lookups itself, over HTTPS only, with the certificates your system trusts, and
  keeps the answers in `~/.cache/housekeeper/web`. They update with their own commands, as you, and only when named.
- `housekeeper updates` finds new builds of AppImages that carry update information (a `.zsync` file, or one in a
  GitHub release), the way AppImageUpdate does: a build whose checksum differs from yours. For an AppImage that says
  nowhere, `housekeeper update-source <name> --github owner/name` names the GitHub repository that publishes it.
- `housekeeper update <AppImage>` downloads the new build into your download folder, checks it against the checksum
  its publisher gives (GitHub's for the release file, a `SHA256SUMS`-style file in the release, or the `.zsync`
  file's), and removes it again if it does not match. It then shows the install plan for the new file, as `housekeeper
  install` does, asks, and installs it in place of the old copy, which goes to the Trash with its menu entry and icon.
- Desktop app: Updates lists what the last check found, grouped by source, as soon as the app starts, and "Check now"
  checks again. "What's new" shows an update's release notes; "Update…", "Update chosen" and "Update all" show the
  same review as `housekeeper update` and then run each source's update in Activity. An AppImage's new build waits in
  Activity for its install review. An item's details offer "Hold at this version…" and "Release hold…" where its
  package manager keeps holds, and History shows each updated package's versions.
- When the root helper stops an update because it would now remove packages the plan could not show (openSUSE
  Tumbleweed's `zypper dup` replacing one package with another), Housekeeper names them and prints the command that
  tries again allowing just those, `housekeeper update --allow-removal <package>`; the desktop app's Activity offers
  "Update again, allowing this…". A protected package is never allowed.

### Changed
- After an update is done, `housekeeper updates --last` and the desktop app no longer list it.
- Checking a reviewed update again just before it runs now asks only the package managers it involves.

### Fixed
- Desktop app, Help: it no longer says Housekeeper makes no network connections; it goes online to check for and
  install updates.

## 0.4.3 (2026-12-02)

The desktop app can change an app's menu icon, choose a file to install from anywhere, and sort Installed by any
column.

### Added
- Desktop app: "Change icon…" in an app's details gives its menu entry an image you choose (PNG or SVG, at most
  512 KiB). Housekeeper copies the app's entry, with the new icon, into `~/.local/share/applications`, which menus read
  before the app's own, and keeps the image in `~/.local/share/icons/housekeeper`; the app's own files stay as they
  are. "Restore original icon" moves the copy and the image to the Trash, and removing the app takes them too. The
  change is reviewed first, runs as you, and is recorded in the history.

### Changed
- Desktop app, Install from file: besides dropping a file on the window, "Choose a file…" opens the desktop's own file
  chooser, so an installer can be picked from anywhere on the computer. The list of installer files in Downloads is
  gone; the chooser starts there.
- Desktop app, Installed: every column header sorts the table (name, source, version, size, scope, installed), and a
  second click turns the order around. The sort menu is gone.

## 0.4.2 (2026-12-01)

AppImages built with uruntime, such as Pinta's "anylinux" AppImage, now get their own icon in the menu.

### Fixed
- AppImages whose files are in a DwarFS image (the "anylinux" AppImages built with uruntime, such as Pinta's) were
  installed with no icon. After you confirm, Housekeeper now runs the AppImage's own `--appimage-extract .DirIcon` once
  to take out its icon, and the plan says so before anything runs.
- An AppImage's version no longer ends in `-anylinux` (`Pinta 3.1.2`, not `3.1.2-anylinux`).

### Changed
- A menu entry made for an AppImage with no icon to show now uses the desktop's generic program icon.
- The `.deb`, `.rpm` and Arch packages recommend squashfs-tools, which Housekeeper uses to read the menu entry and icon
  inside AppImages.

## 0.4.1 (2026-12-01)

Removing a snap or installing a `.snap` file now works, from the desktop app and the command line.

### Fixed
- Removing a snap, or installing a `.snap` file, failed with "access denied (try with sudo)", from the desktop app and
  from `housekeeper remove` and `install` alike: `snap` lets snapd ask for a password only on a terminal, and
  Housekeeper runs its steps without one. Snaps are now removed and installed by Housekeeper's root helper, which asks
  for the administrator's password like any other change that needs root.

## 0.4.0 (2026-11-30)

Housekeeper now has a desktop app. It shows everything installed, whatever installed it. It removes and installs
with the same reviewed plans as the command line, and follows each change as it runs. It comes in the `.deb`, `.rpm`
and Arch packages, as an AppImage for any distribution, and as an AUR `PKGBUILD`.

### Added
- The desktop app (`crates/desktop`, Tauri 2). Its Installed view shows everything installed, the same
  items as `housekeeper list`, with search, a filter per source, "installed twice", components shown on request,
  sorting by name, size, install date or source, and the details of each item (where it came from, where it lives, its
  commands and menu entries, why it is installed, its other installs). It opens at once on the last scan and scans
  again in the background, showing each source as it finishes and naming the sources whose package database changed
  since (dpkg and apt, rpm and zypper, pacman, Flatpak, Snap).
- The desktop app removes and installs. "Remove…" in an item's details shows how it would be removed (each step, and
  whether it needs your administrator password), what the package manager would take along, what blocks it, and the
  folders it leaves behind, with the caches nothing else uses ticked. It is carried out only as reviewed, checked again
  just before it starts.
- The desktop app installs a file you drop on it or pick from your Downloads. It shows what the file is, whether it
  fits, and the plan, then installs it the same way `housekeeper install` does.
- The desktop app's Activity view follows each change: waiting its turn, waiting for a busy package manager (and
  which), running, and how each step went. A change that has not started can be cancelled. Its History view lists
  every change Housekeeper made or tried, from the app or the CLI.
- The desktop app shows apps' own icons and has a light theme as well as the dark one (or follows the system's).
  Settings has the theme, which sources Installed shows and whether components show. Help & about has the keyboard
  shortcuts, every `housekeeper` command, the root helper's status, this computer's sources and where Housekeeper
  keeps its files. A welcome on first start says what it found and whether changes that need an administrator can be
  made here. `?` lists the keyboard shortcuts.
- A removal or install whose plan needs the root helper warns before it starts when the helper is not installed.
- The packages (`.deb`, `.rpm`, Arch) now hold the desktop app too, with its menu entry, metainfo for software
  centres and its icon. apt, dnf and zypper install the WebKitGTK it needs with it, as a recommended package; on
  Arch, install `webkit2gtk-4.1` with it. It runs on Debian 12 and newer, Ubuntu 22.04 and newer, Fedora, openSUSE
  Leap 16 and Tumbleweed, and Arch; AlmaLinux and RHEL have no WebKitGTK 4.1, so the package gives them the command
  line only, as before.
- The desktop app as an AppImage for any distribution, portable: it works without installing anything, and steps
  that need root fail and say so unless Housekeeper's package is installed too.
- An AUR `PKGBUILD` (`packaging/aur`) that builds Housekeeper from source on Arch Linux.
- Every scan of all sources (`housekeeper list` without `--source`, `show`) is kept in
  `~/.cache/housekeeper/scan.json` for the desktop app to open on.

## 0.3.0 (2026-11-29)

Housekeeper can now install what you download, the way each format intends: it tells what a file is and whether it
fits this system, shows the plan (what the package manager would add or remove with it), asks, and checks the file
again just before acting. Package files are installed by the root helper only if they are still the file you
reviewed; AppImages get a menu entry and their icon; archives and scripts are refused, with why and what to do instead.

### Added
- `housekeeper inspect <file>`: what a downloaded installer is (`.deb`, `.rpm`, Arch package, `.flatpakref`, Flatpak
  bundle, `.snap`, AppImage, archive, script, `.run` program), told by its name and first bytes, with the package's
  name, version and processor where the file or the format's own tool says (`dpkg-deb`, `rpm`, `bsdtar`,
  `unsquashfs`), the source that would list it, and whether it fits this system: another distribution's package, a
  format whose tool is not here (Flatpak, snapd) or a program for another processor does not. It never runs or
  unpacks the file. `--json` for scripts.
- `housekeeper inspect` says how a file that fits would be installed, without installing it: `.deb`, `.rpm` and Arch
  packages through apt, dnf, zypper, rpm-ostree (after a restart) or pacman, as root through Housekeeper's helper;
  Flatpak references and bundles with `flatpak install --user`; snaps with `snap ack` and the store's `.assert` file
  beside them, or with `--dangerous` (flagged) without one. It shows what the package manager would install, need from
  its repositories or remove with it, asked without root (`apt-get --simulate`, `rpm -U --test`, `pacman --print`),
  and the version installed now that it would replace. A refusal (a conflict, a newer version installed, an installed
  package it would break) or a protected package it would remove blocks the install. Exits 0 when the file fits and
  nothing blocks it, 1 otherwise, 2 for no such file or an unknown format; `--json` has the plan as `install`.
- `housekeeper inspect` shows the file's SHA-256 checksum (`sha256` in `--json`), to compare with the one its publisher
  gives.
- `housekeeper install <file>`: installs a `.deb`, `.rpm`, Arch package, Flatpak reference or bundle, or snap the way
  its plan says, after showing the plan and asking (`--yes` skips the question). Just before acting it inspects the
  file again and changes nothing if the file, whether it fits or the plan changed. Package files are installed by the
  root helper from its own copy, and only when the copy has the checksum the inspection showed. An `.rpm` nobody
  signed is installed by zypper with `--allow-unsigned-rpm`, which the plan says. Every install goes into the history.
  Exits 0 when installed, 2 for no such file or an unknown format, 3 when nothing was changed, 4 when a step failed.
- `housekeeper install` installs an AppImage the way AppImages are installed: moved into `~/Applications`, made
  executable, with a menu entry made from the one it carries and its icon (taken out with `unsquashfs` where
  squashfs-tools is installed). Nothing already there is replaced; other copies of the app stay and the plan names
  them. `housekeeper remove` takes the AppImage, its menu entry and its icon away together.
- `housekeeper inspect` and `install` explain why an archive, a script or a `.run` program is not installed, and what
  to do instead (unpack it yourself, read the script first, look for the program's own uninstaller); nothing is
  unpacked or run.

## 0.2.0 (2026-11-26)

Housekeeper can now remove what it lists, the way each app's installer intended: it shows the plan and what would be
left behind, checks everything again just before acting, asks for an administrator's password only for steps that
need root, moves leftovers to the Trash instead of deleting them, and records every change.

### Added
- `housekeeper who <command or path>`: which source and package a command or file comes from, following its
  symlinks, with the evidence (the package manager lists it, it is inside a package's install folder, or inside a
  folder a source installs into) and the other copies hidden behind it on the `PATH`. `--json` for scripts; exits 0
  when an owner is found, 1 when nothing accounts for the file, 2 when there is no such command or file.
- Menu entries (desktop entries) are attached to the packages that installed them, whatever the source: packages
  get their launchers, a title and an icon from them (`Visual Studio Code` for the `code` package). In `--json`:
  `launchers` and `icon` on each package, `warnings` for problems reading the menu.
- Packages from dpkg, rpm and pacman now list the commands they put on the `PATH`.
- `housekeeper list --duplicates`: apps installed more than once, from several sources (a `.deb` and a snap) or twice
  from one (npm under two Node versions), grouped by a shared AppStream ID, menu-entry ID, name or command, with a
  `FROM` column that tells the copies apart. The plain `list` says how many there are. In `--json`: `groups`, and
  `app_ids` on each package (from AppStream metainfo, Flatpak IDs and snaps' `common-id`).
- `housekeeper show <id or name>`: everything about one installed item: details, how its source knows it is
  installed, commands, launchers, AppStream IDs, its other installs, its files (from the package database or pip's
  `RECORD`, otherwise its install folder; `--files` lists them) and the packages that directly need it (on RPM
  systems, also those that require one of its programs, such as `/usr/bin/sed`). `--json` for scripts.
  `housekeeper sources --json` now says how each source knows what is installed (`evidence`).
- `housekeeper show` says how the item would be removed the way its installer intended, without removing anything:
  through the distribution's own tool for system packages (apt, dnf, zypper, rpm-ostree, pacman), through Flatpak,
  Snap, Homebrew, npm (with the npm of the Node version it is under), pipx, uv, pip or cargo for theirs, by trashing
  an AppImage and the launchers that start it, or with rustup's own uninstaller. Each step says whether it would run
  as you or as root, and what blocks it (a package that is part of a Silverblue image, an npm or cargo install
  outside your home folder). Removing with dnf or zypper uses only what is installed, never online repositories, so a
  mirror that is down cannot stop it. `--json` has the plan as `removal`.
- A protected package's removal is blocked, and `housekeeper show` says why it is protected: dpkg's Essential or
  Protected mark (newly read; `init` and `libgcc-s1` are Protected on Debian and Ubuntu) or Priority required, dnf's
  protected packages (now also `protected_packages` in `/etc/dnf/dnf.conf`), Arch's `base` and everything it depends
  on (new), the core packages, snapd and the system's snaps, and the running kernel (new, on every distribution).
- `housekeeper show` lists what else a system package's removal would take, without root: `apt-get --simulate`
  (Debian, Ubuntu), `pacman --remove --print` (Arch), and on Fedora and openSUSE every package that needs it in the
  RPM database, directly or through others. A refusal, or a protected package among what would go (removing
  `libsemanage2` takes `passwd`), blocks the removal. `--json` has it as `removal.simulation`.
- Script-installed tools are described by reviewed recipes (`crates/platform/linux/recipes/`), which say how to find
  them and how to remove them: `housekeeper show` plans nvm, pyenv, Bun, Deno, SDKMAN!, Volta and Atuin by moving
  their folder to the Trash, and rustup with `rustup self uninstall`. Homebrew's and Oh My Zsh's own folders stay
  "not known".
- `housekeeper remove --dry-run <id or name>`: the removal plan in full with what the item would leave behind:
  folders named after it in `~/.config`, `~/.cache`, `~/.local/share`, `~/.local/state` and a Flatpak's
  `~/.var/app/<id>`, and lines in shell startup files that load it. Only folders the item can use are listed (none in
  `~/.config` for a Flatpak or a strictly confined snap, never folders every program shares such as
  `~/.config/dconf`), and folders of pip, npm, cargo and other language packages say that copies in projects or
  virtual environments may still use them. Each folder shows its size (counting at most 50,000 files and folders, so
  a bigger one shows "at least" its size), whether it is your data, and whether it would go with the item: a cache
  that nothing else may use "goes to the Trash with it"; everything else is "kept unless you choose it". It changes
  nothing. `housekeeper show` counts the leftovers; `--json` has them as `leftovers` (with `unseen_copies`,
  `size_complete` and the `identity` checked again before a folder moves).
- Housekeeper's root helper, `/usr/lib/housekeeper/housekeeper-helper`, and its polkit action are installed with the
  packages (the tarball carries them too). `pkexec` starts it, asking for an administrator's password each time; it
  takes one request on standard input and removes only installed packages, named plainly, through the system's own
  package tool, or moves a file outside every home folder (an AppImage in `/opt`) to root's Trash.
- `housekeeper remove <id or name>`: removes an installed item the way its installer intended. It shows the plan and
  the leftovers, asks (`--yes` skips the question), checks the plan again just before acting, and runs each step as
  you or, for what needs root, through the root helper (`pkexec` asks for an administrator's password). It waits while
  apt, dnf, zypper or pacman is busy, stops at the first step that fails, then moves the chosen leftovers to the Trash
  (`--leftovers caches`, the default, `none` or `all`) and writes the outcome to the history. Exit codes: 0 removed,
  3 nothing changed, 4 a step failed.
- `housekeeper history [--json]`: what Housekeeper changed on this computer, from `history.jsonl` in
  `~/.local/state/housekeeper`. Each scan (`list`, `show`) also keeps `seen.jsonl` there: every item found, with when
  it was first and last seen, so the leftovers of something removed outside Housekeeper can be named later. Nothing
  leaves the computer.

### Changed
- `housekeeper list` shows apps and commands by default. Native packages with neither a menu entry nor a command
  (fonts, firmware, themes, data, plugins) are a new kind, `component`, shown with `--all`. On an Ubuntu desktop the
  default list went from 525 to 210 entries.
- `--json`: `protected` is now the reason a package is protected (a string, or `null`) instead of `true`/`false`, so
  the scan's `schema` is `2`.
- Kernels other than the running one are no longer protected on Fedora, openSUSE and Arch, so older kernels can be
  removed; the running kernel is protected instead.

## 0.1.0 (2026-11-24)

First release. Housekeeper lists every app installed on a Linux machine, whatever installed it. It only reads; it
changes nothing.

### Added
- `housekeeper sources` and `housekeeper list` (`--all`, `--source`, `--search`, `--json` with schema version 1).
- Read-only inventory from every source, scanned in parallel; a source that fails is reported with a warning and the
  rest are still listed:
  - native packages: dpkg (with apt's auto-installed marks), rpm (zypp auto-installed marks, rpm-ostree layered
    packages, dnf protected packages), pacman (local database, AUR/foreign packages);
  - Flatpak (system, user and custom installations), Snap (snapd API) and Homebrew on Linux (formulae with
    explicit/dependency reasons and taps, casks);
  - AppImage files in the usual folders;
  - npm globals (system Node, npm prefixes, every nvm and fnm version), pipx, `uv tool`, `pip install --user`,
    `cargo install`;
  - installs by hand or script: `/opt`, `/usr/local/bin`, `~/.local/bin`, symlink farms grouped by install folder,
    and well-known script installers (rustup, nvm, pyenv, atuin, Bun, Deno, SDKMAN!, Homebrew, Volta, Oh My Zsh),
    leaving out anything another source or the package manager already owns.
- Packages: `.deb`, `.rpm`, Arch package and tarball for x86_64 and aarch64, one static binary for every distribution,
  tested by installing, running and removing them on Debian, Ubuntu, Fedora, AlmaLinux, openSUSE, Arch Linux and
  Fedora Silverblue.
- Licensed under GPL-3.0-or-later.
