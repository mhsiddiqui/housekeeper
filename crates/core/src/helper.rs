//! What Housekeeper's root helper does (decisions D4, D25, D31, D40, D47): one typed operation in, one reply out.
//!
//! The helper binary reads a [`HelperRequest`] as JSON on its standard input, hands it to [`carry_out`] and prints the
//! [`HelperReply`]. Everything it is given is checked here: the package tool must be this system's (or a source's own
//! tool that needs root, D54), every package name must be a plain name the package database lists as installed, and the
//! helper builds the command itself; a path to trash must be a plain one, no package's, and not part of the system; a
//! package file is installed from the helper's own copy, only when the copy is the file that was inspected and a package
//! of the system's own format. Nothing from the caller ever becomes an option or a shell string.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::command::Cmd;
use crate::history::unix_now;
use crate::host::Host;
use crate::platform::Platform;
use crate::remove::UpgradeTo;
use crate::source::SourceError;
use crate::trash::trash;
use crate::update::CHECK_TIMEOUT;
use crate::update_plan::UpdateSimulation;

/// Version of the request and reply format. A helper refuses requests of another version, so a front end and a helper
/// from different releases never misread each other.
pub const HELPER_PROTOCOL: u32 = 1;

/// Most packages one request may remove.
pub const MAX_PACKAGES: usize = 100;

/// Most packages one request may update, or a whole-system update may have been reviewed to bring.
pub const MAX_UPGRADES: usize = 5000;

/// How long one step of a change (a package tool removing, installing or updating, an uninstaller) may take before it
/// is stopped.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// The longest one request may take: an update first refreshes the repository data and asks the tool what it takes,
/// each within [`CHECK_TIMEOUT`], then runs its step. A front end waits this long, and time for the password prompt.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(STEP_TIMEOUT.as_secs() + 2 * CHECK_TIMEOUT.as_secs());

/// What a front end asks the helper to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperRequest {
    /// [`HELPER_PROTOCOL`] of the front end that wrote it.
    pub protocol: u32,
    pub operation: HelperOperation,
}

/// One change that needs root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HelperOperation {
    /// Removes installed packages through the system's package tool: the `tool` and `packages` of a plan's
    /// [`Action::RemovePackages`](crate::remove::Action::RemovePackages) step, and nothing else.
    RemovePackages { tool: String, packages: Vec<String> },
    /// Moves a file or folder outside every home folder to root's Trash: a plan's
    /// [`Action::Trash`](crate::remove::Action::Trash) step for the helper (an AppImage in `/opt`, a recipe's folder).
    Trash { path: PathBuf },
    /// Installs a package file of the system's own format through the system's package tool: the `tool` and `file` of
    /// a plan's [`Action::InstallPackageFile`](crate::remove::Action::InstallPackageFile) step, and the SHA-256
    /// checksum the file had when it was inspected (D47). The helper installs its own copy, and only if the copy has
    /// that checksum.
    InstallPackageFile {
        tool: String,
        file: PathBuf,
        sha256: String,
    },
    /// Updates installed packages through a package tool to the versions reviewed (D59): the `tool` and `packages` of
    /// a plan's [`Action::UpgradePackages`](crate::remove::Action::UpgradePackages) step, and `removes`, the packages
    /// the reviewed plan showed the update removing. The helper refreshes the system's repository data, asks the tool
    /// as root what the update takes, and refuses when it would remove anything else.
    UpgradePackages {
        tool: String,
        packages: Vec<UpgradeTo>,
        #[serde(default)]
        removes: Vec<String>,
    },
    /// Updates the whole system through its package tool (D58, D59): the `tool` of a plan's
    /// [`Action::UpgradeSystem`](crate::remove::Action::UpgradeSystem) step; `brings`, every package and version the
    /// reviewed plan showed it installing, when the tool could tell the user; and `removes`, the packages it showed it
    /// removing. The helper refuses when the update, asked again as root, would install anything else or another
    /// version, or remove anything else.
    UpgradeSystem {
        tool: String,
        #[serde(default)]
        brings: Option<Vec<UpgradeTo>>,
        #[serde(default)]
        removes: Vec<String>,
    },
    /// Holds an installed package at its version (`hold`) or releases it with the tool's own holds (D60): the `tool`,
    /// `package` and `hold` of a plan's [`Action::HoldPackage`](crate::remove::Action::HoldPackage) step.
    HoldPackage { tool: String, package: String, hold: bool },
    /// Empties the system's package tool's cache of downloaded packages and repository data with the tool's own
    /// command (D69): the `tool` of a plan's [`Action::CleanPackageCache`](crate::remove::Action::CleanPackageCache)
    /// step, and nothing else. What goes is what the tool downloaded and can download again.
    CleanPackageCache { tool: String },
}

/// How a front end reaches the root helper: through `pkexec`, which asks for an administrator's password, or directly
/// when it already runs as root.
pub trait RootHelper: Send + Sync {
    /// The helper's reply to `request`, or why it could not be asked (not installed, authentication refused).
    fn ask(&self, host: &Host, request: &HelperRequest) -> Result<HelperReply, String>;

    /// Why the helper cannot be asked at all on this machine (it is not installed, nothing can start it as root), or
    /// `None` when it can. Asks nothing and changes nothing.
    fn unavailable(&self, _host: &Host) -> Option<String> {
        None
    }
}

/// The effective user ID in a Linux `/proc/<pid>/status`: the second number of its `Uid:` line (real, effective, saved,
/// file system).
pub fn effective_uid(status: &str) -> Option<&str> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1))
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum HelperReply {
    /// The command ran and succeeded.
    Done {
        command: Vec<String>,
        stdout: String,
        stderr: String,
    },
    /// The command ran and failed, or could not be run (`code` is `None`; `stderr` says why).
    Failed {
        command: Vec<String>,
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    /// Nothing was run: the request was not valid, or not true of this system. For an update, `would_remove` lists the
    /// packages it would now also remove, which the reviewed plan did not show, when that is why.
    Refused {
        reason: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        would_remove: Vec<String>,
    },
}

impl HelperReply {
    pub fn refused(reason: impl Into<String>) -> Self {
        Self::Refused {
            reason: reason.into(),
            would_remove: Vec::new(),
        }
    }

    /// The helper's exit code: 0 done, 1 failed, 2 refused.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Done { .. } => 0,
            Self::Failed { .. } => 1,
            Self::Refused { .. } => 2,
        }
    }
}

