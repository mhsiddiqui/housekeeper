//! `housekeeper`: every installed app, however it got here.

mod caches;
mod change;
mod env;
mod filter;
mod history;
mod inspect;
mod orphans;
mod path;
mod profile;
mod removed;
mod show;
mod startup;
mod storage;
mod table;
mod updates;
mod who;

use std::collections::HashMap;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use housekeeper_core::history::{ChangeOutcome, HistoryEntry};
use housekeeper_core::{
    Availability, Cache, Cancel, Details, ENVIRONMENT_SCHEMA, EnvChange, EnvReview, Event, Host, Housekeeper,
    Inspection, InstallAfter, Leftover, Leftovers, Lookup, MEASURE_BUDGET, NotesLookup, Package, Reach, Reader,
    Recorded, RemovalPlan, RemovedItem, STORAGE_BUDGET, Selection, SessionFolder, ShellLine, ShellPath, SourceInfo,
    SourceStatus, UpdateChoice, UpdateSource, is_secret,
};
use serde::Serialize;

use crate::filter::{Filter, View, keep_duplicates};
use crate::table::{Table, human_size};

#[derive(Parser)]
#[command(name = "housekeeper", version, about = "Every installed app, however it got here")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show which sources exist on this machine.
    Sources {
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// List installed apps. By default only things someone installed on purpose and launches are shown.
    List {
        /// Also show dependencies, libraries, runtimes, components (fonts, data, plugins…) and system packages.
        #[arg(long)]
        all: bool,
        /// Only read these sources (repeatable), e.g. `--source flatpak --source snap`.
        #[arg(long = "source", value_name = "ID")]
        sources: Vec<String>,
        /// Only show items whose name, title or summary contains this text (case-insensitive).
        #[arg(long)]
        search: Option<String>,
        /// Only show apps installed more than once (from several sources, or twice from one), grouped.
        #[arg(long)]
        duplicates: bool,
        /// Print the scan as JSON (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Tell which source and package a command or file comes from. Exits 0 when an owner is found, 1 when the file
    /// exists but nothing owns it, 2 when there is no such command or file.
    Who {
        /// A command on the PATH (`git`) or a path to a file (`/usr/bin/git`, `./tool`).
        #[arg(value_name = "COMMAND_OR_PATH")]
        query: String,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Everything about one installed item: details, launchers, other installs of the same app, files, and what
    /// needs it. Exits 0 when found, 1 when the name matches several items, 2 when nothing matches.
    Show {
        /// `source:id` from `list --json` or a previous `show` (`dpkg:firefox`), or a name or title.
        #[arg(value_name = "ID_OR_NAME")]
        query: String,
        /// Also list every file.
        #[arg(long)]
        files: bool,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// What a file someone wants to install is (`.deb`, `.rpm`, Arch package, `.flatpakref`, Flatpak bundle, `.snap`,
    /// AppImage, archive, script), what is inside, whether it is made for this system, and how it would be installed
    /// (what the package manager would add or remove with it). Reads the file; runs and installs nothing. Exits 0 when
    /// it fits, 1 when it does not or its install is blocked, 2 when there is no such file or its format is unknown.
    Inspect {
        /// The file (`~/Downloads/app.deb`, `./app.AppImage`).
        file: String,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Install a downloaded file (`.deb`, `.rpm`, Arch package, `.flatpakref`, Flatpak bundle, `.snap`, AppImage) the
    /// way its format intends, after showing what `inspect` shows and asking. An AppImage is kept in `~/Applications`
    /// with a menu entry and its icon. Package files go through the system's package tool and Housekeeper's root helper
    /// (an administrator's password is asked), which installs its own copy of the file only if it is still the file
    /// inspected. Exits 0 when it was installed, 2 when there is no such file or its format is unknown, 3 when nothing
    /// was changed (it does not fit, has no install plan, is blocked, declined, changed since it was inspected), 4 when
    /// a step failed.
    Install {
        /// The file (`~/Downloads/app.deb`, `./app.flatpakref`).
        file: String,
        /// Install without asking first.
        #[arg(long, short = 'y')]
        yes: bool,
        /// Print JSON instead of text: what was done, as the history keeps it.
        #[arg(long)]
        json: bool,
    },
    /// Remove one installed item the way its installer intended, after showing the plan and asking. Steps that need
    /// root go through Housekeeper's root helper (an administrator's password is asked). Lines in your shell startup
    /// files that only point at it, or that its installer added, come out with it, each file copied first to
    /// `$XDG_STATE_HOME/housekeeper/backups`. Exits 0 when it was removed, 1 when the name matches several items, 2
    /// when nothing matches, 3 when nothing was changed (blocked, declined, changed since it was planned, cancelled), 4
    /// when a step failed.
    Remove {
        /// `source:id` from `list --json` or `show` (`dpkg:firefox`), or a name or title.
        #[arg(value_name = "ID_OR_NAME")]
        query: String,
        /// Plan only: show the steps, what else would go and the leftovers, and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Remove without asking first.
        #[arg(long, short = 'y')]
        yes: bool,
        /// Which leftover folders go to the Trash with it: those nothing else may use (`caches`, the default), none, or
        /// all of them, your settings and data too.
        #[arg(long, value_enum, default_value_t = LeftoverChoice::Caches)]
        leftovers: LeftoverChoice,
        /// Which lines of your shell startup files come out with it: those that only point at it or that its
        /// installer added (`its-own`, the default), none, or every line that names it and can come out on its own.
        #[arg(long, value_enum, default_value_t = LineChoice::ItsOwn)]
        lines: LineChoice,
        /// Print JSON instead of text: the plan with `--dry-run`, otherwise what was done (as the history keeps it).
        #[arg(long)]
        json: bool,
    },
    /// What Housekeeper changed on this computer, oldest first, from its history in
    /// `$XDG_STATE_HOME/housekeeper/history.jsonl`.
    History {
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// The folders apps that are no longer installed left behind (settings, caches, data and state named after them),
    /// for apps an earlier scan saw installed and the current one does not find. Lists them, measured, and changes
    /// nothing; `--remove` moves the chosen folders to the Trash after asking. Exits 0, and with `--remove`: 0 when a
    /// folder was moved, 2 when no such app is listed, 3 when nothing was changed (nothing to move, declined, a folder
    /// changed since it was found), 4 when a step failed.
    Leftovers {
        /// Only this app: `source:id` as listed, or its name or title.
        #[arg(value_name = "APP")]
        app: Option<String>,
        /// Move folders to the Trash.
        #[arg(long)]
        remove: bool,
        /// With `--remove`: the caches nothing else may use (`caches`, the default), or every folder listed, your
        /// settings and data too (`all`).
        #[arg(long, value_enum, default_value_t = WhichFolders::Caches, requires = "remove")]
        which: WhichFolders,
        /// With `--remove`: do not ask.
        #[arg(long, requires = "remove")]
        yes: bool,
        /// Print JSON instead of text: the apps and their folders, or with `--remove` what was done (as the history
        /// keeps it).
        #[arg(long)]
        json: bool,
    },
    /// What starts when you log in: desktop entries in the autostart folders (yours and the system's) and the enabled
    /// units of your systemd, each with whether it starts, why not, the item that owns its file and its command.
    /// Reads, and changes nothing. `startup disable` and `startup enable` turn a desktop entry off and on.
    #[command(args_conflicts_with_subcommands = true)]
    Startup {
        #[command(subcommand)]
        change: Option<StartupCommand>,
        /// Print JSON instead of a table (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Which app opens each kind of file and link (`text/html`, `x-scheme-handler/https`): the app now, how it came
    /// to be (a `mimeapps.list` file, or nobody chose and it is the first that opens the type), its item and the
    /// others that could. Lists the types you chose an app for and the common ones, or those named, or
    /// every one with `--all`. Reads, and changes nothing. `defaults set` chooses the app for a type.
    #[command(args_conflicts_with_subcommands = true)]
    Defaults {
        #[command(subcommand)]
        change: Option<DefaultsCommand>,
        /// Only these types.
        #[arg(value_name = "TYPE")]
        types: Vec<String>,
        /// List every type an app says it opens.
        #[arg(long)]
        all: bool,
        /// Print JSON instead of a table (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Packages nothing needs any more, as each package manager says (apt's and dnf's autoremove, pacman's unrequired
    /// dependencies, Flatpak's unused runtimes, Homebrew's autoremove), with what removing them takes. Lists, and
    /// changes nothing; `--remove` removes the packages listed (never a protected one) after showing what it will run
    /// and asking. Exits 0, and with `--remove`: 0 when something was removed, 2 when the source named lists no
    /// orphans, 3 when nothing was changed (nothing listed, a plan blocked, declined, the list changed since it was
    /// shown), 4 when a step failed.
    Orphans {
        /// Only this source's (`dpkg`, `flatpak`...).
        #[arg(value_name = "SOURCE")]
        source: Option<String>,
        /// Remove the packages listed.
        #[arg(long)]
        remove: bool,
        /// With `--remove`: do not ask.
        #[arg(long, requires = "remove")]
        yes: bool,
        /// Print JSON instead of text: the sets, or with `--remove` what was done (as the history keeps it).
        #[arg(long)]
        json: bool,
    },
    /// What package managers and programs keep downloaded and rebuild: each package manager's cache (apt's archives,
    /// npm's, pip's, cargo's, Homebrew's...) and folders in your cache folder that no installed app is named after,
    /// measured, with what is ticked for cleaning (every package manager's; a folder nothing wrote to for 90 days).
    /// Lists, and changes nothing; `--clean` empties the system's tool's cache with the tool's own command as root,
    /// and moves the others to the Trash, after asking. Exits 0, and with `--clean`: 0 when something was cleaned,
    /// 2 when a named cache is not listed, 3 when nothing was changed (nothing ticked, declined, a folder changed
    /// since it was found), 4 when a step failed.
    Caches {
        /// Only these caches: the IDs listed (`apt`, `npm`, `folder:ms-playwright`). With `--clean`, exactly these.
        #[arg(value_name = "CACHE")]
        caches: Vec<String>,
        /// List every cache, not only the biggest.
        #[arg(long, conflicts_with = "limit")]
        all: bool,
        /// How many of the biggest caches to list.
        #[arg(long, value_name = "N", default_value_t = caches::DEFAULT_LIMIT)]
        limit: usize,
        /// Clean them.
        #[arg(long)]
        clean: bool,
        /// With `--clean` and no cache named: the ticked ones (`ticked`, the default) or every cache listed (`all`).
        #[arg(long, value_enum, default_value_t = WhichCaches::Ticked, requires = "clean")]
        which: WhichCaches,
        /// With `--clean`: do not ask.
        #[arg(long, requires = "clean")]
        yes: bool,
        /// Print JSON instead of text: the caches, or with `--clean` what was done (as the history keeps it).
        #[arg(long)]
        json: bool,
    },
    /// Where the disk goes: what each installed item takes in its own files and in the per-user folders named after it
    /// (settings, caches and data), by source and by item, biggest first. The result is kept for `--last`. Reads, and
    /// changes nothing.
    Storage {
        /// Show the last result instead of measuring again (quick).
        #[arg(long)]
        last: bool,
        /// List every item, not only the biggest.
        #[arg(long)]
        all: bool,
        /// How many of the biggest items to list.
        #[arg(long, value_name = "N", default_value_t = storage::DEFAULT_LIMIT, conflicts_with = "all")]
        limit: usize,
        /// Also list the folders of each item listed.
        #[arg(long)]
        folders: bool,
        /// Print JSON instead of text (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// What can be updated, from every source that can tell: the version installed and the one available, where it
    /// comes from, and whether it fixes a security problem. Each package manager is asked as you, against its own copy
    /// of the repository data in Housekeeper's cache where it can fetch one, else against the system's; nothing is
    /// installed and nothing else changes. The result is kept for `--last`.
    Updates {
        /// Show the last check instead of checking again (no network).
        #[arg(long)]
        last: bool,
        /// Print JSON instead of a table (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Installs updates by the rules of each package manager: by name at the versions checked (apt, dnf, zypper
    /// outside Tumbleweed), as one update of the whole system (Arch, Tumbleweed, image-based systems), as you (Flatpak,
    /// Homebrew, npm) or by Housekeeper's root helper. Checks for updates, shows each source's plan with what the
    /// package manager says it takes, asks, checks again, then updates one source after another; the root helper
    /// refreshes the system's repository data and refuses an update that would now remove or bring what the plan did
    /// not show; it names the packages it would remove, which `--allow-removal` lets the next try remove. Exits 0 when
    /// every update was installed (with `--dry-run`: could go ahead), 1 when a plan is blocked, 2 when a named item has
    /// no update or there is nothing to update, 3 when nothing was changed (not confirmed, or the updates changed since
    /// they were planned), 4 when a step failed.
    Update {
        /// Items to update: `source:id` (from `housekeeper updates --json`), an id, or a name.
        #[arg(value_name = "ID_OR_NAME", required_unless_present = "all", conflicts_with = "all")]
        items: Vec<String>,
        /// Every update of the sources whose tools can hold a package back (system packages, Flatpak, Snap,
        /// Homebrew); npm packages only when named.
        #[arg(long)]
        all: bool,
        /// Plan only: show the steps and what the package manager says they take, and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Update without asking first.
        #[arg(long, short = 'y')]
        yes: bool,
        /// Print JSON instead of text: the check and the plans (with `--dry-run`), or each source's history entry.
        #[arg(long)]
        json: bool,
        /// Let the update remove this package, as the root helper named it when it refused an earlier try because the
        /// update would remove it (Tumbleweed's `zypper dup` replacing a package). Repeat for each; a protected
        /// package is still refused.
        #[arg(long, value_name = "PACKAGE")]
        allow_removal: Vec<String>,
    },
    /// What is new in an update, from where its source keeps it: apt's changelog (`apt-get changelog`, which fetches
    /// it), dnf's advisories, the release notes in a Flatpak remote's catalog data. Shown as plain text. Uses the last
    /// check, or checks first when there is none. Exits 0 when notes were shown, 1 when the name matches several
    /// updates, 2 when no update has that name, 3 when the source keeps no notes for it or they could not be read.
    Notes {
        /// The update: `source:id` (from `housekeeper updates --json`), an id, or a name.
        #[arg(value_name = "ID_OR_NAME")]
        query: String,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Hold one installed item at the version it has, with its package manager's own holds (apt-mark, dnf
    /// versionlock, zypper locks, snap refresh holds, Flatpak masks, Homebrew pins), so updates leave it out. Shows the
    /// plan, asks, checks again, then holds it; system packages and snaps through Housekeeper's root helper. Exits 0
    /// when it was held (with `--dry-run`: after showing the plan), 1 when the name matches several items, 2 when
    /// nothing matches, 3 when nothing was changed (blocked, declined, changed since it was planned), 4 when a step
    /// failed.
    Hold(HoldArgs),
    /// Release an item's hold, so updates include it again. Exit codes as for `hold`.
    Unhold(HoldArgs),
    /// Where `housekeeper updates` looks for newer releases of an app from a downloaded file (an AppImage) whose own
    /// file says nowhere: the GitHub repository whose latest release carries it, and the name of its file there. Kept
    /// in Housekeeper's state; it takes the place of the app's own update information. Without `--github` or
    /// `--clear`, shows what is set. Exits 0 when done, 1 when the name matches several items or the item finds its
    /// updates itself, 2 when nothing matches.
    UpdateSource {
        /// The app: `source:id` from `list --json` or `show`, or a name or title.
        #[arg(value_name = "ID_OR_NAME")]
        query: String,
        /// The GitHub repository that publishes it, `owner/name`.
        #[arg(long, value_name = "OWNER/NAME", conflicts_with = "clear")]
        github: Option<String>,
        /// The name of its file in a release, with `*` and `?`; by default its file's name with the version as `*`.
        #[arg(long, requires = "github")]
        pattern: Option<String>,
        /// Forget the source set for it.
        #[arg(long)]
        clear: bool,
    },
    /// Every environment variable, `PATH` change and alias your shells and the apps started from the menu get from
    /// their startup files: where each is set, which shells or apps read it, and the installed app or known tool that
    /// added it. The files are read, never run: what only running a line would tell is shown as written (computed),
    /// and a line that runs only under a condition is marked so. Values of variables whose names look like secrets
    /// (`*_KEY`, or holding `TOKEN`, `SECRET` or `PASSWORD`) are never shown. Exits 0, or with a name, 2 when no file
    /// sets it. `env set` and `env unset` change a variable.
    #[command(args_conflicts_with_subcommands = true)]
    Env {
        #[command(subcommand)]
        change: Option<EnvCommand>,
        /// Only what sets this variable or alias (`PATH`: every change to `PATH`).
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// Print JSON instead of tables (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Profiles: named sets of variables, aliases and `PATH` folders that Housekeeper writes to your startup files only
    /// while the profile is the active one. Without an active profile the files say the default alone, as they did
    /// before. Fill a profile with `env set`, `alias set` and `path add` and their `--profile` option. Lists the
    /// profiles and which is active, or with a name what that profile sets (a secret's value is never shown). Reads,
    /// and changes nothing; `profile new`, `rename`, `delete` and `use` change. A change reaches shells started from
    /// then on, and the apps started from the menu after the next login. Exits 0, or with a name, 2 when no profile
    /// has it.
    #[command(args_conflicts_with_subcommands = true)]
    Profile {
        #[command(subcommand)]
        change: Option<ProfileCommand>,
        /// Only this profile.
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// Print JSON instead of tables (schema version in the `schema` field).
        #[arg(long)]
        json: bool,
    },
    /// Set or unset an alias of your shells (an abbreviation in fish), as `env set` and `env unset` do a variable.
    Alias {
        #[command(subcommand)]
        change: AliasCommand,
    },
    /// Each shell's `PATH` worked out from its startup files in the order it reads them (the line that adds each
    /// folder, and the lines that may change it in ways only running them would tell), beside the running one: which
    /// line adds each folder, folders listed twice (only the first counts), missing ones, and ones no startup file
    /// adds. Shows the shell this session runs in unless `--shell` names another. Reads the files, never runs them.
    /// Exits 0, or 2 when the shell named is not read here. `path add`, `path move` and `path remove` change it.
    #[command(args_conflicts_with_subcommands = true)]
    Path {
        #[command(subcommand)]
        change: Option<PathCommand>,
        /// The shell to work out: a login one (`bash-login`, `zsh-login`, `sh`), one in a terminal (`bash`, `zsh`),
        /// `fish`, or `menu` for the apps started from the menu.
        #[arg(long, value_enum, value_name = "SHELL")]
        shell: Option<ShellArg>,
        /// Print JSON instead of tables: every shell's `PATH` and the running ones.
        #[arg(long)]
        json: bool,
    },
    /// What runs for a command: its aliases in your shells' startup files, the program on the `PATH` that runs, the
    /// copies hidden behind it, and who installed each. Exits 0 when an alias or a program has that name, 2 when
    /// none does.
    Which {
        #[arg(value_name = "COMMAND")]
        command: String,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Undo a change to the environment, to what starts at login or to the app that opens a type: put back the copies
    /// of the files it changed, kept in
    /// `$XDG_STATE_HOME/housekeeper/backups`. Without a number, the latest one not undone yet. Refused when a file
    /// changed since. Shows the plan, asks, checks again, then puts the files back. Exits 0 when done (with
    /// `--dry-run`: after showing the plan), 2 when there is no such change or it cannot be undone, 3 when nothing was
    /// changed (blocked, declined, changed since it was planned), 4 when a step failed.
    Undo {
        /// The change's number in `housekeeper history`; undoing an undo puts the change back.
        #[arg(value_name = "NUMBER")]
        number: Option<usize>,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper startup enable` and `disable`.
#[derive(Subcommand)]
enum StartupCommand {
    /// Turn off a desktop entry that starts at login: for an entry of yours, `Hidden=true` is added to your file; for a
    /// system's, you get a copy in `~/.config/autostart` that hides it, and the system's file is never touched. Shows
    /// the plan, asks, checks again, then changes the file as you after copying it, so `housekeeper undo` can put it
    /// back. A unit of your systemd is not changed (`systemctl --user disable`). Exits 0 when done (with `--dry-run`:
    /// after showing the plan), 2 when nothing that starts at login has that ID, 3 when nothing was changed (blocked,
    /// declined, changed since it was planned), 4 when a step failed.
    Disable {
        /// As `housekeeper startup` lists it: `autostart:foo.desktop`.
        #[arg(value_name = "ID")]
        id: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Turn on a desktop entry that is off because it is hidden or turned off: the lines that do it come out of your
    /// file (the file itself goes when it only hides a system entry), or a system entry that hides itself gets your
    /// own copy without them. An entry that does not start for its desktop or a missing program is not changed. Exit
    /// codes as for `startup disable`.
    Enable {
        #[arg(value_name = "ID")]
        id: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper defaults set`.
#[derive(Subcommand)]
enum DefaultsCommand {
    /// Make an app open a type: `defaults set text/html firefox.desktop` puts the type under `[Default Applications]` in
    /// `~/.config/mimeapps.list`, as `xdg-mime default` does, after copying the file, so `housekeeper undo` can put it
    /// back. Shows the plan, asks, checks again, then changes the file as you. Exit codes as for `startup disable`.
    Set {
        /// `text/html`, `x-scheme-handler/https`.
        #[arg(value_name = "TYPE")]
        mime: String,
        /// The desktop entry ID of an installed app, as `housekeeper defaults` shows it with `--json`: `firefox.desktop`.
        #[arg(value_name = "APP")]
        app: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper env set`, `env unset` and `env fix`.
#[derive(Subcommand)]
enum EnvCommand {
    /// Set a variable. A line of yours that sets it plainly gets the new value in place; otherwise Housekeeper's own
    /// files set it: `~/.config/housekeeper/env.sh` for bash and zsh (a line added once to `~/.bashrc` and `.zshrc`
    /// loads it), fish's `conf.d/housekeeper.fish`, and `~/.config/environment.d/60-housekeeper.conf` for the apps
    /// started from the menu. A variable whose name looks like a secret (it ends in `_KEY`, or holds `TOKEN`, `SECRET`
    /// or `PASSWORD`) is never written to a file: its value goes into the system keyring (`secret-tool`), Housekeeper's
    /// files read it from there for the shells as each starts, and lines of yours that set it are taken out. Shows the
    /// lines it changes, asks, checks again, then changes the files as you, each copied first so `housekeeper undo`
    /// can put it back. Files outside your home folder are never changed. Exits 0 when done (with `--dry-run`: after
    /// showing the plan), 3 when nothing was changed (blocked, nothing to change, declined, changed since it was
    /// planned), 4 when a step failed.
    Set {
        #[arg(value_name = "NAME")]
        name: String,
        /// Without it, the value is read from standard input, so it stays out of your shell's history: asked for on a
        /// terminal (not shown as you type it when the name looks like a secret); else all of it, less a line break
        /// at the end, and then `--yes` is needed.
        #[arg(value_name = "VALUE")]
        value: Option<String>,
        /// Who gets it from Housekeeper's own files: `everywhere` (the shells and the apps started from the menu, the
        /// default when no line of yours sets it), `shells` or `menu`.
        #[arg(long = "for", value_enum, value_name = "WHO")]
        reach: Option<ReachArg>,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Unset a variable: take it out of Housekeeper's files and the lines of yours that set it plainly. A secret's
    /// value stays in the keyring. Exit codes as for `env set`.
    Unset {
        #[arg(value_name = "NAME")]
        name: String,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Suggested fixes: a variable or alias only bash gets while your shell is zsh, a variable development tools look
    /// for (`JAVA_HOME`, `ANDROID_HOME`…) that apps started from the menu do not get, a global `LD_LIBRARY_PATH`,
    /// folders on `PATH` again or missing, an alias that hides a program or runs `fgrep` or `egrep`, a secret written
    /// in plain text (moved into the keyring). Without an ID, lists them, each with its ID and the change that fixes
    /// it; with one, shows that change's plan, asks, checks again, then makes it as `env set` does. Exits 0 when listed
    /// or done (with `--dry-run`: after showing the plan), 2 when no suggested fix has that ID, 3 when nothing was
    /// changed, 4 when a step failed.
    Fix {
        /// The fix's ID, as the list gives it: `menu-lacks:variable:JAVA_HOME`.
        #[arg(value_name = "ID")]
        id: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper profile new`, `rename`, `delete` and `use`.
#[derive(Subcommand)]
enum ProfileCommand {
    /// Make a profile, empty or a copy of another one's variables, aliases and folders (its secrets are not copied: set
    /// them again). Shows the plan, asks, checks again, then changes Housekeeper's record as you after copying it, so
    /// `housekeeper undo` can put it back. Exits 0 when done (with `--dry-run`: after showing the plan), 3 when nothing
    /// was changed (blocked, declined, changed since it was planned), 4 when a step failed.
    New {
        #[arg(value_name = "NAME")]
        name: String,
        /// One line about what it is for.
        #[arg(long, value_name = "TEXT")]
        note: Option<String>,
        /// Start with a copy of this profile's entries.
        #[arg(long, value_name = "PROFILE")]
        from: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Delete a profile with its entries. When it is the active one the files go back to the default. A secret's
    /// value stays in the keyring. Exit codes as for `profile new`.
    Delete {
        #[arg(value_name = "NAME")]
        name: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Rename a profile; it stays active when it was. Exit codes as for `profile new`.
    Rename {
        #[arg(value_name = "NAME")]
        from: String,
        #[arg(value_name = "NEW")]
        to: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Make a profile the active one: Housekeeper's files are written again from the default and the profile, whose
    /// variables and aliases replace the default's of the same name. `default` goes back to the default alone. Shows
    /// the lines it changes, asks, checks again, then changes the files as you, each copied first so `housekeeper undo`
    /// can put it back. Exit codes as for `profile new`.
    Use {
        /// A profile's name, or `default`.
        #[arg(value_name = "NAME")]
        name: String,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper alias set` and `alias unset`.
#[derive(Subcommand)]
enum AliasCommand {
    /// Set an alias for your shells, as `env set` sets a variable. Exit codes as for `env set`.
    Set {
        #[arg(value_name = "NAME")]
        name: String,
        /// The command it stands for, quoted as one argument: `'ls -l'`.
        #[arg(value_name = "COMMAND")]
        value: String,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Unset an alias. Exit codes as for `env set`.
    Unset {
        #[arg(value_name = "NAME")]
        name: String,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// `housekeeper path add`, `move` and `remove`.
#[derive(Subcommand)]
enum PathCommand {
    /// Put a folder on `PATH`, at the front unless `--end`. A line of yours that puts only that folder there is moved
    /// in place; otherwise Housekeeper's own files do it, as `env set` describes. Exit codes as for `env set`.
    Add {
        #[arg(value_name = "FOLDER")]
        folder: PathBuf,
        /// At the end, so a command found in an earlier folder wins.
        #[arg(long)]
        end: bool,
        /// Who gets it from Housekeeper's own files: `everywhere`, `shells` or `menu`.
        #[arg(long = "for", value_enum, value_name = "WHO")]
        reach: Option<ReachArg>,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Move a folder on `PATH` to the front or the end, taking it out of the other lines of yours that put it there.
    /// Exit codes as for `env set`.
    #[command(group(clap::ArgGroup::new("place").required(true).args(["front", "end"])))]
    Move {
        #[arg(value_name = "FOLDER")]
        folder: PathBuf,
        #[arg(long)]
        front: bool,
        #[arg(long)]
        end: bool,
        #[command(flatten)]
        args: ChangeArgs,
    },
    /// Take a folder off `PATH`: out of Housekeeper's files and the lines of yours that put it there. Exit codes as
    /// for `env set`.
    Remove {
        #[arg(value_name = "FOLDER")]
        folder: PathBuf,
        /// Do it in this profile instead (`housekeeper profile`): the profile's own entry, written to the files only
        /// while the profile is the active one.
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
        #[command(flatten)]
        args: ChangeArgs,
    },
}

/// What every change to the startup files takes.
#[derive(clap::Args)]
struct ChangeArgs {
    /// Plan only: show the lines it would change, and change nothing.
    #[arg(long)]
    dry_run: bool,
    /// Go ahead without asking first.
    #[arg(long, short = 'y')]
    yes: bool,
    /// Print JSON instead of text: the plan with `--dry-run`, otherwise what was done (as the history keeps it).
    #[arg(long)]
    json: bool,
}

/// Who `--for` gives an entry of Housekeeper's to.
#[derive(Clone, Copy, clap::ValueEnum)]
enum ReachArg {
    Everywhere,
    Shells,
    Menu,
}

impl ReachArg {
    fn reach(self) -> Reach {
        match self {
            Self::Everywhere => Reach::Everywhere,
            Self::Shells => Reach::Shells,
            Self::Menu => Reach::Menu,
        }
    }
}

/// A shell `housekeeper path --shell` names.
#[derive(Clone, Copy, clap::ValueEnum)]
enum ShellArg {
    BashLogin,
    Bash,
    ZshLogin,
    Zsh,
    Sh,
    Fish,
    Menu,
}

impl ShellArg {
    fn reader(self) -> Reader {
        match self {
            Self::BashLogin => Reader::BashLogin,
            Self::Bash => Reader::BashInteractive,
            Self::ZshLogin => Reader::ZshLogin,
            Self::Zsh => Reader::ZshInteractive,
            Self::Sh => Reader::ShLogin,
            Self::Fish => Reader::Fish,
            Self::Menu => Reader::Menu,
        }
    }
}

/// What `hold` and `unhold` take.
#[derive(clap::Args)]
struct HoldArgs {
    /// `source:id` from `list --json` or `show` (`dpkg:firefox`), or a name or title.
    #[arg(value_name = "ID_OR_NAME")]
    query: String,
    /// Plan only: show the command, and change nothing.
    #[arg(long)]
    dry_run: bool,
    /// Go ahead without asking first.
    #[arg(long, short = 'y')]
    yes: bool,
    /// Print JSON instead of text: the plan with `--dry-run`, otherwise what was done (as the history keeps it).
    #[arg(long)]
    json: bool,
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();
    let host = Host::local();
    let home = host.home().to_path_buf();
    let housekeeper = Housekeeper::new(housekeeper_platform::detect(&host)?, host);
    let mut out = io::stdout().lock();
    let result = match cli.command {
        Command::Sources { json } => sources(&housekeeper, json, &mut out).map(|()| ExitCode::SUCCESS),
        Command::List {
            all,
            sources,
            search,
            duplicates,
            json,
        } => {
            let view = View {
                filter: Filter { all, search },
                duplicates,
            };
            list(&housekeeper, &sources, &view, json, &mut out).map(|()| ExitCode::SUCCESS)
        }
        Command::Who { query, json } => who(&housekeeper, &query, json, &mut out),
        Command::Show { query, files, json } => show(&housekeeper, &query, files, json, &mut out),
        Command::Inspect { file, json } => inspect(&housekeeper, &file, json, &mut out),
        Command::Install { file, yes, json } => install(&housekeeper, &file, yes, json, &mut out),
        Command::Remove {
            query,
            dry_run,
            yes,
            leftovers,
            lines,
            json,
        } => remove(
            &housekeeper,
            &query,
            &RemoveOptions {
                dry_run,
                yes,
                leftovers,
                lines,
                json,
            },
            &mut out,
        ),
        Command::History { json } => history(&housekeeper, json, &mut out).map(|()| ExitCode::SUCCESS),
        Command::Leftovers {
            app,
            remove,
            which,
            yes,
            json,
        } => leftovers(
            &housekeeper,
            app.as_deref(),
            remove.then_some((which, yes)),
            json,
            &home,
            &mut out,
        ),
        Command::Startup {
            change: Some(change), ..
        } => {
            let (id, enable, args) = match change {
                StartupCommand::Disable { id, args } => (id, false, args),
                StartupCommand::Enable { id, args } => (id, true, args),
            };
            change_startup(&housekeeper, &id, enable, &args, &home, &mut out)
        }
        Command::Defaults {
            change: Some(DefaultsCommand::Set { mime, app, args }),
            ..
        } => change_default(&housekeeper, &mime, &app, &args, &mut out),
        Command::Startup { change: None, json } => {
            let scan = housekeeper.scan(&Selection::All);
            let found = housekeeper.startup(&scan);
            if json {
                serde_json::to_writer_pretty(&mut out, &found)?;
                writeln!(out)?;
            } else {
                startup::render_startup(&found, &home, &mut out, &mut io::stderr().lock())?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Defaults {
            change: None,
            types,
            all,
            json,
        } => {
            let scan = housekeeper.scan(&Selection::All);
            let found = housekeeper.defaults(&scan);
            if json {
                serde_json::to_writer_pretty(&mut out, &found)?;
                writeln!(out)?;
            } else {
                startup::render_defaults(&found, &types, all, &home, &mut out, &mut io::stderr().lock())?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Orphans {
            source,
            remove,
            yes,
            json,
        } => orphans(&housekeeper, source.as_deref(), remove.then_some(yes), json, &mut out),
        Command::Caches {
            caches: named,
            all,
            limit,
            clean,
            which,
            yes,
            json,
        } => caches(
            &housekeeper,
            &named,
            (!all).then_some(limit),
            clean.then_some((which, yes)),
            json,
            &home,
            &mut out,
        ),
        Command::Storage {
            last,
            all,
            limit,
            folders,
            json,
        } => {
            let limit = (!all).then_some(limit);
            storage(&housekeeper, last, limit, folders, json, &home, &mut out).map(|()| ExitCode::SUCCESS)
        }
        Command::Updates { last, json } => updates(&housekeeper, last, json, &mut out).map(|()| ExitCode::SUCCESS),
        Command::Update {
            items,
            all,
            dry_run,
            yes,
            json,
            allow_removal,
        } => {
            let choice = if all {
                UpdateChoice::All
            } else {
                UpdateChoice::Only(&items)
            };
            let options = UpdateOptions {
                dry_run,
                yes,
                json,
                allow_removal,
            };
            update(&housekeeper, &choice, &options, &mut out)
        }
        Command::Notes { query, json } => notes(&housekeeper, &query, json, &mut out),
        Command::Hold(args) => hold(&housekeeper, &args, true, &mut out),
        Command::Unhold(args) => hold(&housekeeper, &args, false, &mut out),
        Command::UpdateSource {
            query,
            github,
            pattern,
            clear,
        } => update_source(
            &housekeeper,
            &query,
            github.as_deref(),
            pattern.as_deref(),
            clear,
            &mut out,
        ),
        Command::Env {
            change: Some(change), ..
        } => {
            let (change, args) = match change {
                EnvCommand::Set {
                    name,
                    value,
                    reach,
                    profile,
                    args,
                } => (
                    EnvChange::SetVariable {
                        value: match value {
                            Some(value) => value,
                            None => read_value(&name)?,
                        },
                        name,
                        reach: reach.map(ReachArg::reach),
                        profile,
                    },
                    args,
                ),
                EnvCommand::Unset { name, profile, args } => (EnvChange::UnsetVariable { name, profile }, args),
                EnvCommand::Fix { id, args } => return fix(&housekeeper, id.as_deref(), &args, &home, &mut out),
            };
            change_environment(&housekeeper, change, &args, &home, &mut out)
        }
        Command::Env {
            change: None,
            name,
            json,
        } => env(&housekeeper, name.as_deref(), json, &home, &mut out),
        Command::Profile {
            change: Some(change), ..
        } => {
            let (change, args) = match change {
                ProfileCommand::New { name, note, from, args } => (
                    EnvChange::CreateProfile {
                        name,
                        note: note.unwrap_or_default(),
                        from,
                    },
                    args,
                ),
                ProfileCommand::Delete { name, args } => (EnvChange::DeleteProfile { name }, args),
                ProfileCommand::Rename { from, to, args } => (EnvChange::RenameProfile { from, to }, args),
                ProfileCommand::Use { name, args } => (
                    EnvChange::UseProfile {
                        name: (!name.eq_ignore_ascii_case("default")).then_some(name),
                    },
                    args,
                ),
            };
            change_environment(&housekeeper, change, &args, &home, &mut out)
        }
        Command::Profile {
            change: None,
            name,
            json,
        } => profiles(&housekeeper, name.as_deref(), json, &home, &mut out),
        Command::Alias { change } => {
            let (change, args) = match change {
                AliasCommand::Set {
                    name,
                    value,
                    profile,
                    args,
                } => (EnvChange::SetAlias { name, value, profile }, args),
                AliasCommand::Unset { name, profile, args } => (EnvChange::UnsetAlias { name, profile }, args),
            };
            change_environment(&housekeeper, change, &args, &home, &mut out)
        }
        Command::Path {
            change: Some(change), ..
        } => {
            let (change, args) = match change {
                PathCommand::Add {
                    folder,
                    end,
                    reach,
                    profile,
                    args,
                } => (
                    EnvChange::AddPath {
                        folder: absolute(&folder)?,
                        end,
                        moves: false,
                        reach: reach.map(ReachArg::reach),
                        profile,
                    },
                    args,
                ),
                PathCommand::Move { folder, end, args, .. } => (
                    EnvChange::AddPath {
                        folder: absolute(&folder)?,
                        end,
                        moves: true,
                        reach: None,
                        profile: None,
                    },
                    args,
                ),
                PathCommand::Remove { folder, profile, args } => (
                    EnvChange::RemovePath {
                        folder: absolute(&folder)?,
                        profile,
                    },
                    args,
                ),
            };
            change_environment(&housekeeper, change, &args, &home, &mut out)
        }
        Command::Path {
            change: None,
            shell,
            json,
        } => path(&housekeeper, shell, json, &home, &mut out),
        Command::Which { command, json } => which(&housekeeper, &command, json, &home, &mut out),
        Command::Undo { number, args } => undo(&housekeeper, number, &args, &mut out),
    };
    match result {
        // The reader went away (`housekeeper list | head`): not an error.
        Err(error) if is_broken_pipe(&error) => Ok(ExitCode::SUCCESS),
        other => other,
    }
}

/// `folder` as an absolute path, a relative one taken from where the command runs, without `.` parts or a trailing
/// `/`.
fn absolute(folder: &Path) -> io::Result<PathBuf> {
    let folder = if folder.is_absolute() {
        folder.to_path_buf()
    } else {
        std::env::current_dir()?.join(folder)
    };
    Ok(folder.components().collect())
}

/// Lists the profiles, or shows the one called `name`. Exit codes as `profile` documents.
fn profiles(
    housekeeper: &Housekeeper,
    name: Option<&str>,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let mut found = match housekeeper.profiles() {
        Ok(found) => found,
        Err(why) => bail!("{why}"),
    };
    if let Some(name) = name {
        found.profiles.retain(|profile| profile.name == name);
        if found.profiles.is_empty() {
            eprintln!("housekeeper: no profile is called {name} (`housekeeper profile` lists them)");
            return Ok(ExitCode::from(2));
        }
    }
    if json {
        serde_json::to_writer_pretty(&mut *out, &found)?;
        writeln!(out)?;
    } else if let (Some(_), [only]) = (name, found.profiles.as_slice()) {
        profile::render_one(only, found.active.as_deref() == Some(only.name.as_str()), home, out)?;
    } else {
        profile::render(&found, out)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// Plans `change` to the startup files, then carries the plan out as [`carry_environment`] does. Exit codes as `env
/// set` documents.
fn change_environment(
    housekeeper: &Housekeeper,
    change: EnvChange,
    args: &ChangeArgs,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let review = housekeeper.plan_environment_change(change);
    carry_environment(housekeeper, &review, args, home, out)
}

/// Shows a planned change to the startup files, asks, checks again (D37), and makes it. Exit codes as `env set`
/// documents.
fn carry_environment(
    housekeeper: &Housekeeper,
    review: &EnvReview,
    args: &ChangeArgs,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    if args.json && args.dry_run {
        serde_json::to_writer_pretty(&mut *out, review)?;
        writeln!(out)?;
        return Ok(ExitCode::SUCCESS);
    }
    if !args.json {
        change::render_review(review, args.dry_run, home, out)?;
    }
    if args.dry_run {
        return Ok(ExitCode::SUCCESS);
    }
    let not_done = ExitCode::from(3);
    if let Some(why) = review.refusal() {
        eprintln!("housekeeper: {why}. Nothing was changed.");
        return Ok(not_done);
    }
    if !args.yes && !confirm("change the startup files", "Change the startup files?")? {
        return Ok(not_done);
    }
    if let Err(change) = housekeeper.environment_still_as_reviewed(review) {
        eprintln!("housekeeper: the startup files changed since the plan was made ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let recorded = housekeeper.change_environment(
        review,
        &Cancel::default(),
        &progress("Changing the startup files".into()),
    );
    finish(&recorded, args.json, out)
}

/// Plans turning the entry `id` that starts at login on or off, shows the plan, asks, checks again (D37) and carries it
/// out. Exit codes as `startup disable` documents.
fn change_startup(
    housekeeper: &Housekeeper,
    id: &str,
    enable: bool,
    args: &ChangeArgs,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let review = match housekeeper.plan_startup(id, enable) {
        Ok(review) => review,
        Err(why) => {
            eprintln!("housekeeper: {why}");
            return Ok(ExitCode::from(2));
        }
    };
    let title = format!(
        "{} {} at login ({})",
        if enable { "Start" } else { "Do not start" },
        review.entry.name,
        env::tilde(&review.entry.file.to_string_lossy(), home)
    );
    carry_user_change(
        &title,
        &review,
        &review.steps,
        &review.cautions,
        &review.blockers,
        review.refusal(),
        args,
        out,
        || housekeeper.startup_still_as_reviewed(&review),
        || {
            housekeeper.change_startup(
                &review,
                &Cancel::default(),
                &progress("Changing what starts at login".into()),
            )
        },
    )
}

/// Plans making `app` the app that opens `mime`, shows the plan, asks, checks again (D37) and carries it out. Exit
/// codes as `startup disable` documents.
fn change_default(
    housekeeper: &Housekeeper,
    mime: &str,
    app: &str,
    args: &ChangeArgs,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let scan = housekeeper.scan(&Selection::All);
    let review = housekeeper.plan_default(&scan, mime, app);
    let title = format!(
        "Open {mime} with {}{}",
        review.app_name.as_deref().unwrap_or(app),
        review
            .now
            .as_ref()
            .map(|now| format!(" (now {})", now.name.as_deref().unwrap_or(&now.id)))
            .unwrap_or_default()
    );
    carry_user_change(
        &title,
        &review,
        &review.steps,
        &review.cautions,
        &review.blockers,
        review.refusal(),
        args,
        out,
        || housekeeper.default_still_as_reviewed(&review),
        || {
            housekeeper.change_default(
                &review,
                &Cancel::default(),
                &progress("Changing the default app".into()),
            )
        },
    )
}

/// The common part of a change to a file of yours that is planned, reviewed and recorded (D63, D72): shows `title` and
/// the plan (as JSON with `--json --dry-run`), stops for `--dry-run`, refuses a blocked plan, asks, checks again, and
/// carries out.
#[allow(clippy::too_many_arguments)]
fn carry_user_change<R: Serialize>(
    title: &str,
    review: &R,
    steps: &[housekeeper_core::Step],
    cautions: &[String],
    blockers: &[String],
    refusal: Option<String>,
    args: &ChangeArgs,
    out: &mut impl Write,
    still: impl FnOnce() -> Result<(), String>,
    make: impl FnOnce() -> Recorded,
) -> Result<ExitCode> {
    if args.json && args.dry_run {
        serde_json::to_writer_pretty(&mut *out, review)?;
        writeln!(out)?;
        return Ok(ExitCode::SUCCESS);
    }
    if !args.json {
        writeln!(out, "{title}")?;
        writeln!(out)?;
        change::plan(steps, cautions, blockers, out)?;
        change::dry(args.dry_run, out)?;
    }
    if args.dry_run {
        return Ok(ExitCode::SUCCESS);
    }
    let not_done = ExitCode::from(3);
    if let Some(why) = refusal {
        eprintln!("housekeeper: {why}. Nothing was changed.");
        return Ok(not_done);
    }
    if !args.yes && !confirm("change it", "Change it?")? {
        return Ok(not_done);
    }
    if let Err(change) = still() {
        eprintln!("housekeeper: it changed since the plan was made ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let recorded = make();
    finish(&recorded, args.json, out)
}

/// Lists the suggested fixes, or carries out the one called `id`. Exit codes as `env fix` documents.
fn fix(
    housekeeper: &Housekeeper,
    id: Option<&str>,
    args: &ChangeArgs,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let suggestions = housekeeper.suggestions();
    for warning in &suggestions.warnings {
        eprintln!("warning: {warning}");
    }
    let Some(id) = id else {
        if args.json {
            serde_json::to_writer_pretty(&mut *out, &suggestions)?;
            writeln!(out)?;
        } else {
            change::render_suggestions(&suggestions.suggestions, home, out)?;
        }
        return Ok(ExitCode::SUCCESS);
    };
    let Some(suggestion) = suggestions.suggestions.iter().find(|suggestion| suggestion.id == id) else {
        eprintln!("housekeeper: no suggested fix is called {id} (`housekeeper env fix` lists them)");
        return Ok(ExitCode::from(2));
    };
    if !args.json {
        change::render_finding(suggestion, home, out)?;
        writeln!(out)?;
    }
    carry_environment(housekeeper, &suggestion.review, args, home, out)
}

/// Plans undoing the change `number` (the latest change to the environment not undone yet when `None`), shows it,
/// asks, checks again (D37), and puts the files back. Exit codes as `undo` documents.
fn undo(housekeeper: &Housekeeper, number: Option<usize>, args: &ChangeArgs, out: &mut impl Write) -> Result<ExitCode> {
    let review = match housekeeper.plan_undo(number) {
        Ok(review) => review,
        Err(why) => {
            eprintln!("housekeeper: {why}");
            return Ok(ExitCode::from(2));
        }
    };
    if args.json && args.dry_run {
        serde_json::to_writer_pretty(&mut *out, &review)?;
        writeln!(out)?;
        return Ok(ExitCode::SUCCESS);
    }
    if !args.json {
        change::render_undo(&review, args.dry_run, out)?;
    }
    if args.dry_run {
        return Ok(ExitCode::SUCCESS);
    }
    let not_done = ExitCode::from(3);
    if let Some(why) = review.refusal() {
        eprintln!("housekeeper: {why}. Nothing was changed.");
        return Ok(not_done);
    }
    let question = format!("Undo change {}?", review.number);
    if !args.yes && !confirm(&format!("undo change {}", review.number), &question)? {
        return Ok(not_done);
    }
    if let Err(change) = housekeeper.undo_still_as_reviewed(&review) {
        eprintln!("housekeeper: its files changed since the plan was made ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let recorded = housekeeper.undo(&review, &Cancel::default(), &progress("Putting the files back".into()));
    finish(&recorded, args.json, out)
}

/// Plans holding (`hold`) or releasing the item, shows the plan, asks, checks again (D37), and carries it out. Exit
/// codes as `hold` documents.
fn hold(housekeeper: &Housekeeper, args: &HoldArgs, hold: bool, out: &mut impl Write) -> Result<ExitCode> {
    let name = if hold { "hold" } else { "unhold" };
    let command = if args.dry_run {
        format!("{name} --dry-run")
    } else {
        name.to_string()
    };
    lookup(housekeeper, &args.query, &command, args.json, out, |details, out| {
        let review = housekeeper.plan_hold(&details.package, hold);
        if args.json && args.dry_run {
            serde_json::to_writer_pretty(&mut *out, &review)?;
            writeln!(out)?;
            return Ok(ExitCode::SUCCESS);
        }
        if !args.json {
            show::render_hold(&review, args.dry_run, out)?;
        }
        if args.dry_run {
            return Ok(ExitCode::SUCCESS);
        }
        let not_done = ExitCode::from(3);
        let title = review.package.display_name().to_string();
        let (doing, done, question) = if hold {
            ("hold", "held", format!("Hold {title}?"))
        } else {
            ("release", "released", format!("Release {title}?"))
        };
        if let Some(why) = review.refusal() {
            eprintln!("housekeeper: {title} is not {done}: {why}. Nothing was changed.");
            return Ok(not_done);
        }
        if !args.yes && !confirm(&format!("{doing} {title}"), &question)? {
            return Ok(not_done);
        }
        if let Err(change) = housekeeper.hold_still_as_reviewed(&review) {
            eprintln!("housekeeper: {title} changed since it was planned ({change}). Nothing was changed.");
            return Ok(not_done);
        }
        let doing_title = if hold { "Holding" } else { "Releasing" };
        let recorded = housekeeper.hold(&review, &Cancel::default(), &progress(format!("{doing_title} {title}")));
        finish(&recorded, args.json, out)
    })
}

/// Sets, clears or shows where an app's updates are looked up. Exit codes as `update-source` documents.
fn update_source(
    housekeeper: &Housekeeper,
    query: &str,
    github: Option<&str>,
    pattern: Option<&str>,
    clear: bool,
    out: &mut impl Write,
) -> Result<ExitCode> {
    lookup(housekeeper, query, "update-source", false, out, |details, out| {
        let package = &details.package;
        let title = package.display_name().to_string();
        let refused = |why: String| {
            eprintln!("housekeeper: {why}");
            Ok(ExitCode::from(1))
        };
        if let Some(why) = housekeeper.refuses_update_source(package) {
            return refused(why);
        }
        if clear {
            if let Err(why) = housekeeper.set_update_source(package, None) {
                return refused(why);
            }
            writeln!(out, "No update source is set for {title} now.")?;
            return Ok(ExitCode::SUCCESS);
        }
        let Some(github) = github else {
            match housekeeper.update_source(package)? {
                Some(source) => writeln!(out, "{}", described(&title, &source))?,
                None => writeln!(out, "No update source is set for {title}.")?,
            }
            return Ok(ExitCode::SUCCESS);
        };
        let pattern = match pattern {
            Some(pattern) => pattern.to_string(),
            None => match default_pattern(package) {
                Some(pattern) => pattern,
                None => {
                    return refused(format!(
                        "{title}'s file name has no version to replace with `*`; name its file with --pattern"
                    ));
                }
            },
        };
        let source = match UpdateSource::new(github, &pattern) {
            Ok(source) => source,
            Err(why) => return refused(why),
        };
        if let Err(why) = housekeeper.set_update_source(package, Some(source.clone())) {
            return refused(why);
        }
        writeln!(out, "{}", described(&title, &source))?;
        Ok(ExitCode::SUCCESS)
    })
}

/// `Updates of X are looked up in the latest release of github.com/o/n, in the file named like P.`
fn described(title: &str, source: &UpdateSource) -> String {
    format!(
        "Updates of {title} are looked up in the latest release of github.com/{}, in the file named like {}.",
        source.github, source.pattern
    )
}

/// The app's file name with its version as `*` (`Obsidian-1.6.7.AppImage` → `Obsidian-*.AppImage`).
fn default_pattern(package: &Package) -> Option<String> {
    let version = package.version.as_deref()?;
    let file_name = package.location.as_deref()?.file_name()?.to_string_lossy().into_owned();
    file_name.contains(version).then(|| file_name.replacen(version, "*", 1))
}

fn is_broken_pipe(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<io::Error>().map(io::Error::kind).or_else(|| {
            cause
                .downcast_ref::<serde_json::Error>()
                .and_then(|e| e.io_error_kind())
        }) == Some(io::ErrorKind::BrokenPipe)
    })
}

fn history(housekeeper: &Housekeeper, json: bool, out: &mut impl Write) -> Result<()> {
    let entries = housekeeper.history()?;
    if json {
        serde_json::to_writer_pretty(&mut *out, &entries)?;
        writeln!(out)?;
        Ok(())
    } else {
        Ok(history::render(&entries, out)?)
    }
}

/// What the startup files set, all of it or what sets `name`, with what the running session has. Exit codes as `env`
/// documents.
fn env(
    housekeeper: &Housekeeper,
    name: Option<&str>,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let mut environment = housekeeper.environment();
    if let Some(name) = name {
        environment.settings.retain(|setting| env::sets(setting, name));
        if name != "PATH" {
            environment.paths.clear();
        }
        if let Some(session) = &mut environment.session {
            session.here.retain(|var| var.name == name);
            if let Some(menu) = &mut session.menu {
                menu.retain(|var| var.name == name);
            }
            if name != "PATH" {
                session.path.clear();
                session.menu_path = None;
            }
        }
    }
    if json {
        serde_json::to_writer_pretty(&mut *out, &environment)?;
        writeln!(out)?;
    } else if let Some(name) = name {
        if !environment.settings.is_empty() {
            env::render(&environment, home, out)?;
            writeln!(out)?;
        }
        env::render_session_value(&environment, name, out)?;
    } else {
        env::render(&environment, home, out)?;
    }
    let mut err = io::stderr().lock();
    for warning in &environment.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(match name {
        Some(name) if environment.settings.is_empty() => {
            writeln!(err, "housekeeper: no startup file sets `{name}`")?;
            ExitCode::from(2)
        }
        _ => ExitCode::SUCCESS,
    })
}

/// A shell's `PATH` worked out from its files beside the running one. Exit codes as `path` documents.
fn path(
    housekeeper: &Housekeeper,
    shell: Option<ShellArg>,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let environment = housekeeper.environment();
    let mut err = io::stderr().lock();
    for warning in &environment.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    let chosen = match shell {
        Some(shell) => environment.paths.iter().find(|path| path.reader == shell.reader()),
        None => this_shell(&environment),
    };
    let Some(chosen) = chosen else {
        let name = shell.map_or("this session's shell", |shell| path::reader_name(shell.reader()));
        writeln!(
            err,
            "housekeeper: the startup files of {name} are not read here (is it installed?)"
        )?;
        return Ok(ExitCode::from(2));
    };
    if json {
        /// What `path --json` prints.
        #[derive(Serialize)]
        struct PathJson<'a> {
            schema: u32,
            paths: &'a [ShellPath],
            session: Option<&'a [SessionFolder]>,
            menu: Option<&'a [SessionFolder]>,
            warnings: &'a [String],
        }
        let session = environment.session.as_ref();
        serde_json::to_writer_pretty(
            &mut *out,
            &PathJson {
                schema: ENVIRONMENT_SCHEMA,
                // With `--shell`, only that one.
                paths: if shell.is_some() {
                    std::slice::from_ref(chosen)
                } else {
                    &environment.paths
                },
                session: session.map(|session| session.path.as_slice()),
                menu: session.and_then(|session| session.menu_path.as_deref()),
                warnings: &environment.warnings,
            },
        )?;
        writeln!(out)?;
    } else {
        path::render_path(&environment, chosen, home, out)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// The worked-out `PATH` of the shell this session runs (from `$SHELL`), in a terminal; else the first shell read.
fn this_shell(environment: &housekeeper_core::Environment) -> Option<&ShellPath> {
    let shell = environment
        .session
        .as_ref()
        .and_then(|session| session.here.iter().find(|var| var.name == "SHELL"))
        .and_then(|var| var.value.as_deref())
        .and_then(|value| value.rsplit('/').next())
        .unwrap_or_default();
    let preferred = match shell {
        "zsh" => Reader::ZshInteractive,
        "fish" => Reader::Fish,
        "sh" | "dash" => Reader::ShLogin,
        _ => Reader::BashInteractive,
    };
    environment
        .paths
        .iter()
        .find(|path| path.reader == preferred)
        .or_else(|| environment.paths.first())
}

/// What runs for `command`. Exit codes as `which` documents.
fn which(housekeeper: &Housekeeper, command: &str, json: bool, home: &Path, out: &mut impl Write) -> Result<ExitCode> {
    // Relative paths (`./tool`) are relative to where the command runs; core wants absolute ones.
    let command = if command.contains('/') && !command.starts_with('/') {
        std::env::current_dir()?.join(command).to_string_lossy().into_owned()
    } else {
        command.to_string()
    };
    let which = housekeeper.which(&command);
    if json {
        serde_json::to_writer_pretty(&mut *out, &which)?;
        writeln!(out)?;
    } else {
        path::render_which(&which, home, out)?;
    }
    let mut err = io::stderr().lock();
    for warning in &which.programs.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    if which.aliases.is_empty() && which.programs.found.is_empty() {
        writeln!(err, "housekeeper: no alias or command named `{command}`")?;
        return Ok(ExitCode::from(2));
    }
    Ok(ExitCode::SUCCESS)
}

/// Which of a removed app's folders `leftovers --remove` moves (D38).
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum WhichFolders {
    /// Those nothing else may use (`Leftover::preselected`).
    Caches,
    /// Every folder listed, the user's settings and data included.
    All,
}

/// The folders apps that are no longer installed left behind: listed, or with `remove` (which folders, and whether to
/// skip asking) moved to the Trash. Exit codes as `leftovers` documents.
fn leftovers(
    housekeeper: &Housekeeper,
    app: Option<&str>,
    remove: Option<(WhichFolders, bool)>,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let scan = housekeeper.scan(&Selection::All);
    let mut removed = housekeeper.find_removed(&scan);
    if let Some(app) = app {
        let wanted = app.to_lowercase();
        removed.items.retain(|item| {
            item.key == app
                || item.name.to_lowercase() == wanted
                || item.title.as_ref().is_some_and(|title| title.to_lowercase() == wanted)
        });
        if removed.items.is_empty() {
            eprintln!("housekeeper: no app that is no longer installed and left a folder behind matches `{app}`.");
            return Ok(ExitCode::from(2));
        }
    }
    housekeeper.measure_removed(&mut removed, STORAGE_BUDGET);
    let Some((which, yes)) = remove else {
        if json {
            serde_json::to_writer_pretty(&mut *out, &removed)?;
            writeln!(out)?;
        } else {
            removed::render(
                &removed,
                home,
                housekeeper_core::history::unix_now(),
                out,
                &mut io::stderr().lock(),
            )?;
        }
        return Ok(ExitCode::SUCCESS);
    };

    let not_done = ExitCode::from(3);
    let chosen: Vec<(&RemovedItem, Vec<Leftover>)> = removed
        .items
        .iter()
        .map(|item| {
            let folders = item
                .folders
                .iter()
                .filter(|folder| which == WhichFolders::All || folder.preselected())
                .cloned()
                .collect::<Vec<_>>();
            (item, folders)
        })
        .filter(|(_, folders)| !folders.is_empty())
        .collect();
    if chosen.is_empty() {
        eprintln!(
            "housekeeper: no folder to move{}. Nothing was changed.",
            if which == WhichFolders::Caches {
                " (`--which all` includes settings and data)"
            } else {
                ""
            }
        );
        return Ok(not_done);
    }
    if !json {
        for (item, folders) in &chosen {
            writeln!(out, "{} ({})", item.display_name(), item.key)?;
            for folder in folders {
                writeln!(out, "  move {} to the Trash", folder.path.display())?;
            }
        }
    }
    let folders: usize = chosen.iter().map(|(_, folders)| folders.len()).sum();
    let question = format!(
        "Move {} of {} to the Trash?",
        count(folders, "folder"),
        count(chosen.len(), "app")
    );
    if !yes && !confirm("move them", &question)? {
        return Ok(not_done);
    }
    let mut entries = Vec::new();
    let mut code = ExitCode::SUCCESS;
    let mut worst = 0;
    for (item, folders) in &chosen {
        let title = item.display_name().to_string();
        let recorded = housekeeper.remove_leftovers(
            item,
            folders,
            &Cancel::default(),
            &progress(format!("Moving the leftovers of {title}")),
        );
        if !json {
            show::render_outcome(&recorded.entry, out)?;
        }
        if let Some(error) = &recorded.history_error {
            eprintln!("warning: the history could not be written: {error}");
        }
        let (rank, exit) = match recorded.entry.outcome {
            ChangeOutcome::Done => (0, ExitCode::SUCCESS),
            ChangeOutcome::NotDone => (1, not_done),
            ChangeOutcome::Failed => (2, ExitCode::from(4)),
        };
        if rank > worst {
            worst = rank;
            code = exit;
        }
        entries.push(recorded.entry);
    }
    if json {
        serde_json::to_writer_pretty(&mut *out, &entries)?;
        writeln!(out)?;
    }
    Ok(code)
}

/// The packages nothing needs any more: listed, or with `remove` (whether to skip asking) removed. Exit codes as
/// `orphans` documents.
fn orphans(
    housekeeper: &Housekeeper,
    source: Option<&str>,
    remove: Option<bool>,
    json: bool,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let scan = housekeeper.scan(&Selection::All);
    let mut found = housekeeper.orphans(&scan);
    if let Some(source) = source {
        found.sets.retain(|set| set.source.as_str() == source);
        if found.sets.is_empty() {
            eprintln!("housekeeper: source `{source}` lists no orphans.");
            return Ok(ExitCode::from(2));
        }
    }
    let Some(yes) = remove else {
        if json {
            serde_json::to_writer_pretty(&mut *out, &found)?;
            writeln!(out)?;
        } else {
            orphans::render(&found, out, &mut io::stderr().lock())?;
        }
        return Ok(ExitCode::SUCCESS);
    };

    let not_done = ExitCode::from(3);
    if found.sets.is_empty() {
        eprintln!("housekeeper: no package manager lists a package nothing needs any more. Nothing was changed.");
        return Ok(not_done);
    }
    if !json {
        orphans::render(&found, out, &mut io::sink())?;
    }
    let blocked: Vec<&str> = found
        .sets
        .iter()
        .filter(|set| !set.plan.blockers.is_empty() || set.plan.steps.is_empty())
        .map(|set| set.label.as_str())
        .collect();
    if !blocked.is_empty() {
        eprintln!(
            "housekeeper: the plan for {} is blocked, so it is not carried out.",
            blocked.join(", ")
        );
    }
    let sets: Vec<&housekeeper_core::OrphanSet> = found
        .sets
        .iter()
        .filter(|set| set.plan.blockers.is_empty() && !set.plan.steps.is_empty())
        .collect();
    if sets.is_empty() {
        eprintln!("Nothing was changed.");
        return Ok(not_done);
    }
    let packages: usize = sets.iter().map(|set| set.packages.len()).sum();
    let question = format!("Remove {}?", count(packages, "package"));
    if !yes && !confirm("remove them", &question)? {
        return Ok(not_done);
    }
    let mut entries = Vec::new();
    let mut code = ExitCode::SUCCESS;
    let mut worst = 0;
    for set in sets {
        let (rank, exit, entry) = match housekeeper.orphans_still_as_reviewed(set) {
            Err(reason) => {
                eprintln!(
                    "housekeeper: {} changed since it was shown: {reason}. Nothing was removed.",
                    set.label
                );
                (1, not_done, None)
            }
            Ok(()) => {
                let recorded = housekeeper.remove_orphans(
                    set,
                    &Cancel::default(),
                    &progress(format!("Removing the orphans of {}", set.label)),
                );
                if !json {
                    show::render_outcome(&recorded.entry, out)?;
                }
                if let Some(error) = &recorded.history_error {
                    eprintln!("warning: the history could not be written: {error}");
                }
                let (rank, exit) = match recorded.entry.outcome {
                    ChangeOutcome::Done => (0, ExitCode::SUCCESS),
                    ChangeOutcome::NotDone => (1, not_done),
                    ChangeOutcome::Failed => (2, ExitCode::from(4)),
                };
                (rank, exit, Some(recorded.entry))
            }
        };
        if rank > worst {
            worst = rank;
            code = exit;
        }
        entries.extend(entry);
    }
    if json {
        serde_json::to_writer_pretty(&mut *out, &entries)?;
        writeln!(out)?;
    }
    Ok(code)
}

/// Which caches `caches --clean` cleans when none is named.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum WhichCaches {
    /// The ticked ones (`Cache::selected`).
    Ticked,
    /// Every cache listed.
    All,
}

/// The caches: listed, or with `clean` (which, and whether to skip asking) cleaned. Exit codes as `caches` documents.
fn caches(
    housekeeper: &Housekeeper,
    named: &[String],
    limit: Option<usize>,
    clean: Option<(WhichCaches, bool)>,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let scan = housekeeper.scan(&Selection::All);
    let mut found = housekeeper.caches(&scan, STORAGE_BUDGET);
    if !named.is_empty() {
        if let Some(unknown) = named
            .iter()
            .find(|id| found.entries.iter().all(|cache| cache.id != **id))
        {
            eprintln!("housekeeper: no cache named `{unknown}` is listed (`housekeeper caches` lists them).");
            return Ok(ExitCode::from(2));
        }
        found.entries.retain(|cache| named.contains(&cache.id));
    }
    let Some((which, yes)) = clean else {
        if json {
            serde_json::to_writer_pretty(&mut *out, &found)?;
            writeln!(out)?;
        } else {
            caches::render(
                &found,
                limit,
                home,
                housekeeper_core::history::unix_now(),
                out,
                &mut io::stderr().lock(),
            )?;
        }
        return Ok(ExitCode::SUCCESS);
    };

    let not_done = ExitCode::from(3);
    let chosen: Vec<Cache> = found
        .entries
        .into_iter()
        .filter(|cache| !named.is_empty() || which == WhichCaches::All || cache.selected)
        .collect();
    if chosen.is_empty() {
        eprintln!("housekeeper: no cache is ticked (`--which all` cleans every cache listed). Nothing was changed.");
        return Ok(not_done);
    }
    if !json {
        for cache in &chosen {
            writeln!(out, "{}", cache.label)?;
            for line in caches::plan(cache) {
                writeln!(out, "  {line}")?;
            }
        }
    }
    let question = format!("Clean {}?", count(chosen.len(), "cache"));
    if !yes && !confirm("clean them", &question)? {
        return Ok(not_done);
    }
    let mut entries = Vec::new();
    let mut code = ExitCode::SUCCESS;
    let mut worst = 0;
    for recorded in housekeeper.clean_caches(&chosen, &Cancel::default(), &progress("Cleaning caches".into())) {
        if !json {
            show::render_outcome(&recorded.entry, out)?;
        }
        if let Some(error) = &recorded.history_error {
            eprintln!("warning: the history could not be written: {error}");
        }
        let (rank, exit) = match recorded.entry.outcome {
            ChangeOutcome::Done => (0, ExitCode::SUCCESS),
            ChangeOutcome::NotDone => (1, not_done),
            ChangeOutcome::Failed => (2, ExitCode::from(4)),
        };
        if rank > worst {
            worst = rank;
            code = exit;
        }
        entries.push(recorded.entry);
    }
    if json {
        serde_json::to_writer_pretty(&mut *out, &entries)?;
        writeln!(out)?;
    }
    Ok(code)
}

/// Where the disk goes, measured now or from the last time.
fn storage(
    housekeeper: &Housekeeper,
    last: bool,
    limit: Option<usize>,
    folders: bool,
    json: bool,
    home: &Path,
    out: &mut impl Write,
) -> Result<()> {
    let result = if last {
        match housekeeper.last_storage() {
            Some(result) => result,
            None => bail!("Housekeeper has not measured the storage yet; `housekeeper storage` measures"),
        }
    } else {
        let scan = housekeeper.scan(&Selection::All);
        housekeeper.storage(&scan, STORAGE_BUDGET)
    };
    if json {
        serde_json::to_writer_pretty(&mut *out, &result)?;
        writeln!(out)?;
        return Ok(());
    }
    let view = storage::View {
        limit,
        folders,
        stored: last,
    };
    Ok(storage::render(
        &result,
        &view,
        home,
        housekeeper_core::history::unix_now(),
        out,
        &mut io::stderr().lock(),
    )?)
}

fn updates(housekeeper: &Housekeeper, last: bool, json: bool, out: &mut impl Write) -> Result<()> {
    let check = if last {
        match housekeeper.last_update_check() {
            Some(check) => check,
            None => bail!("Housekeeper has not checked for updates yet; `housekeeper updates` checks"),
        }
    } else {
        housekeeper.check_updates()
    };
    if json {
        serde_json::to_writer_pretty(&mut *out, &check)?;
        writeln!(out)?;
        return Ok(());
    }
    Ok(updates::render(&check, last, out, &mut io::stderr().lock())?)
}

/// The release notes of the update `query` names. Exit codes as `notes` documents.
fn notes(housekeeper: &Housekeeper, query: &str, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    let found = housekeeper.release_notes(query);
    let code = match &found {
        NotesLookup::Update { notes: Some(_), .. } => ExitCode::SUCCESS,
        NotesLookup::Update { .. } => ExitCode::from(3),
        NotesLookup::Several { .. } => ExitCode::from(1),
        NotesLookup::None => ExitCode::from(2),
    };
    if json {
        serde_json::to_writer_pretty(&mut *out, &found)?;
        writeln!(out)?;
    } else {
        updates::render_notes(&found, query, out, &mut io::stderr().lock())?;
    }
    Ok(code)
}

/// What `update` was told.
struct UpdateOptions {
    dry_run: bool,
    yes: bool,
    json: bool,
    /// Packages the update may remove, as the root helper named them before.
    allow_removal: Vec<String>,
}

/// Plans the chosen updates and shows the plans; unless it is a dry run, asks, checks again (D37, D59), and updates
/// each source in turn, saying how each step went. Exit codes as `update` documents.
fn update(
    housekeeper: &Housekeeper,
    choice: &UpdateChoice<'_>,
    options: &UpdateOptions,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let review = housekeeper.plan_updates_allowing(choice, &options.allow_removal);
    if options.json && options.dry_run {
        serde_json::to_writer_pretty(&mut *out, &review)?;
        writeln!(out)?;
    } else if !options.json {
        updates::render_plans(&review, options.dry_run, out, &mut io::stderr().lock())?;
    }
    let blocked: Vec<&str> = review
        .plans
        .iter()
        .filter(|planned| !planned.plan.blockers.is_empty())
        .map(|planned| planned.info.label.as_ref())
        .collect();
    let refusal = if review.plans.is_empty() || !review.unmatched.is_empty() {
        Some((2, "there is nothing to update for what was asked".to_string()))
    } else if !blocked.is_empty() {
        Some((1, format!("the plan for {} is blocked", blocked.join(" and "))))
    } else {
        None
    };
    if options.dry_run {
        return Ok(refusal.map_or(ExitCode::SUCCESS, |(code, _)| ExitCode::from(code)));
    }
    if let Some((code, why)) = refusal {
        eprintln!("housekeeper: nothing was updated: {why}. Nothing was changed.");
        return Ok(ExitCode::from(code));
    }
    let not_done = ExitCode::from(3);
    let total = review.plans.iter().map(|planned| planned.plan.updates.len()).sum();
    let updates = count(total, "update");
    if !options.yes && !confirm(&format!("install {updates}"), &format!("Install {updates}?"))? {
        return Ok(not_done);
    }
    if let Err(change) = housekeeper.updates_still_as_reviewed(&review) {
        eprintln!("housekeeper: the updates changed since they were planned ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let mut entries = Vec::new();
    let mut outcomes = Vec::new();
    for planned in &review.plans {
        let label = &planned.info.label;
        let recorded = housekeeper.update(planned, &Cancel::default(), &progress(format!("Updating {label}")));
        if !options.json {
            writeln!(out, "\n{label}:")?;
            show::render_outcome(&recorded.entry, out)?;
        }
        if let Some(error) = &recorded.history_error {
            eprintln!("warning: the history could not be written: {error}");
        }
        let downloaded = recorded.entry.outcome == ChangeOutcome::Done;
        let would_remove: Vec<String> = recorded
            .entry
            .steps
            .iter()
            .flat_map(|record| record.would_remove.iter().cloned())
            .collect();
        outcomes.push(recorded.entry.outcome);
        entries.push(recorded.entry);
        if !would_remove.is_empty() {
            eprintln!(
                "housekeeper: the update of {label} would now also remove {}. To update anyway, removing them, run: {}",
                would_remove.join(", "),
                retry(choice, &options.allow_removal, &would_remove)
            );
        }
        if !downloaded {
            continue;
        }
        for after in &planned.plan.installs {
            let (outcome, entry) = install_download(housekeeper, &planned.info, after, options, out)?;
            outcomes.push(outcome);
            entries.extend(entry);
        }
    }
    if options.json {
        serde_json::to_writer_pretty(&mut *out, &entries)?;
        writeln!(out)?;
    }
    Ok(if outcomes.contains(&ChangeOutcome::Failed) {
        ExitCode::from(4)
    } else if outcomes.contains(&ChangeOutcome::NotDone) {
        not_done
    } else {
        ExitCode::SUCCESS
    })
}

/// The `housekeeper update` command that tries `choice` again, allowing `allowed` and the removals `reported`.
fn retry(choice: &UpdateChoice<'_>, allowed: &[String], reported: &[String]) -> String {
    let mut argv = vec!["housekeeper".to_string(), "update".to_string()];
    match choice {
        UpdateChoice::All => argv.push("--all".into()),
        UpdateChoice::Only(items) => argv.extend(items.iter().cloned()),
    }
    for package in allowed.iter().chain(reported) {
        argv.push("--allow-removal".into());
        argv.push(package.clone());
    }
    show::command_line(&argv)
}

/// Installs a new build an update downloaded in place of the copy it updates (D61): inspects it, shows its install
/// plan, asks unless `--yes`, checks it again and installs it. How it ended, with its history entry when it was carried
/// out; a download that is not installed is kept where it is.
fn install_download(
    housekeeper: &Housekeeper,
    source: &SourceInfo,
    after: &InstallAfter,
    options: &UpdateOptions,
    out: &mut impl Write,
) -> Result<(ChangeOutcome, Option<HistoryEntry>)> {
    let file = after.file.display();
    let not_installed = |why: &str| {
        eprintln!("housekeeper: {file} was not installed: {why}. The download is kept there.");
        Ok((ChangeOutcome::NotDone, None))
    };
    let old = match housekeeper.show(&format!("{}:{}", source.id, after.replacing)) {
        Lookup::Found(details) => details.package,
        _ => return not_installed(&format!("{} is no longer installed", after.replacing)),
    };
    let inspection = match housekeeper.inspect_replacing(&after.file, &old) {
        Ok(Some(inspection)) => inspection,
        Ok(None) => return not_installed("it is no installer format Housekeeper knows"),
        Err(error) => return not_installed(&error.to_string()),
    };
    for warning in &inspection.warnings {
        eprintln!("warning: {warning}");
    }
    if !options.json {
        writeln!(out)?;
        inspect::render(&inspection, housekeeper.system(), out)?;
    }
    if let Some(why) = inspection.refusal() {
        return not_installed(&why);
    }
    let title = inspection.display_name();
    let replaced = old
        .location
        .as_deref()
        .map_or(old.id.clone(), |path| path.display().to_string());
    if !options.yes
        && !confirm(
            &format!("install {title}"),
            &format!("Install {title} in place of {replaced}?"),
        )?
    {
        return not_installed("you did not confirm it");
    }
    if let Err(change) = housekeeper.still_as_inspected(&inspection) {
        return not_installed(&format!("it changed since it was inspected ({change})"));
    }
    let installed = housekeeper.install(
        &inspection,
        &Cancel::default(),
        &progress(format!("Installing {title}")),
    );
    if !options.json {
        writeln!(out, "\n{title}:")?;
        show::render_outcome(&installed.entry, out)?;
    }
    if let Some(error) = &installed.history_error {
        eprintln!("warning: the history could not be written: {error}");
    }
    Ok((installed.entry.outcome, Some(installed.entry)))
}

fn sources(housekeeper: &Housekeeper, json: bool, out: &mut impl Write) -> Result<()> {
    let probed = housekeeper.probe();
    if json {
        #[derive(Serialize)]
        struct Row<'a> {
            #[serde(flatten)]
            info: &'a housekeeper_core::SourceInfo,
            availability: &'a Availability,
        }
        let rows: Vec<Row> = probed
            .iter()
            .map(|(info, availability)| Row { info, availability })
            .collect();
        serde_json::to_writer_pretty(&mut *out, &rows)?;
        writeln!(out)?;
        return Ok(());
    }
    let system = housekeeper.system();
    writeln!(out, "{} ({}, {})\n", system.name, system.family, system.arch)?;
    let mut table = Table::new(["SOURCE", "ID", "STATUS"]);
    for (info, availability) in &probed {
        let status = match availability {
            Availability::Available { version: Some(v) } => format!("available, {v}"),
            Availability::Available { version: None } => "available".to_string(),
            Availability::Unavailable { reason } => format!("not available: {reason}"),
        };
        table.row([info.label.to_string(), info.id.to_string(), status]);
    }
    table.write(out)?;
    Ok(())
}

fn list(housekeeper: &Housekeeper, only: &[String], view: &View, json: bool, out: &mut impl Write) -> Result<()> {
    let known: Vec<String> = housekeeper.sources().map(|info| info.id.to_string()).collect();
    if let Some(unknown) = only.iter().find(|id| !known.contains(id)) {
        bail!("unknown source `{unknown}`; available: {}", known.join(", "));
    }
    let selection = if only.is_empty() {
        Selection::All
    } else {
        Selection::Only(only)
    };
    let filter = &view.filter;
    let mut scan = housekeeper.scan(&selection);
    let scanned = scan.packages.len();
    if view.duplicates {
        keep_duplicates(&mut scan, filter);
    } else {
        scan.packages.retain(|package| filter.keeps(package));
    }

    if json {
        serde_json::to_writer_pretty(&mut *out, &scan)?;
        writeln!(out)?;
        return Ok(());
    }

    let mut err = io::stderr().lock();
    if view.duplicates {
        let by_key: HashMap<String, &Package> = scan.packages.iter().map(|package| (package.key(), package)).collect();
        // FROM tells the copies apart: the repository or Node/Python version, or else where the install is.
        let mut table = Table::new(["APP", "NAME", "VERSION", "SOURCE", "SIZE", "FROM"]);
        for group in &scan.groups {
            let installs = group.packages.iter().filter_map(|key| by_key.get(key));
            for (n, package) in installs.enumerate() {
                let from = package
                    .origin
                    .clone()
                    .or_else(|| package.location.as_ref().map(|path| path.display().to_string()));
                table.row([
                    if n == 0 { group.name.clone() } else { String::new() },
                    package.display_name().to_string(),
                    package.version.clone().unwrap_or_default(),
                    package.source.to_string(),
                    package.size_bytes.map(human_size).unwrap_or_default(),
                    from.unwrap_or_default(),
                ]);
            }
        }
        table.write(out)?;
        writeln!(
            err,
            "\n{} installed more than once, {} installs.",
            count(scan.groups.len(), "app"),
            scan.packages.len()
        )?;
    } else {
        let mut table = Table::new(["NAME", "VERSION", "SOURCE", "SIZE"]);
        for package in &scan.packages {
            table.row([
                package.display_name().to_string(),
                package.version.clone().unwrap_or_default(),
                package.source.to_string(),
                package.size_bytes.map(human_size).unwrap_or_default(),
            ]);
        }
        table.write(out)?;
        writeln!(
            err,
            "\n{} shown of {} found{}.",
            scan.packages.len(),
            scanned,
            if filter.all {
                ""
            } else {
                " (use --all to include dependencies, libraries, runtimes and components)"
            }
        )?;
        if !scan.groups.is_empty() {
            writeln!(
                err,
                "{} installed more than once; `housekeeper list --duplicates` shows which.",
                count(scan.groups.len(), "app")
            )?;
        }
    }
    for report in &scan.sources {
        match &report.status {
            SourceStatus::Failed { error } => writeln!(err, "warning: could not read {}: {error}", report.info.label)?,
            SourceStatus::Ok { warnings, .. } => {
                for warning in warnings {
                    writeln!(err, "warning: {}: {warning}", report.info.label)?;
                }
            }
            SourceStatus::Unavailable { .. } => {}
        }
    }
    for warning in &scan.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `1 app`, `3 apps`.
fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn who(housekeeper: &Housekeeper, query: &str, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    // Relative paths (`./tool`, `bin/tool`) are relative to where the command runs; core wants absolute ones.
    let query = if query.contains('/') && !query.starts_with('/') {
        std::env::current_dir()?.join(query).to_string_lossy().into_owned()
    } else {
        query.to_string()
    };
    let answer = housekeeper.who(&query);
    if json {
        serde_json::to_writer_pretty(&mut *out, &answer)?;
        writeln!(out)?;
    } else {
        who::render(&answer, out)?;
    }
    let mut err = io::stderr().lock();
    for warning in &answer.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(match answer.found.first() {
        None => {
            writeln!(err, "housekeeper: no command or file named `{query}`")?;
            ExitCode::from(2)
        }
        Some(found) if found.owner.is_none() => ExitCode::from(1),
        Some(_) => ExitCode::SUCCESS,
    })
}

/// The file named on the command line, inspected, after printing its warnings; `None` after saying why there is no
/// inspection (no such file, an unknown format).
fn inspected(housekeeper: &Housekeeper, file: &str) -> Result<Option<Inspection>> {
    // Core wants absolute paths; a relative one is relative to where the command runs. `components` drops `./`.
    let path: PathBuf = std::env::current_dir()?.join(file).components().collect();
    match housekeeper.inspect(&path) {
        Ok(Some(inspection)) => {
            for warning in &inspection.warnings {
                eprintln!("warning: {warning}");
            }
            Ok(Some(inspection))
        }
        Ok(None) => {
            eprintln!(
                "housekeeper: {} is no installer format Housekeeper knows",
                path.display()
            );
            Ok(None)
        }
        Err(error) => {
            eprintln!("housekeeper: {error}");
            Ok(None)
        }
    }
}

fn inspect(housekeeper: &Housekeeper, file: &str, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    let Some(inspection) = inspected(housekeeper, file)? else {
        return Ok(ExitCode::from(2));
    };
    if json {
        serde_json::to_writer_pretty(&mut *out, &inspection)?;
        writeln!(out)?;
    } else {
        inspect::render(&inspection, housekeeper.system(), out)?;
    }
    let blocked = inspection
        .install
        .as_ref()
        .is_some_and(|plan| !plan.blockers.is_empty());
    Ok(if inspection.fit == housekeeper_core::Fit::Fits && !blocked {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Inspects the file, shows its plan, asks, checks the file and the plan again (D37, D47), installs, and says how each
/// step went. Exit codes as `install` documents.
fn install(housekeeper: &Housekeeper, file: &str, yes: bool, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    let Some(inspection) = inspected(housekeeper, file)? else {
        return Ok(ExitCode::from(2));
    };
    if !json {
        inspect::render(&inspection, housekeeper.system(), out)?;
    }
    let not_done = ExitCode::from(3);
    let title = inspection.display_name();
    if let Some(why) = inspection.refusal() {
        eprintln!("housekeeper: {title} is not installed: {why}. Nothing was changed.");
        return Ok(not_done);
    }
    if !yes && !confirm(&format!("install {title}"), &format!("Install {title}?"))? {
        return Ok(not_done);
    }
    if let Err(change) = housekeeper.still_as_inspected(&inspection) {
        eprintln!("housekeeper: {title} changed since it was inspected ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let installed = housekeeper.install(
        &inspection,
        &Cancel::default(),
        &progress(format!("Installing {title}")),
    );
    finish(&installed, json, out)
}

/// The value of the variable `name`, from standard input: asked for on a terminal, and not shown as it is typed when
/// the name looks like a secret (D65); otherwise all of it, less a line break at the end.
fn read_value(name: &str) -> io::Result<String> {
    let mut value = String::new();
    if !io::stdin().is_terminal() {
        io::stdin().read_to_string(&mut value)?;
        let value = value
            .strip_suffix('\n')
            .map_or(value.as_str(), |rest| rest.strip_suffix('\r').unwrap_or(rest));
        return Ok(value.to_string());
    }
    let hidden = if is_secret(name) { Hidden::new()? } else { None };
    eprint!(
        "Value of {name}{}: ",
        if hidden.is_some() {
            " (not shown as you type it)"
        } else {
            ""
        }
    );
    io::stdin().read_line(&mut value)?;
    if hidden.is_some() {
        eprintln!();
    }
    Ok(value.trim_end_matches(['\r', '\n']).to_string())
}

/// The terminal not showing what is typed, for as long as this lives.
struct Hidden(#[cfg(unix)] rustix::termios::Termios);

impl Hidden {
    /// `None` where the terminal cannot be told not to show it.
    fn new() -> io::Result<Option<Self>> {
        #[cfg(unix)]
        {
            use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
            let shown = tcgetattr(io::stdin())?;
            let mut hidden = shown.clone();
            hidden.local_modes.remove(LocalModes::ECHO);
            tcsetattr(io::stdin(), OptionalActions::Now, &hidden)?;
            Ok(Some(Self(shown)))
        }
        #[cfg(not(unix))]
        Ok(None)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        #[cfg(unix)]
        let _ = rustix::termios::tcsetattr(io::stdin(), rustix::termios::OptionalActions::Now, &self.0);
    }
}

/// Asks `question` on the terminal; `false` (after saying so) when the answer is not yes or there is no terminal to
/// ask on, where `--yes` would `doing` without asking.
fn confirm(doing: &str, question: &str) -> io::Result<bool> {
    if !io::stdin().is_terminal() {
        eprintln!("housekeeper: add --yes to {doing} without being asked. Nothing was changed.");
        return Ok(false);
    }
    eprint!("\n{question} [y/N] ");
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let yes = matches!(answer.trim().to_lowercase().as_str(), "y" | "yes");
    if !yes {
        eprintln!("Nothing was changed.");
    }
    Ok(yes)
}

/// What the operation queue says, on standard error: who holds a lock the change waits for, and `doing` when it starts.
fn progress(doing: String) -> impl Fn(Event) + Sync {
    move |event| match event {
        Event::Waiting { holder, .. } => eprintln!(
            "Waiting for {} to let go of {}…",
            match (&holder.program, holder.pid) {
                (Some(program), Some(pid)) => format!("{program} (process {pid})"),
                _ => "another program".to_string(),
            },
            holder.lock.display()
        ),
        Event::Started { .. } => eprintln!("{doing}…"),
        Event::Finished { .. } | Event::Cancelled { .. } => {}
    }
}

/// Says how each step of a carried-out change went (or prints its history entry as JSON), and gives the exit code for
/// how it ended: 0 done, 3 not done, 4 failed.
fn finish(recorded: &Recorded, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    if json {
        serde_json::to_writer_pretty(&mut *out, &recorded.entry)?;
        writeln!(out)?;
    } else {
        show::render_outcome(&recorded.entry, out)?;
    }
    if let Some(error) = &recorded.history_error {
        eprintln!("warning: the history could not be written: {error}");
    }
    Ok(match recorded.entry.outcome {
        ChangeOutcome::Done => ExitCode::SUCCESS,
        ChangeOutcome::NotDone => ExitCode::from(3),
        ChangeOutcome::Failed => ExitCode::from(4),
    })
}

fn show(housekeeper: &Housekeeper, query: &str, all_files: bool, json: bool, out: &mut impl Write) -> Result<ExitCode> {
    lookup(housekeeper, query, "show", json, out, |details, out| {
        let mut details = details.clone();
        details.last_sign = housekeeper.last_sign_of(&details.package.key());
        if json {
            serde_json::to_writer_pretty(&mut *out, &details)?;
            writeln!(out)?;
        } else {
            show::render(&details, all_files, out)?;
        }
        Ok(ExitCode::SUCCESS)
    })
}

/// What `remove --dry-run --json` prints: the item, its plan and its leftovers.
#[derive(Serialize)]
struct DryRun<'a> {
    package: &'a Package,
    removal: &'a Option<RemovalPlan>,
    leftovers: &'a Leftovers,
    warnings: &'a [String],
}

/// Which leftover folders a removal moves to the Trash (D38).
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum LeftoverChoice {
    /// Those nothing else may use (`Leftover::preselected`).
    Caches,
    None,
    /// Every folder listed, the user's settings and data included.
    All,
}

/// Which startup-file lines a removal takes out (D66).
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum LineChoice {
    /// Those that only point at the item or that its installer added (`ShellLine::preselected`).
    ItsOwn,
    None,
    /// Every line listed that can come out on its own.
    All,
}

/// What `remove` was told.
struct RemoveOptions {
    dry_run: bool,
    yes: bool,
    leftovers: LeftoverChoice,
    lines: LineChoice,
    json: bool,
}

fn remove(housekeeper: &Housekeeper, query: &str, options: &RemoveOptions, out: &mut impl Write) -> Result<ExitCode> {
    let command = if options.dry_run { "remove --dry-run" } else { "remove" };
    lookup(housekeeper, query, command, options.json, out, |details, out| {
        housekeeper.measure_leftovers(&mut details.leftovers, MEASURE_BUDGET);
        if options.json && options.dry_run {
            let dry_run = DryRun {
                package: &details.package,
                removal: &details.removal,
                leftovers: &details.leftovers,
                warnings: &details.warnings,
            };
            serde_json::to_writer_pretty(&mut *out, &dry_run)?;
            writeln!(out)?;
            return Ok(ExitCode::SUCCESS);
        }
        if !options.json {
            show::render_removal(details, options.dry_run, out)?;
        }
        if options.dry_run {
            return Ok(ExitCode::SUCCESS);
        }
        carry_out(housekeeper, details, options, out)
    })
}

/// Asks, checks the plan again (D37), removes, and says how each step went. Exit codes as `remove` documents.
fn carry_out(
    housekeeper: &Housekeeper,
    details: &Details,
    options: &RemoveOptions,
    out: &mut impl Write,
) -> Result<ExitCode> {
    let not_done = ExitCode::from(3);
    let title = details.package.display_name().to_string();
    let plan = details.removal.clone().unwrap_or_else(RemovalPlan::unknown);
    if !plan.blockers.is_empty() || plan.steps.is_empty() {
        let why = if plan.steps.is_empty() {
            "nothing records how it is removed".to_string()
        } else {
            plan.blockers.join("; ")
        };
        eprintln!("housekeeper: {title} is not removed: {why}. Nothing was changed.");
        return Ok(not_done);
    }
    let chosen: Vec<Leftover> = details
        .leftovers
        .folders
        .iter()
        .filter(|folder| match options.leftovers {
            LeftoverChoice::Caches => folder.preselected(),
            LeftoverChoice::None => false,
            LeftoverChoice::All => true,
        })
        .cloned()
        .collect();
    let lines: Vec<ShellLine> = details
        .leftovers
        .shell_lines
        .iter()
        .filter(|line| match options.lines {
            LineChoice::ItsOwn => line.preselected(),
            LineChoice::None => false,
            LineChoice::All => line.stays.is_none(),
        })
        .cloned()
        .collect();
    let mut also = Vec::new();
    if !chosen.is_empty() {
        also.push(format!("move {} to the Trash", count(chosen.len(), "leftover folder")));
    }
    if !lines.is_empty() {
        also.push(format!("take {} out of your startup files", count(lines.len(), "line")));
    }
    let also = match also.as_slice() {
        [] => String::new(),
        parts => format!(", then {}", parts.join(" and ")),
    };
    if !options.yes && !confirm(&format!("remove {title}"), &format!("Remove {title}{also}?"))? {
        return Ok(not_done);
    }
    if let Err(change) = housekeeper.still_as_reviewed(details) {
        eprintln!("housekeeper: {title} changed since its removal was planned ({change}). Nothing was changed.");
        return Ok(not_done);
    }
    let removal = housekeeper.remove(
        details,
        &chosen,
        &lines,
        &Cancel::default(),
        &progress(format!("Removing {title}")),
    );
    finish(&removal, options.json, out)
}

/// Finds the one item `query` names and hands it to `found`, whose exit code it returns, or lists the items it matches
/// (exit 1) or says nothing matches (exit 2). `command` is the subcommand to suggest with an item's ID.
fn lookup<W: Write>(
    housekeeper: &Housekeeper,
    query: &str,
    command: &str,
    json: bool,
    out: &mut W,
    found: impl FnOnce(&mut Details, &mut W) -> Result<ExitCode>,
) -> Result<ExitCode> {
    match housekeeper.show(query) {
        Lookup::Found(mut details) => {
            for warning in &details.warnings {
                eprintln!("warning: {warning}");
            }
            found(&mut details, out)
        }
        Lookup::Several(packages) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, &packages)?;
                writeln!(out)?;
            } else {
                show::render_several(&packages, out)?;
            }
            eprintln!(
                "housekeeper: {} installed items match `{query}`; pick one by its ID (`housekeeper {command} {}`).",
                packages.len(),
                packages.first().map(Package::key).unwrap_or_default()
            );
            Ok(ExitCode::from(1))
        }
        Lookup::NotFound => {
            eprintln!("housekeeper: nothing installed matches `{query}`");
            Ok(ExitCode::from(2))
        }
    }
}
