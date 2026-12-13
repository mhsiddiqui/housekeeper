//! An operating system: what it is and which sources it has.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::defaults::{DefaultPlan, RawDefault};
use crate::environment::{Keyring, OwnFiles, StartupFiles};
use crate::helper::{PackageCache, PackageHold, PackageInstall, PackageRemoval, PackageUpgrade, RootHelper};
use crate::host::Host;
use crate::icon::{IconChoice, IconPlan};
use crate::inspect::Recognised;
use crate::leftovers::LeftoverKind;
use crate::model::{Launcher, Metainfo, Package, SystemInfo};
use crate::queue::PackageLock;
use crate::remove::Step;
use crate::source::{ScanContext, Source, SourceError};
use crate::startup::RawStartup;
use crate::update::{ReleaseNotes, Update};
use crate::update_plan::UpdatePlan;
use crate::usage::RecentApp;

/// Implemented once per operating system (`LinuxPlatform`, later macOS and Windows).
pub trait Platform: Send + Sync {
    fn system(&self) -> &SystemInfo;

    /// Every source that applies to this system, in display order. Sources still probe for availability.
    /// Shared (`Arc`) so a source can be given another one to work with, such as the native package manager.
    fn sources(&self) -> &[Arc<dyn Source>];

    /// Every entry of the application menu, as the menu sees it: one per id, the one that takes precedence.
    /// Entries that could not be read are reported through `scan.warn` and left out.
    fn launchers(&self, _host: &Host, _scan: &ScanContext<'_>) -> Vec<Launcher> {
        Vec::new()
    }

    /// Every app catalog entry installed on disk. Entries that could not be read are reported through `scan.warn`
    /// and left out.
    fn metainfo(&self, _host: &Host, _scan: &ScanContext<'_>) -> Vec<Metainfo> {
        Vec::new()
    }

    /// Directories whose programs are commands (logical, absolute): the `PATH`, and on systems that have them the
    /// standard program directories a session's `PATH` sometimes lacks.
    fn command_dirs(&self, host: &Host) -> Vec<PathBuf> {
        path_dirs(host)
    }

    /// The per-user folders programs keep their state in, one subfolder per program, with what they hold
    /// (`~/.config` holds settings). A subfolder named after an item outside a sandbox is one of its leftovers; a
    /// source's own such folders come from [`Source::leftover_roots`].
    fn leftover_roots(&self, _host: &Host) -> Vec<(PathBuf, LeftoverKind)> {
        Vec::new()
    }