/// What the root helper needs from the system's package tool (D24, D25): whether a package is installed, asked of the
/// package database, and the command that removes packages. The same command is shown in removal plans.
pub trait PackageRemoval: Send + Sync {
    /// The tool's name in plans (`apt`), as in [`Action::RemovePackages`](crate::remove::Action::RemovePackages).
    fn tool(&self) -> &'static str;

    /// Whether the package database lists `package` (a name as the plan gives it) as installed.
    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError>;

    /// The command that removes `packages`: the tool's fixed arguments followed by the names.
    fn command(&self, packages: &[String]) -> Vec<String>;
}

/// What the root helper needs to install package files with the system's package tool (D46, D47): the formats it
/// installs and the command that installs one file. The same command is shown in install plans.
pub trait PackageInstall: PackageRemoval {
    /// The formats it installs, as `FormatInfo::id` (`deb`).
    fn formats(&self) -> &'static [&'static str];

    /// The command that installs the file at `file` (logical, absolute): the tool's fixed arguments, then the file's
    /// path. May read the file (whether it is signed) to pick the arguments.
    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError>;

    /// The name ending of a file kept beside a package file that installing it needs too (snap's `assert`: the
    /// store's signatures). The helper copies it beside its own copy when there is one.
    fn companion(&self) -> Option<&'static str> {
        None
    }

    /// A command to run before [`install_command`](Self::install_command) for the file at `file` (snap acknowledges
    /// the signatures beside it), or `None`.
    fn before_install(&self, _host: &Host, _file: &Path) -> Option<Vec<String>> {
        None
    }
}

/// What the root helper needs to update packages with a package tool (D59). The same commands are shown in update
/// plans.
pub trait PackageUpgrade: PackageRemoval {
    /// The command that refreshes the system's repository data before an update (`apt-get update`), or `None` when the
    /// update does that itself.
    fn refresh(&self) -> Option<Vec<String>> {
        None
    }

    /// What updating `packages` (or, with `None`, the whole system) would take, asked of the tool against the system's
    /// own repository data; `None` when the tool cannot tell.
    fn simulate(&self, _host: &Host, _packages: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
        None
    }

    /// The command that updates `packages` to the versions given, or `None` when the tool updates only the whole
    /// system here.
    fn upgrade_command(&self, host: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>>;

    /// The command that updates the whole system, or `None` when the tool updates packages by name here.
    fn system_command(&self, host: &Host) -> Option<Vec<String>>;
}

/// What the root helper needs to hold packages with a package tool's own holds (D60). The same command is shown in
/// hold plans.
pub trait PackageHold: PackageRemoval {
    /// The command that holds `package` at its version (`hold`) or releases it, or `None` when the tool here cannot
    /// (dnf4 without its versionlock plugin).
    fn hold_command(&self, host: &Host, package: &str, hold: bool) -> Option<Vec<String>>;
}

/// What the root helper needs to empty a package tool's cache (D69): the folders it fills, so a front end can say how
/// much that is, and the command that empties it. The same command is shown in cleaning plans.
pub trait PackageCache: PackageRemoval {
    /// The folders the tool keeps downloaded packages and repository data in (logical, absolute). A front end sizes
    /// the ones that exist.
    fn cache_folders(&self) -> Vec<PathBuf>;

    /// The command that empties them: the tool's own, with fixed arguments and nothing from the caller.
    fn clean_command(&self) -> Vec<String>;

    /// What cleaning leaves, when it is not everything in [`cache_folders`](Self::cache_folders) (pacman keeps the
    /// packages that are installed).
    fn keeps(&self) -> Option<&'static str> {
        None
    }
}

/// Checks `request` against `platform` and carries it out on `host`.
pub fn carry_out(platform: &dyn Platform, host: &Host, request: &HelperRequest) -> HelperReply {
    if request.protocol != HELPER_PROTOCOL {
        return HelperReply::refused(format!(
            "the request is in version {} of the helper's format; this helper reads version {HELPER_PROTOCOL}",
            request.protocol
        ));
    }
    match &request.operation {
        HelperOperation::RemovePackages { tool, packages } => remove_packages(platform, host, tool, packages),
        HelperOperation::Trash { path } => trash_system_path(platform, host, path),
        HelperOperation::InstallPackageFile { tool, file, sha256 } => {
            install_package_file(platform, host, tool, file, sha256)
        }
        HelperOperation::UpgradePackages {
            tool,
            packages,
            removes,
        } => upgrade_packages(platform, host, tool, packages, removes),
        HelperOperation::UpgradeSystem { tool, brings, removes } => {
            upgrade_system(platform, host, tool, brings.as_deref(), removes)
        }
        HelperOperation::HoldPackage { tool, package, hold } => hold_package(platform, host, tool, package, *hold),
        HelperOperation::CleanPackageCache { tool } => clean_package_cache(platform, host, tool),
    }
}

/// An absolute path without `.` or `..` in it.
fn is_plain(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

/// Empties the cache of the system's package tool named `tool`, with the tool's own command.
fn clean_package_cache(platform: &dyn Platform, host: &Host, tool: &str) -> HelperReply {
    match platform.package_cache() {
        Some(cache) if cache.tool() == tool => run_tool(host, tool, cache.clean_command()),
        _ => HelperReply::refused(format!(
            "this system has no package tool named {tool} whose cache Housekeeper cleans"
        )),
    }
}

/// Trashes `path` when it is a plain absolute path at least two folders deep, holds no symbolic link, is not (and
/// holds no) folder the system is made of, and no package owns it (a package's files go with the package).
fn trash_system_path(platform: &dyn Platform, host: &Host, path: &Path) -> HelperReply {
    let shown = path.display();
    if !is_plain(path) {
        return HelperReply::refused(format!("{shown} is not a plain absolute path"));
    }
    if path.components().count() < 3 {
        return HelperReply::refused(format!("{shown} is too close to the root folder"));
    }
    if platform
        .system_paths()
        .iter()
        .any(|system| Path::new(system).starts_with(path))
    {
        return HelperReply::refused(format!("{shown} is, or holds, a folder the system is made of"));
    }
    if platform.home_paths().iter().any(|home| path.starts_with(home)) {
        return HelperReply::refused(format!("{shown} is in a home folder; its user removes it, not root"));
    }
    if host.canonical(path) != path {
        return HelperReply::refused(format!("{shown} has a symbolic link in its path"));
    }
    if host.symlink_metadata(path).is_none() {
        return HelperReply::refused(format!("{shown} is not there"));
    }
    for lookup in platform.sources().iter().filter_map(|source| source.owner_lookup()) {
        match lookup.owners(host, &[path.to_path_buf()]) {
            Ok(owners) => {
                if let Some(owner) = owners.values().flatten().next() {
                    return HelperReply::refused(format!("{shown} belongs to the package {owner}, which removes it"));
                }
            }
            Err(e) => return HelperReply::refused(format!("could not check which package owns {shown}: {e}")),
        }
    }
    let command = vec!["trash".to_string(), shown.to_string()];
    match trash(host, path, unix_now()) {
        Ok(trashed) => HelperReply::Done {
            command,
            stdout: format!("moved to {}\n", trashed.to.display()),
            stderr: String::new(),
        },
        Err(e) => HelperReply::Failed {
            command,
            code: None,
            stdout: String::new(),
            stderr: e.to_string(),
        },
    }
}

/// The package tool named `tool`: the system's, or a source's own that needs root (D54).
fn removal_tool<'a>(platform: &'a dyn Platform, tool: &str) -> Result<&'a dyn PackageRemoval, String> {
    let found = platform
        .package_removal()
        .into_iter()
        .chain(platform.sources().iter().filter_map(|source| source.package_removal()))
        .find(|removal| removal.tool() == tool);
    match (found, platform.package_removal()) {
        (Some(removal), _) => Ok(removal),
        (None, Some(system)) => Err(format!(
            "this system's packages are removed with {}, not {tool}",
            system.tool()
        )),
        (None, None) => Err("this system has no package tool Housekeeper can remove packages with".into()),
    }
}

/// The package tool named `tool` that installs package files: the system's, or a source's own that needs root (D54).
fn install_tool<'a>(platform: &'a dyn Platform, tool: &str) -> Result<&'a dyn PackageInstall, String> {
    let found = platform
        .package_install()
        .into_iter()
        .chain(platform.sources().iter().filter_map(|source| source.package_install()))
        .find(|install| install.tool() == tool);
    match (found, platform.package_install()) {
        (Some(install), _) => Ok(install),
        (None, Some(system)) => Err(format!(
            "this system's packages are installed with {}, not {tool}",
            system.tool()
        )),
        (None, None) => Err("this system has no package tool Housekeeper can install packages with".into()),
    }
}

fn remove_packages(platform: &dyn Platform, host: &Host, tool: &str, packages: &[String]) -> HelperReply {
    let removal = match removal_tool(platform, tool) {
        Ok(removal) => removal,
        Err(reason) => return HelperReply::refused(reason),
    };
    if packages.is_empty() || packages.len() > MAX_PACKAGES {
        return HelperReply::refused(format!(
            "a request removes 1 to {MAX_PACKAGES} packages, not {}",
            packages.len()
        ));
    }
    if let Some(name) = packages.iter().find(|name| !is_package_name(name)) {
        return HelperReply::refused(format!("{name:?} is not a package name"));
    }
    for name in packages {
        match removal.is_installed(host, name) {
            Ok(true) => {}
            Ok(false) => return HelperReply::refused(format!("{name} is not installed")),
            Err(e) => return HelperReply::refused(format!("could not check whether {name} is installed: {e}")),
        }
    }
    run_tool(host, tool, removal.command(packages))
}

/// Holds or releases `package`, an installed package named plainly, with the hold tool named `tool`: the system's, or a
/// source's own that needs root (D54).
fn hold_package(platform: &dyn Platform, host: &Host, tool: &str, package: &str, hold: bool) -> HelperReply {
    let found = platform
        .package_hold()
        .into_iter()
        .chain(platform.sources().iter().filter_map(|source| source.package_hold()))
        .find(|holds| holds.tool() == tool);
    let Some(holds) = found else {
        return HelperReply::refused(format!(
            "this system has no package tool named {tool} that holds packages"
        ));
    };
    if !is_package_name(package) {
        return HelperReply::refused(format!("{package:?} is not a package name"));
    }
    match holds.is_installed(host, package) {
        Ok(true) => {}
        Ok(false) => return HelperReply::refused(format!("{package} is not installed")),
        Err(e) => return HelperReply::refused(format!("could not check whether {package} is installed: {e}")),
    }
    match holds.hold_command(host, package, hold) {
        Some(command) => run_tool(host, tool, command),
        None => HelperReply::refused(format!("{tool} cannot hold packages on this system")),
    }
}

/// The package tool named `tool` that updates packages: the system's, or a source's own that needs root (D54).
fn upgrade_tool<'a>(platform: &'a dyn Platform, tool: &str) -> Result<&'a dyn PackageUpgrade, String> {
    let found = platform
        .package_upgrade()
        .into_iter()
        .chain(platform.sources().iter().filter_map(|source| source.package_upgrade()))
        .find(|upgrade| upgrade.tool() == tool);
    match (found, platform.package_upgrade()) {
        (Some(upgrade), _) => Ok(upgrade),
        (None, Some(system)) => Err(format!(
            "this system's packages are updated with {}, not {tool}",
            system.tool()
        )),
        (None, None) => Err("this system has no package tool Housekeeper can update packages with".into()),
    }
}

/// Updates `packages`, each installed and named plainly, to plain versions, unless the tool, asked as root, would
/// remove anything but `removes`.
fn upgrade_packages(
    platform: &dyn Platform,
    host: &Host,
    tool: &str,
    packages: &[UpgradeTo],
    removes: &[String],
) -> HelperReply {
    let upgrade = match upgrade_tool(platform, tool) {
        Ok(upgrade) => upgrade,
        Err(reason) => return HelperReply::refused(reason),
    };
    if packages.is_empty() || packages.len() > MAX_UPGRADES {
        return HelperReply::refused(format!(
            "a request updates 1 to {MAX_UPGRADES} packages, not {}",
            packages.len()
        ));
    }
    if let Some(to) = packages.iter().find(|to| !is_package_name(&to.package)) {
        return HelperReply::refused(format!("{:?} is not a package name", to.package));
    }
    if let Some(to) = packages.iter().find(|to| !is_version(&to.version)) {
        return HelperReply::refused(format!("{:?} is not a version", to.version));
    }
    for to in packages {
        let name = &to.package;
        match upgrade.is_installed(host, name) {
            Ok(true) => {}
            Ok(false) => return HelperReply::refused(format!("{name} is not installed")),
            Err(e) => return HelperReply::refused(format!("could not check whether {name} is installed: {e}")),
        }
    }
    let Some(command) = upgrade.upgrade_command(host, packages) else {
        return HelperReply::refused(format!("{tool} updates only the whole system here"));
    };
    reviewed_update(upgrade, host, Some(packages), None, removes, command)
}