    /// Names (lowercase) of subfolders of the leftover roots that several programs share (`fonts`), so never one
    /// item's leftover even when an item carries the name.
    fn shared_state_folders(&self) -> &'static [&'static str] {
        &[]
    }

    /// How the system's package tool removes packages, for the root helper (D25); `None` when the system has no tool
    /// Housekeeper can use.
    fn package_removal(&self) -> Option<&dyn PackageRemoval> {
        None
    }

    /// How the system's package tool installs the system's own package files, for the root helper (D46, D47); `None`
    /// when the system has no tool Housekeeper can use.
    fn package_install(&self) -> Option<&dyn PackageInstall> {
        None
    }

    /// How the system's package tool updates packages, for the root helper (D59); `None` when the system has no tool
    /// Housekeeper can use.
    fn package_upgrade(&self) -> Option<&dyn PackageUpgrade> {
        None
    }

    /// How the system's package tool holds packages, for the root helper (D60); `None` when it keeps no holds
    /// Housekeeper can change.
    fn package_hold(&self) -> Option<&dyn PackageHold> {
        None
    }

    /// How the system's package tool empties its cache of downloaded packages, for the root helper (D69); `None` when
    /// Housekeeper cannot clean the system's.
    fn package_cache(&self) -> Option<&dyn PackageCache> {
        None
    }

    /// A folder only root may change, where the root helper keeps its copy of a package file while installing it
    /// (D47); `None` when the system has none.
    fn helper_staging(&self) -> Option<&'static str> {
        None
    }

    /// The lock of `backend` (a package tool's name, `apt`) that changes must wait for while another program holds it
    /// (D6); `None` when the backend has none Housekeeper can see.
    fn package_lock(&self, _backend: &str) -> Option<&dyn PackageLock> {
        None
    }

    /// How front ends reach the root helper (D4, D40); `None` when the system has none.
    fn root_helper(&self) -> Option<&dyn RootHelper> {
        None
    }

    /// Folders the system is made of (`/usr`, `/etc`): the root helper never trashes one of them, nor a folder that
    /// holds one.
    fn system_paths(&self) -> &'static [&'static str] {
        &[]
    }

    /// Folders that hold users' own files (`/home`): the root helper never trashes anything inside them, since what is
    /// there is removed by its user.
    fn home_paths(&self) -> &'static [&'static str] {
        &[]
    }

    /// What starts when the user logs in: desktop entries in the autostart folders and enabled services of the user's
    /// service manager (D71), each with the file that decides it. Entries and folders that cannot be read are left out.
    fn startup_entries(&self, _host: &Host) -> Vec<RawStartup> {
        Vec::new()
    }

    /// The apps that opened a document, from the platform's list of recent documents, with the last time each did (D74);
    /// empty when it keeps none.
    fn recent_apps(&self, _host: &Host) -> Vec<RecentApp> {
        Vec::new()
    }

    /// The steps that turn `entry` on or off at login (D72), each run as the user and each that changes a file keeping
    /// a copy first; `Err` says why it cannot be done (a service of the user's service manager, a condition the entry
    /// has).
    fn startup_plan(&self, _host: &Host, _entry: &RawStartup, _enable: bool) -> Result<Vec<Step>, String> {
        Err("this system cannot change what starts at login".into())
    }

    /// The steps that make `app` (a desktop entry ID) the app that opens `mime` (D72); `Err` says why it cannot be
    /// done.
    fn default_plan(&self, _host: &Host, _mime: &str, _app: &str) -> Result<DefaultPlan, String> {
        Err("this system cannot change which app opens a type".into())
    }

    /// Which app opens each kind of file and link (D71): the types the user chose an app for and the types a menu lists
    /// apps for, each with the app that opens it now and the others that could.
    fn default_apps(&self, _host: &Host) -> Vec<RawDefault> {
        Vec::new()
    }

    /// The startup files each shell and the graphical session read, in the order each reads them, with the syntax
    /// each is written in (D62): only for shells installed here. A file a startup file loads is not listed; the
    /// reader follows it.
    fn environment_files(&self, _host: &Host) -> Vec<StartupFiles> {
        Vec::new()
    }

    /// The `PATH` a login starts with before any startup file changes it (D64).
    fn login_path(&self, _host: &Host) -> Vec<PathBuf> {
        Vec::new()
    }

    /// What the session manager says apps started from the menu get now (D62), as `(name, value)`; `None` when the
    /// system has no session manager Housekeeper can ask.
    fn menu_environment(&self, _host: &Host) -> Option<Result<Vec<(String, String)>, SourceError>> {
        None
    }

    /// Where Housekeeper writes the environment entries the user sets with it, and the startup files that load the
    /// shells' one (D63); `None` when the platform has no such files.
    fn own_environment(&self, _host: &Host) -> Option<OwnFiles> {
        None
    }

    /// The system keyring, where a variable's value can be kept instead of a startup file (D65); `None` when there is
    /// none Housekeeper can use.
    fn keyring(&self) -> Option<&dyn Keyring> {
        None
    }

    /// What an installer file is (`path` logical, absolute, a regular file), told from its name and first bytes, with
    /// what is inside as far as the file or its format's own tool says (D45); `Ok(None)` when it has no installer
    /// format the platform knows. Nothing in the file is run.
    fn recognise_file(&self, _host: &Host, _path: &Path) -> Result<Option<Recognised>, SourceError> {
        Ok(None)
    }

    /// The folder the user's downloads go to (logical, absolute), where installer files usually wait; `None` when the
    /// system names none.
    fn download_dir(&self, _host: &Host) -> Option<PathBuf> {
        None
    }

    /// The ids of the sources that can hold Housekeeper in a way that lets its own releases be compared with it (a
    /// package manager's package, an AppImage it keeps): the only ones [`crate::Housekeeper::check_own_update`] reads.
    fn own_sources(&self) -> &'static [&'static str] {
        &[]
    }

    /// Housekeeper's own newer release, when `package` (an installed one, from a source) is Housekeeper and a release
    /// newer than its version is published (D76): an update whose `origin` is [`crate::update::OWN_ORIGIN`]. `Ok(None)`
    /// when `package` is not Housekeeper, or is the newest. May ask the web.
    fn own_update(&self, _host: &Host, _package: &Package) -> Result<Option<Update>, SourceError> {
        Ok(None)
    }

    /// How `update` (from [`own_update`](Self::own_update)) of `package` would be fetched and installed: the release's
    /// file for how `package` was installed is downloaded, checked against its published checksum, and installed
    /// through the install review (D61).
    fn plan_own_update(&self, _host: &Host, package: &Package, _update: &Update) -> Result<UpdatePlan, SourceError> {
        Err(SourceError::parse(
            package.name.as_str(),
            "this system has no way to update Housekeeper itself".to_string(),
        ))
    }

    /// What is new in Housekeeper's release `update` offers, as the release's text.
    fn own_notes(&self, _host: &Host, _update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        Ok(None)
    }

    /// The image file of the icon `name` (logical, absolute): a name in the icon theme (`firefox`) or an absolute path,
    /// as launchers give it. `None` when there is none.
    fn icon_file(&self, _host: &Host, _name: &str) -> Option<PathBuf> {
        None
    }

    /// How the icon `launcher` shows in the menu would become `choice` (D56): steps the user runs, what blocks them
    /// and what to know. `None` when the platform cannot change a launcher's icon.
    fn icon_plan(&self, _host: &Host, _launcher: &Launcher, _choice: &IconChoice) -> Option<IconPlan> {
        None
    }

    /// Files Housekeeper made for `launcher` to change its icon (logical, absolute), which go with the app (D56).
    fn made_for_launcher(&self, _host: &Host, _launcher: &Launcher) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// The absolute directories of the `PATH`, in order, without repeats.
pub fn path_dirs(host: &Host) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in host.var("PATH").unwrap_or_default().split(':') {
        let dir = PathBuf::from(dir);
        if dir.starts_with("/") && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}