/// Updates the whole system, unless the tool, asked as root, would install anything but `brings` (when the plan knew
/// what it brings) or remove anything but `removes`.
fn upgrade_system(
    platform: &dyn Platform,
    host: &Host,
    tool: &str,
    brings: Option<&[UpgradeTo]>,
    removes: &[String],
) -> HelperReply {
    let upgrade = match upgrade_tool(platform, tool) {
        Ok(upgrade) => upgrade,
        Err(reason) => return HelperReply::refused(reason),
    };
    if brings.is_some_and(|brings| brings.len() > MAX_UPGRADES) || removes.len() > MAX_UPGRADES {
        return HelperReply::refused(format!("a request names at most {MAX_UPGRADES} packages"));
    }
    let Some(command) = upgrade.system_command(host) else {
        return HelperReply::refused(format!("{tool} updates packages by name here, not the whole system"));
    };
    reviewed_update(upgrade, host, None, brings, removes, command)
}

/// Refreshes the system's repository data, asks the tool what the update takes now, and runs `command` only when
/// that is what was reviewed.
fn reviewed_update(
    upgrade: &dyn PackageUpgrade,
    host: &Host,
    packages: Option<&[UpgradeTo]>,
    brings: Option<&[UpgradeTo]>,
    removes: &[String],
    command: Vec<String>,
) -> HelperReply {
    let tool = upgrade.tool();
    if let Some(refresh) = upgrade.refresh() {
        let refreshed = run_within(host, tool, refresh, CHECK_TIMEOUT);
        if !matches!(refreshed, HelperReply::Done { .. }) {
            return refreshed;
        }
    }
    match upgrade.simulate(host, packages) {
        Some(Ok(simulation)) => {
            if let Some(refusal) = unreviewed(&simulation, brings, removes) {
                return refusal;
            }
        }
        Some(Err(e)) => {
            return HelperReply::refused(format!("could not ask {tool} what the update takes: {}", e.reason()));
        }
        None => {}
    }
    run_tool(host, tool, command)
}

/// The refusal when `simulation`, the tool's answer as root, differs from what was reviewed: it refuses, removes a
/// package not in `removes` (named in the refusal's `would_remove`, so the user may allow them), or installs a package
/// or version not in `brings` (when given). `None` when it does not.
fn unreviewed(simulation: &UpdateSimulation, brings: Option<&[UpgradeTo]>, removes: &[String]) -> Option<HelperReply> {
    if !simulation.refused.is_empty() {
        return Some(HelperReply::refused(format!(
            "the package manager refuses the update: {}",
            simulation.refused.join("; ")
        )));
    }
    let removed: Vec<String> = simulation
        .removes
        .iter()
        .filter(|id| !removes.contains(id))
        .cloned()
        .collect();
    if !removed.is_empty() {
        return Some(HelperReply::Refused {
            reason: format!(
                "the update would now also remove {}, which the plan did not show; check for updates again, or allow \
                 these removals",
                listed(&removed)
            ),
            would_remove: removed,
        });
    }
    let brought: Vec<String> = brings.map_or_else(Vec::new, |brings| {
        simulation
            .brings()
            .into_iter()
            .filter(|to| !brings.contains(to))
            .map(|to| format!("{} {}", to.package, to.version))
            .collect()
    });
    if !brought.is_empty() {
        return Some(HelperReply::refused(format!(
            "the update would now install {}, which the plan did not show; check for updates again",
            listed(&brought)
        )));
    }
    None
}

/// The first few of `items`, and how many more there are.
fn listed(items: &[String]) -> String {
    const SHOWN: usize = 10;
    match items.len().checked_sub(SHOWN) {
        Some(more) if more > 0 => format!("{} and {more} more", items[..SHOWN].join(", ")),
        _ => items.join(", "),
    }
}

/// Installs the package file at `file` with the system's package tool, from the helper's own copy in the platform's
/// staging folder, which only root may write to (D47). The copy must have the checksum the file had when it was
/// inspected, and be a package of a format the tool installs, made for this system. The file the tool needs beside it
/// (its [`companion`](PackageInstall::companion)) is copied too when there is one. The copies are removed afterwards,
/// whatever happened.
fn install_package_file(platform: &dyn Platform, host: &Host, tool: &str, file: &Path, sha256: &str) -> HelperReply {
    let install = match install_tool(platform, tool) {
        Ok(install) => install,
        Err(reason) => return HelperReply::refused(reason),
    };
    if !is_sha256(sha256) {
        return HelperReply::refused(format!("{sha256:?} is not a SHA-256 checksum"));
    }
    let shown = file.display();
    let name = match file.file_name() {
        Some(name) if is_plain(file) => name.to_string_lossy(),
        _ => return HelperReply::refused(format!("{shown} is not a plain absolute path")),
    };
    let Some(staging) = platform.helper_staging().map(Path::new) else {
        return HelperReply::refused("this system has no folder for the helper's copies of the files it installs");
    };
    if let Err(reason) = owner_only_folder(host, staging) {
        return HelperReply::refused(reason);
    }
    // Only the helper writes here: a copy already there was left by an earlier helper with the same process ID.
    let copy = staging.join(format!("{}-{name}", std::process::id()));
    let companion = install
        .companion()
        .map(|ending| (file.with_extension(ending), copy.with_extension(ending)));
    for stale in std::iter::once(&copy).chain(companion.as_ref().map(|(_, copy)| copy)) {
        if host.symlink_metadata(stale).is_some() {
            let _ = host.remove_file(stale);
        }
    }
    let reply = match host.copy_new(file, &copy) {
        Ok(copied) if copied == sha256 => match copy_companion(host, companion.as_ref()) {
            Ok(()) => install_copy(platform, install, host, &copy),
            Err(reason) => HelperReply::refused(reason),
        },
        Ok(copied) => HelperReply::refused(format!(
            "{shown} changed since it was inspected: its SHA-256 checksum is {copied}, not {sha256}"
        )),
        Err(e) => HelperReply::refused(format!("could not copy {shown}: {e}")),
    };
    // A copy that cannot be removed stays where only root can change it, until a helper with its process ID comes.
    let _ = host.remove_file(&copy);
    if let Some((_, companion)) = &companion {
        let _ = host.remove_file(companion);
    }
    reply
}

/// Copies the companion file `(from, to)` when `from` is there. Nothing checks what it holds: the tool does (snapd
/// verifies the store's signatures, which name the package file's own checksum).
fn copy_companion(host: &Host, companion: Option<&(PathBuf, PathBuf)>) -> Result<(), String> {
    match companion {
        Some((from, to)) if host.symlink_metadata(from).is_some() => host
            .copy_new(from, to)
            .map(|_| ())
            .map_err(|e| format!("could not copy {}: {e}", from.display())),
        _ => Ok(()),
    }
}

/// Installs `copy` when it is a package of a format `install` takes, made for this system.
fn install_copy(platform: &dyn Platform, install: &dyn PackageInstall, host: &Host, copy: &Path) -> HelperReply {
    let tool = install.tool();
    match platform.recognise_file(host, copy) {
        Ok(Some(found)) if found.made_for.is_empty() && install.formats().contains(&found.format.id.as_str()) => {}
        Ok(Some(found)) => {
            return HelperReply::refused(format!(
                "{} files are not installed with {tool} here",
                found.format.title
            ));
        }
        Ok(None) => return HelperReply::refused("it is no package file"),
        Err(e) => return HelperReply::refused(format!("could not tell what it is: {e}")),
    }
    if let Some(command) = install.before_install(host, copy) {
        // Its output is not passed on: the companion was copied by root from where the caller said, so a tool
        // that quotes what it could not read could show the caller a file only root may read.
        if let HelperReply::Failed { command, code, .. } = run_tool(host, tool, command) {
            return HelperReply::Failed {
                command,
                code,
                stdout: String::new(),
                stderr: format!("{tool} did not accept the file that came with {}", copy.display()),
            };
        }
    }
    match install.install_command(host, copy) {
        Ok(command) => run_tool(host, tool, command),
        Err(e) => HelperReply::refused(format!("{tool} gave no command for it: {e}")),
    }
}

/// Makes `dir` if it is missing, and checks that it is a real folder (no symbolic link on its path) that only its
/// owner, who also owns the folder it is in, may change; otherwise says why it cannot be used.
fn owner_only_folder(host: &Host, dir: &Path) -> Result<(), String> {
    let shown = dir.display();
    host.create_owner_dir(dir)
        .map_err(|e| format!("could not make {shown}: {e}"))?;
    if host.canonical(dir) != dir {
        return Err(format!("{shown} has a symbolic link in its path"));
    }
    let parent = dir.parent().and_then(|parent| host.symlink_metadata(parent));
    match (host.symlink_metadata(dir), parent) {
        (Some(meta), Some(parent)) if meta.is_dir() && changed_by_owner_alone(&meta, &parent) => Ok(()),
        _ => Err(format!(
            "{shown} may be changed by others than the owner of the folder it is in"
        )),
    }
}

/// Owned by the owner of `parent`, and writable by its owner alone.
#[cfg(unix)]
fn changed_by_owner_alone(meta: &std::fs::Metadata, parent: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.uid() == parent.uid() && meta.mode() & 0o022 == 0
}

/// Systems without Unix permissions have nothing finer to check.
#[cfg(not(unix))]
fn changed_by_owner_alone(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    true
}

/// Runs `command`, a package tool's (named `tool`), within [`STEP_TIMEOUT`].
fn run_tool(host: &Host, tool: &str, command: Vec<String>) -> HelperReply {
    run_within(host, tool, command, STEP_TIMEOUT)
}

/// Runs `command`, a package tool's (named `tool`), within `timeout`.
fn run_within(host: &Host, tool: &str, command: Vec<String>, timeout: Duration) -> HelperReply {
    let Some((program, args)) = command.split_first() else {
        return HelperReply::refused(format!("{tool} gave no command"));
    };
    let cmd = Cmd::new(program).args(args).timeout(timeout);
    match host.run(&cmd) {
        Ok(output) if output.success() => HelperReply::Done {
            command,
            stdout: output.stdout,
            stderr: output.stderr,
        },
        Ok(output) => HelperReply::Failed {
            command,
            code: output.code,
            stdout: output.stdout,
            stderr: output.stderr,
        },
        Err(e) => HelperReply::Failed {
            command,
            code: None,
            stdout: String::new(),
            stderr: e.to_string(),
        },
    }
}

/// 64 lowercase hexadecimal digits, as [`Host::sha256`] writes a checksum.
fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A package name as package databases write them (`libc6:i386`, `bash-5.3.20-11.1.x86_64`, `gtk+3`, `kernel-1:6.1`):
/// letters, digits and `+ - . _ : ~ ^ @`, starting with a letter or digit, so it can never be read as an option, a
/// pattern (`*`, `?`, `[`) or a path.
pub fn is_package_name(name: &str) -> bool {
    name.len() <= 256
        && name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.' | '_' | ':' | '~' | '^' | '@'))
}

/// A version as package tools write them (`1:2.41-12+deb13u5`, `8.21.0-9.fc45`, `0+git.b31ceab`): letters, digits and
/// `+ - . _ : ~ ^`, starting with a letter or digit, so it can never be read as an option or a pattern.
pub fn is_version(version: &str) -> bool {
    version.len() <= 256
        && version.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.' | '_' | ':' | '~' | '^'))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::command::Output;
    use crate::inspect::{FormatInfo, Recognised};
    use crate::model::SystemInfo;
    use crate::source::Source;
    use crate::testing::{FakeRunner, Fixture};

    /// `tool` removes with `tool remove --yes <names>` and lists `installed` as installed.
    struct Tool {
        installed: &'static [&'static str],
    }

    impl PackageRemoval for Tool {
        fn tool(&self) -> &'static str {
            "tool"
        }
        fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
            // Asks the database like a real tool, so a test sees the check run.
            host.run_ok(&Cmd::new("db").arg(package))?;
            Ok(self.installed.contains(&package))
        }
        fn command(&self, packages: &[String]) -> Vec<String> {
            ["tool", "remove", "--yes"]
                .into_iter()
                .map(str::to_string)
                .chain(packages.iter().cloned())
                .collect()
        }
    }

    /// Installs `pkg` files with `tool install <file>`.
    impl PackageInstall for Tool {
        fn formats(&self) -> &'static [&'static str] {
            &["pkg"]
        }
        fn install_command(&self, _: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
            Ok(vec!["tool".into(), "install".into(), file.display().to_string()])
        }
    }

    /// Refreshes with `tool refresh`; `tool simulate` answers with lines `upgrade <name> <old> <new>`, `install <name>
    /// <version>` and `remove <id>`; updates with `tool upgrade <name>=<version>…` or `tool upgrade-all`.
    impl PackageUpgrade for Tool {
        fn refresh(&self) -> Option<Vec<String>> {
            Some(vec!["tool".into(), "refresh".into()])
        }
        fn simulate(&self, host: &Host, _: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
            let said = match host.run_ok(&Cmd::new("tool").arg("simulate")) {
                Ok(said) => said,
                Err(e) => return Some(Err(e)),
            };
            let mut simulation = UpdateSimulation::default();
            for line in said.lines() {
                match line.split_whitespace().collect::<Vec<_>>().as_slice() {
                    ["upgrade", name, old, new] => simulation.upgrades.push(crate::update_plan::VersionChange::new(
                        *name,
                        Some(old.to_string()),
                        *new,
                    )),
                    ["install", name, version] => simulation
                        .installs
                        .push(crate::update_plan::VersionChange::new(*name, None, *version)),
                    ["remove", id] => simulation.removes.push(id.to_string()),
                    _ => {}
                }
            }
            Some(Ok(simulation))
        }
        fn upgrade_command(&self, _: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>> {
            let pinned = packages.iter().map(|to| format!("{}={}", to.package, to.version));
            Some(
                ["tool".to_string(), "upgrade".into()]
                    .into_iter()
                    .chain(pinned)
                    .collect(),
            )
        }
        fn system_command(&self, _: &Host) -> Option<Vec<String>> {
            Some(vec!["tool".into(), "upgrade-all".into()])
        }
    }

    /// Holds with `tool mark <name>` and releases with `tool unmark <name>`.
    impl PackageHold for Tool {
        fn hold_command(&self, _: &Host, package: &str, hold: bool) -> Option<Vec<String>> {
            let verb = if hold { "mark" } else { "unmark" };
            Some(vec!["tool".into(), verb.into(), package.into()])
        }
    }

    /// Empties its cache with `tool clean`.
    impl PackageCache for Tool {
        fn cache_folders(&self) -> Vec<PathBuf> {
            vec![PathBuf::from("/var/cache/tool")]
        }
        fn clean_command(&self) -> Vec<String> {
            vec!["tool".into(), "clean".into()]
        }
    }

    struct System {
        system: SystemInfo,
        tool: Option<Tool>,
    }

    impl Platform for System {
        fn system(&self) -> &SystemInfo {
            &self.system
        }
        fn sources(&self) -> &[Arc<dyn Source>] {
            &[]
        }
        fn package_removal(&self) -> Option<&dyn PackageRemoval> {
            self.tool.as_ref().map(|tool| tool as &dyn PackageRemoval)
        }
        fn package_install(&self) -> Option<&dyn PackageInstall> {
            self.tool.as_ref().map(|tool| tool as &dyn PackageInstall)
        }
        fn package_upgrade(&self) -> Option<&dyn PackageUpgrade> {
            self.tool.as_ref().map(|tool| tool as &dyn PackageUpgrade)
        }
        fn package_hold(&self) -> Option<&dyn PackageHold> {
            self.tool.as_ref().map(|tool| tool as &dyn PackageHold)
        }
        fn package_cache(&self) -> Option<&dyn PackageCache> {
            self.tool.as_ref().map(|tool| tool as &dyn PackageCache)
        }
        fn helper_staging(&self) -> Option<&'static str> {
            Some("/var/cache/housekeeper")
        }
        fn system_paths(&self) -> &'static [&'static str] {
            &["/opt", "/usr", "/usr/share"]
        }
        fn home_paths(&self) -> &'static [&'static str] {
            &["/home", "/root"]
        }
        /// A file starting `PKG` is this system's package; one starting `DEB` another system's.
        fn recognise_file(&self, host: &Host, path: &Path) -> Result<Option<Recognised>, SourceError> {
            let head = host.read_head(path, 3)?;
            let (id, made_for) = match head.as_slice() {
                b"PKG" => ("pkg", Vec::new()),
                b"DEB" => ("deb", vec!["debian".to_string()]),
                _ => return Ok(None),
            };
            Ok(Some(Recognised {
                format: FormatInfo {
                    id: id.into(),
                    title: id.to_uppercase(),
                },
                evidence: "its first bytes".into(),
                source: None,
                made_for,
                package: None,
                warnings: Vec::new(),
            }))
        }
    }

    fn system(tool: Option<Tool>) -> System {
        System {
            system: SystemInfo {
                os: "linux".into(),
                name: "Test".into(),
                id: "test".into(),
                version: None,
                family: "test".into(),
                image_based: false,
                arch: "x86_64".into(),
            },
            tool,
        }
    }

    fn request(tool: &str, packages: &[&str]) -> HelperRequest {
        HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::RemovePackages {
                tool: tool.into(),
                packages: packages.iter().map(|p| p.to_string()).collect(),
            },
        }
    }

    /// Carries out `request` where `runner` answers; an unexpected command panics, so a refusal that ran something
    /// fails the test.
    fn reply(tool: Option<Tool>, runner: FakeRunner, request: &HelperRequest) -> HelperReply {
        let fixture = Fixture::new();
        carry_out(&system(tool), &fixture.host(runner), request)
    }

    const VIM: Tool = Tool { installed: &["vim"] };

    fn refusal(reply: HelperReply) -> String {
        match reply {
            HelperReply::Refused { reason, .. } => reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn installed_packages_are_removed_with_the_tools_own_command() {
        let runner = FakeRunner::new()
            .respond("db vim", "")
            .respond("tool remove --yes vim", "Removing vim\n");
        let reply = reply(Some(VIM), runner, &request("tool", &["vim"]));
        assert_eq!(
            reply,
            HelperReply::Done {
                command: vec!["tool".into(), "remove".into(), "--yes".into(), "vim".into()],
                stdout: "Removing vim\n".into(),
                stderr: String::new(),
            }
        );
        assert_eq!(reply.exit_code(), 0);
    }

    #[test]
    fn a_failing_tool_is_reported_with_its_output() {
        let runner = FakeRunner::new().respond("db vim", "").respond_with(
            "tool remove --yes vim",
            Output {
                code: Some(100),
                stdout: String::new(),
                stderr: "E: lock held\n".into(),
            },
        );
        let reply = reply(Some(VIM), runner, &request("tool", &["vim"]));
        assert!(matches!(&reply, HelperReply::Failed { code: Some(100), stderr, .. } if stderr == "E: lock held\n"));
        assert_eq!(reply.exit_code(), 1);
    }

    #[test]
    fn names_that_could_be_options_patterns_or_paths_are_refused_before_anything_runs() {
        for name in [
            "-y",
            "--purge",
            "vim*",
            "vi?",
            "[v]im",
            "../etc",
            "/usr/bin/vim",
            "vim vim",
            "",
            "vim\n",
        ] {
            let reason = refusal(reply(Some(VIM), FakeRunner::new(), &request("tool", &["vim", name])));
            assert!(reason.contains("is not a package name"), "{name:?}: {reason}");
        }
        for name in [
            "libc6:i386",
            "bash-5.3.20-11.1.x86_64",
            "gtk+3",
            "kernel-1:6.1~rc1^git",
            "python@3",
        ] {
            assert!(is_package_name(name), "{name}");
        }
    }

    #[test]
    fn a_package_the_database_does_not_list_is_refused() {
        let runner = FakeRunner::new().respond("db vim", "").respond("db emacs", "");
        let reason = refusal(reply(Some(VIM), runner, &request("tool", &["vim", "emacs"])));
        assert_eq!(reason, "emacs is not installed");
    }

    #[test]
    fn another_systems_tool_or_no_tool_is_refused() {
        let reason = refusal(reply(Some(VIM), FakeRunner::new(), &request("dnf", &["vim"])));
        assert_eq!(reason, "this system's packages are removed with tool, not dnf");
        let reason = refusal(reply(None, FakeRunner::new(), &request("tool", &["vim"])));
        assert!(reason.contains("no package tool"), "{reason}");
    }

    #[test]
    fn empty_oversized_and_other_version_requests_are_refused() {
        assert!(refusal(reply(Some(VIM), FakeRunner::new(), &request("tool", &[]))).contains("1 to 100"));
        let many = vec!["vim"; MAX_PACKAGES + 1];
        assert!(refusal(reply(Some(VIM), FakeRunner::new(), &request("tool", &many))).contains("not 101"));
        let mut old = request("tool", &["vim"]);
        old.protocol = HELPER_PROTOCOL + 1;
        assert!(refusal(reply(Some(VIM), FakeRunner::new(), &old)).contains("version 2"));
    }

    fn trash_request(path: &str) -> HelperRequest {
        HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::Trash { path: path.into() },
        }
    }

    #[test]
    fn a_system_file_goes_to_roots_trash() {
        let fixture = Fixture::new();
        fixture.file("/opt/Tool.AppImage", "ELF");
        let host = fixture.host(FakeRunner::new());
        let reply = carry_out(&system(None), &host, &trash_request("/opt/Tool.AppImage"));
        assert!(matches!(reply, HelperReply::Done { .. }), "{reply:?}");
        assert!(!host.exists("/opt/Tool.AppImage"));
    }

    #[test]
    fn the_helper_trashes_nothing_the_system_or_a_user_owns() {
        let fixture = Fixture::new();
        fixture
            .file("/usr/share/applications/tool.desktop", "")
            .file("/home/user/precious", "")
            .file("/opt/real/Tool.AppImage", "")
            .symlink("/opt/link", "/opt/real");
        let host = fixture.host(FakeRunner::new());
        let refused = |path: &str| refusal(carry_out(&system(None), &host, &trash_request(path)));
        assert!(refused("opt/Tool.AppImage").contains("not a plain absolute path"));
        assert!(refused("/opt/../etc/passwd").contains("not a plain absolute path"));
        assert!(refused("/opt").contains("too close to the root folder"));
        assert!(refused("/usr/share").contains("a folder the system is made of"));
        assert!(refused("/home/user/precious").contains("in a home folder"));
        assert!(refused("/opt/link/Tool.AppImage").contains("symbolic link"));
        assert!(refused("/opt/gone").contains("not there"));
        assert!(host.exists("/home/user/precious") && host.exists("/opt/real/Tool.AppImage"));
    }

    const APP: &str = "/home/user/Downloads/app.pkg";
    /// `sha256sum` of `PKG app 1.0`.
    const APP_SHA256: &str = "e9dd8097fe79de71a19aa8c28bce427c6173ec5f8d9b0d863471bd155fdd15e1";

    fn install_request(file: &str, sha256: &str) -> HelperRequest {
        HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::InstallPackageFile {
                tool: "tool".into(),
                file: file.into(),
                sha256: sha256.into(),
            },
        }
    }

    #[test]
    fn a_package_file_is_installed_from_the_helpers_own_copy_which_then_goes() {
        let fixture = Fixture::new();
        fixture.file(APP, "PKG app 1.0");
        let copy = format!("/var/cache/housekeeper/{}-app.pkg", std::process::id());
        let runner = FakeRunner::new().respond(&format!("tool install {copy}"), "Installing app\n");
        let host = fixture.host(runner);
        let reply = carry_out(&system(Some(VIM)), &host, &install_request(APP, APP_SHA256));
        assert_eq!(
            reply,
            HelperReply::Done {
                command: vec!["tool".into(), "install".into(), copy.clone()],
                stdout: "Installing app\n".into(),
                stderr: String::new(),
            }
        );
        assert!(!host.exists(&copy), "the copy is removed once installed");
        assert!(host.exists(APP), "the user's file stays");
    }

    #[test]
    fn a_changed_file_or_another_systems_package_is_refused_before_anything_runs() {
        let fixture = Fixture::new();
        fixture
            .file(APP, "PKG app 1.0, changed after it was inspected")
            .file("/home/user/Downloads/app.deb", "DEB app 1.0");
        let host = fixture.host(FakeRunner::new());
        let refused = |request: HelperRequest| refusal(carry_out(&system(Some(VIM)), &host, &request));
        assert!(refused(install_request(APP, APP_SHA256)).contains("changed since it was inspected"));
        let deb = host.sha256("/home/user/Downloads/app.deb").unwrap();
        assert_eq!(
            refused(install_request("/home/user/Downloads/app.deb", &deb)),
            "DEB files are not installed with tool here"
        );
        assert!(refused(install_request(APP, "E9DD")).contains("not a SHA-256 checksum"));
        assert!(refused(install_request("Downloads/app.pkg", APP_SHA256)).contains("not a plain absolute path"));
        let mut other_tool = install_request(APP, APP_SHA256);
        if let HelperOperation::InstallPackageFile { tool, .. } = &mut other_tool.operation {
            *tool = "dnf".into();
        }
        assert!(refused(other_tool).contains("installed with tool, not dnf"));
        assert_eq!(
            host.read_dir("/var/cache/housekeeper").unwrap(),
            [],
            "no copy is left behind"
        );
    }

    #[test]
    fn only_an_effective_root_user_counts_as_root() {
        let status = |uids: &str| format!("Name:\thousekeeper-help\nUmask:\t0022\nUid:\t{uids}\nGid:\t0\t0\t0\t0\n");
        assert_eq!(effective_uid(&status("0\t0\t0\t0")), Some("0"));
        assert_eq!(
            effective_uid(&status("0\t1000\t0\t1000")),
            Some("1000"),
            "real root, effective user"
        );
        assert_eq!(effective_uid("Name:\tx\n"), None);
    }

    fn upgrade(packages: &[(&str, &str)], removes: &[&str]) -> HelperRequest {
        HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::UpgradePackages {
                tool: "tool".into(),
                packages: packages
                    .iter()
                    .map(|(package, version)| UpgradeTo {
                        package: package.to_string(),
                        version: version.to_string(),
                    })
                    .collect(),
                removes: removes.iter().map(|id| id.to_string()).collect(),
            },
        }
    }

    fn upgrade_all(brings: Option<&[(&str, &str)]>, removes: &[&str]) -> HelperRequest {
        HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::UpgradeSystem {
                tool: "tool".into(),
                brings: brings.map(|brings| {
                    brings
                        .iter()
                        .map(|(package, version)| UpgradeTo {
                            package: package.to_string(),
                            version: version.to_string(),
                        })
                        .collect()
                }),
                removes: removes.iter().map(|id| id.to_string()).collect(),
            },
        }
    }

    #[test]
    fn an_update_runs_after_a_fresh_look_when_it_removes_only_what_the_plan_showed() {
        // Like apt replacing the running kernel's NVIDIA modules with the new kernel's.
        let simulated = "upgrade vim 1.0 2.0\ninstall modules-new 2.0\nremove modules-old\n";
        let runner = FakeRunner::new()
            .respond("db vim", "")
            .respond("tool refresh", "")
            .respond("tool simulate", simulated)
            .respond("tool upgrade vim=2.0", "Upgrading vim\n");
        let reply = reply(Some(VIM), runner, &upgrade(&[("vim", "2.0")], &["modules-old"]));
        assert!(matches!(reply, HelperReply::Done { .. }), "{reply:?}");

        // The same answer for a plan that showed no removal: nothing is updated.
        let runner = FakeRunner::new()
            .respond("db vim", "")
            .respond("tool refresh", "")
            .respond("tool simulate", simulated);
        let refused = reply_of(runner, &upgrade(&[("vim", "2.0")], &[]));
        let HelperReply::Refused { reason, would_remove } = refused else {
            panic!("expected a refusal, got {refused:?}");
        };
        assert!(reason.contains("also remove modules-old"), "{reason}");
        assert_eq!(
            would_remove,
            ["modules-old"],
            "the removals are named for the user to allow"
        );
    }

    #[test]
    fn a_whole_system_update_must_bring_only_what_was_reviewed_when_the_plan_knew() {
        let simulated = "upgrade vim 1.0 2.0\nupgrade curl 8.0 8.2\n";
        let asked = |request: &HelperRequest, upgrade_too: bool| {
            let mut runner = FakeRunner::new()
                .respond("tool refresh", "")
                .respond("tool simulate", simulated);
            if upgrade_too {
                runner = runner.respond("tool upgrade-all", "");
            }
            reply_of(runner, request)
        };
        let reviewed = [("vim", "2.0"), ("curl", "8.1")];
        let reason = refusal(asked(&upgrade_all(Some(&reviewed), &[]), false));
        assert!(reason.contains("now install curl 8.2"), "{reason}");

        let reviewed = [("vim", "2.0"), ("curl", "8.2"), ("openssl", "3.1")];
        let done = asked(&upgrade_all(Some(&reviewed), &[]), true);
        assert!(
            matches!(done, HelperReply::Done { .. }),
            "a set that shrank is still reviewed: {done:?}"
        );

        // Tumbleweed's `zypper dup`, which no user could simulate: only removals are refused, and a removal the user
        // allowed after an earlier refusal is not.
        let done = asked(&upgrade_all(None, &[]), true);
        assert!(matches!(done, HelperReply::Done { .. }), "{done:?}");
        let removing = "upgrade vim 1.0 2.0\nremove libcurl-mini4\n";
        let runner = |upgrade_too: bool| {
            let runner = FakeRunner::new()
                .respond("tool refresh", "")
                .respond("tool simulate", removing);
            if upgrade_too {
                runner.respond("tool upgrade-all", "")
            } else {
                runner
            }
        };
        let refused = reply_of(runner(false), &upgrade_all(None, &[]));
        assert!(matches!(&refused, HelperReply::Refused { would_remove, .. } if would_remove == &["libcurl-mini4"]));
        let allowed = reply_of(runner(true), &upgrade_all(None, &["libcurl-mini4"]));
        assert!(matches!(allowed, HelperReply::Done { .. }), "{allowed:?}");
    }

    #[test]
    fn names_and_versions_that_could_be_read_as_options_are_refused_before_anything_runs() {
        for (package, version) in [("vim", "--force"), ("vim", "2.0 rm"), ("-vim", "2.0"), ("vim", "")] {
            let reason = refusal(reply_of(FakeRunner::new(), &upgrade(&[(package, version)], &[])));
            assert!(reason.contains("is not a"), "{package} {version}: {reason}");
        }
        let reason = refusal(reply_of(FakeRunner::new(), &upgrade(&[], &[])));
        assert!(reason.contains("1 to"), "{reason}");
    }

    #[test]
    fn an_installed_package_is_held_with_the_tools_own_command_and_nothing_else_is() {
        let hold = |package: &str, hold: bool| HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::HoldPackage {
                tool: "tool".into(),
                package: package.into(),
                hold,
            },
        };
        let runner = FakeRunner::new().respond("db vim", "").respond("tool unmark vim", "");
        let released = reply_of(runner, &hold("vim", false));
        assert!(
            matches!(&released, HelperReply::Done { command, .. } if command.join(" ") == "tool unmark vim"),
            "{released:?}"
        );
        let runner = FakeRunner::new().respond("db emacs", "");
        assert!(refusal(reply_of(runner, &hold("emacs", true))).contains("not installed"));
        assert!(refusal(reply_of(FakeRunner::new(), &hold("*", true))).contains("not a package name"));
    }

    #[test]
    fn the_tools_cache_is_emptied_with_its_own_command_and_only_for_the_systems_tool() {
        let clean = |tool: &str| HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation: HelperOperation::CleanPackageCache { tool: tool.into() },
        };
        let done = reply_of(FakeRunner::new().respond("tool clean", ""), &clean("tool"));
        assert!(
            matches!(&done, HelperReply::Done { command, .. } if command.join(" ") == "tool clean"),
            "{done:?}"
        );
        assert!(refusal(reply_of(FakeRunner::new(), &clean("npm"))).contains("no package tool named npm"));
        assert!(refusal(reply(None, FakeRunner::new(), &clean("tool"))).contains("no package tool named tool"));
    }

    fn reply_of(runner: FakeRunner, request: &HelperRequest) -> HelperReply {
        reply(Some(VIM), runner, request)
    }
}
