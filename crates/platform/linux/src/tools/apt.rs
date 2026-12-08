//! apt, which changes the Debian package database (Debian, Ubuntu, Mint…).

use std::path::{Path, PathBuf};

use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, HoldPlan, Holds, Host, InstallFile, InstallPlan, InstallSimulation,
    InstallSimulator, LockHolder, Output, Package, PackageHold, PackageInstall, PackageLock, PackageRemoval,
    PackageUpgrade, ReleaseNotes, RemovalPlan, Remover, Simulation, Simulator, SourceError, Step, Update, UpdatePlan,
    UpdateSimulation, Updater, UpgradeTo, VersionChange,
};

use super::{check_dir, command_for, install_command_for, installation, removal, removal_of_all, use_copy};
use crate::formats::path_arg;
use crate::lock::{self, LockFile};
use crate::provider::{LinuxTool, PackageTool, Serves, register_package_tool};

pub struct Apt;

impl LinuxTool for Apt {
    const SERVES: Serves = Serves {
        families: &["debian"],
        image_based: false,
    };

    fn create() -> Self {
        Self
    }
}
register_package_tool!(Apt);

impl PackageTool for Apt {
    fn package_cache(&self) -> Option<&dyn housekeeper_core::PackageCache> {
        Some(self)
    }

    fn orphan_finder(&self) -> Option<&dyn housekeeper_core::OrphanFinder> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn package_removal(&self) -> Option<&dyn PackageRemoval> {
        Some(self)
    }

    fn package_install(&self) -> Option<&dyn PackageInstall> {
        Some(self)
    }

    fn file_installer(&self) -> Option<&dyn FileInstaller> {
        Some(self)
    }

    fn lock(&self) -> Option<&dyn PackageLock> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }

    fn package_upgrade(&self) -> Option<&dyn PackageUpgrade> {
        Some(self)
    }

    fn package_hold(&self) -> Option<&dyn PackageHold> {
        Some(self)
    }
}

/// When root last fetched the system's lists: apt renames each new list into this folder.
const SYSTEM_LISTS: &str = "/var/lib/apt/lists";

/// apt fetches its own copy of the repository lists into Housekeeper's cache, as the user, and simulates a full
/// upgrade against it (D57). Root's lists and the system's `apt-get update` hooks are left alone.
impl Updater for Apt {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let dir = check_dir(host, "apt");
        for folder in ["lists/partial", "cache/archives/partial"] {
            host.create_dir_all(dir.join(folder))?;
        }
        let config = dir.join("apt.conf");
        host.write_atomic(&config, check_config(&host.real_path(&dir))?.as_bytes())?;
        let config = host.real_path(&config).to_string_lossy().into_owned();

        let update = Cmd::new("apt-get")
            .args(["-c", config.as_str(), "update"])
            .timeout(CHECK_TIMEOUT);
        let fetch = match host.run(&update) {
            Ok(output) => fetched(&output),
            Err(error) => Err(error.to_string()),
        };
        let mut checked = Checked::default();
        let mut simulate = Cmd::new("apt-get");
        if use_copy(host, &dir, fetch, SYSTEM_LISTS, &mut checked)? {
            simulate = simulate.args(["-c", config.as_str()]);
        }
        let simulate = simulate.args(["--simulate", "dist-upgrade"]);
        let output = host.run(&simulate)?;
        if !output.success() {
            return Err(SourceError::CommandFailed {
                command: simulate.to_string(),
                code: output.code,
                stderr: errors(&output.stderr).join(" "),
            });
        }
        checked.updates = upgrades(&output.stdout, installed);
        Ok(checked)
    }

    /// By dpkg id at the version the check found (`apt-get install --only-upgrade <id>=<version>`), so apt installs
    /// exactly what was reviewed and removes nothing it was not asked to, unlike a full upgrade (D58). Simulated as the
    /// user, against the copy of the lists the check fetched.
    fn plan(&self, host: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let packages = by_id(updates);
        let simulation = simulate_upgrade(host, &packages, true);
        let argv = upgrade_command(&packages);
        Ok(UpdatePlan::new(updates, vec![Step::upgrade_packages("apt", packages, argv)]).simulated(simulation))
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }

    /// The changelog of the version the check found, as `apt-get changelog` fetches it (from the distribution's
    /// changelog server, or the package's own), against the lists the check compared against; only the entries newer
    /// than the installed version (D61).
    fn notes(&self, host: &Host, package: &Package, _: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        let cmd = with_own_lists(host)
            .args(["changelog", package.name.as_str()])
            .timeout(CHECK_TIMEOUT);
        let changelog = host.run_ok(&cmd)?;
        let text = newer_entries(&changelog, package.version.as_deref());
        Ok((!text.is_empty()).then(|| ReleaseNotes {
            from: "`apt-get changelog`".to_string(),
            text,
        }))
    }
}

/// Most changelog entries shown when the installed version is not among them.
const ENTRIES: usize = 20;

/// The entries of a Debian changelog (newest first, each starting `name (version) suite; urgency=…`) newer than
/// `installed`: up to the entry for it, or the first [`ENTRIES`] when it is not there.
fn newer_entries(changelog: &str, installed: Option<&str>) -> String {
    let installed = installed.map(changelog_version);
    let mut kept: Vec<&str> = Vec::new();
    let mut entries = 0;
    for line in changelog.lines() {
        let heading = !line.starts_with(char::is_whitespace) && line.contains(';');
        let version = line
            .split_once(" (")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(v, _)| v);
        if let (true, Some(version)) = (heading, version) {
            if Some(changelog_version(version)) == installed || entries == ENTRIES {
                break;
            }
            entries += 1;
        }
        // What comes before the first entry is apt's own (`Get:1 https://changelogs.ubuntu.com …`).
        if entries > 0 {
            kept.push(line);
        }
    }
    kept.join("\n").trim().to_string()
}

/// A package version as its source's changelog names it: without the epoch (`1:`), which changelogs often leave
/// out, and without a binary-only rebuild's `+bN`, which has no entry of its own.
fn changelog_version(version: &str) -> &str {
    let version = match version.split_once(':') {
        Some((epoch, rest)) if epoch.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => version,
    };
    match version.rsplit_once("+b") {
        Some((source, rebuild)) if !rebuild.is_empty() && rebuild.chars().all(|c| c.is_ascii_digit()) => source,
        _ => version,
    }
}

/// `apt-get` with the configuration of Housekeeper's own copy of the lists when the check fetched one, so it answers
/// for the versions the check found; otherwise against the system's lists.
fn with_own_lists(host: &Host) -> Cmd {
    let dir = check_dir(host, "apt");
    let config = dir.join("apt.conf");
    let cmd = Cmd::new("apt-get");
    if host.exists(dir.join("fetched")) && host.exists(&config) {
        cmd.args(["-c".to_string(), path_arg(host, &config)])
    } else {
        cmd
    }
}

/// apt's holds are dpkg's selection state `hold`, which `apt-mark hold` sets and every apt front end honours (D60).
impl Holds for Apt {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let cmd = Cmd::new("dpkg-query").args(["--show", "--showformat=${binary:Package}\\t${db:Status-Want}\\n"]);
        let listing = host.run_ok(&cmd)?;
        Ok(listing
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(id, want)| *want == "hold" && installed.iter().any(|package| package.id == *id))
            .map(|(id, _)| (id.to_string(), "held with apt-mark".to_string()))
            .collect())
    }

    fn plan(&self, _: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        let argv = apt_mark(&package.id, hold);
        Ok(HoldPlan::new(vec![Step::hold_package("apt", &package.id, hold, argv)]))
    }
}

/// `apt-mark hold` or `unhold`, through the root helper.
impl PackageHold for Apt {
    fn hold_command(&self, _: &Host, package: &str, hold: bool) -> Option<Vec<String>> {
        Some(apt_mark(package, hold))
    }
}

fn apt_mark(package: &str, hold: bool) -> Vec<String> {
    let verb = if hold { "hold" } else { "unhold" };
    command_for(&["apt-mark", verb], &[package.to_string()])
}

/// The root helper refreshes the system's lists (`apt-get update`), asks apt what the update takes against them, and
/// updates by dpkg id at the reviewed versions (D59).
impl PackageUpgrade for Apt {
    fn refresh(&self) -> Option<Vec<String>> {
        Some(command_for(&["apt-get", "update"], &[]))
    }

    fn simulate(&self, host: &Host, packages: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
        packages.map(|packages| simulate_upgrade(host, packages, false))
    }

    fn upgrade_command(&self, _: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>> {
        Some(upgrade_command(packages))
    }

    fn system_command(&self, _: &Host) -> Option<Vec<String>> {
        None
    }
}

/// `apt-get install --only-upgrade` at the pinned versions, without questions: debconf takes its defaults, and dpkg
/// keeps a configuration file the user changed (`--force-confold`) unless the package's default applies
/// (`--force-confdef`), as unattended updates do.
fn upgrade_command(packages: &[UpgradeTo]) -> Vec<String> {
    command_for(
        &[
            "env",
            "DEBIAN_FRONTEND=noninteractive",
            "apt-get",
            "install",
            "--only-upgrade",
            "--yes",
            "-o",
            "Dpkg::Options::=--force-confdef",
            "-o",
            "Dpkg::Options::=--force-confold",
        ],
        &pinned(packages),
    )
}

/// Each update's dpkg id and new version.
fn by_id(updates: &[Update]) -> Vec<UpgradeTo> {
    updates
        .iter()
        .map(|update| UpgradeTo {
            package: update.id.clone(),
            version: update.version.clone(),
        })
        .collect()
}

/// `<id>=<version>` for each package, as `apt-get install` takes a version.
fn pinned(packages: &[UpgradeTo]) -> Vec<String> {
    packages
        .iter()
        .map(|to| format!("{}={}", to.package, to.version))
        .collect()
}

/// `apt-get --simulate install --only-upgrade`: with `own_copy`, against the copy of the lists the check compared
/// against (the system's when it has never fetched one); otherwise against the system's lists, as the root helper
/// asks.
fn simulate_upgrade(host: &Host, packages: &[UpgradeTo], own_copy: bool) -> Result<UpdateSimulation, SourceError> {
    let cmd = if own_copy {
        with_own_lists(host)
    } else {
        Cmd::new("apt-get")
    }
    .args(["--simulate", "install", "--only-upgrade"])
    .args(pinned(packages));
    let output = host.run(&cmd)?;
    let by = "`apt-get --simulate install --only-upgrade`".to_string();
    if output.code == Some(100) {
        let refused = errors(&output.stderr);
        if !refused.is_empty() {
            return Ok(UpdateSimulation {
                by,
                refused,
                ..UpdateSimulation::default()
            });
        }
    }
    if !output.success() {
        return Err(SourceError::CommandFailed {
            command: cmd.to_string(),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        });
    }
    let (upgrades, installs) = changes(&output.stdout);
    Ok(UpdateSimulation {
        by,
        upgrades,
        installs,
        removes: resolve(host, &removed(&output.stdout), "")?,
        refused: Vec::new(),
    })
}

/// From `Inst <name> [<installed>] (<version> …)` lines: the packages it updates, and those it adds, in apt's order.
fn changes(stdout: &str) -> (Vec<VersionChange>, Vec<VersionChange>) {
    let mut upgrades = Vec::new();
    let mut installs = Vec::new();
    for rest in stdout.lines().filter_map(|line| line.strip_prefix("Inst ")) {
        let Some(name) = rest.split_whitespace().next() else {
            continue;
        };
        let Some(version) = rest
            .split_once('(')
            .and_then(|(_, after)| after.split_whitespace().next())
        else {
            continue;
        };
        // The installed version is in brackets right after the name; the processor's brackets come later.
        let old = rest[name.len()..]
            .strip_prefix(" [")
            .and_then(|after| after.split_once(']'))
            .map(|(old, _)| old.to_string());
        let change = VersionChange::new(name, old, version);
        if change.from.is_some() {
            upgrades.push(change);
        } else {
            installs.push(change);
        }
    }
    (upgrades, installs)
}

/// Whether `apt-get update` fetched every list, or why not. apt exits 0 when a repository cannot be reached, and says
/// so in `Err:` lines and `W: Failed to fetch` warnings; it exits 100 for its own errors (`E:`).
fn fetched(output: &Output) -> Result<(), String> {
    let failed = output.stdout.lines().any(|line| line.starts_with("Err:"));
    if output.success() && !failed {
        return Ok(());
    }
    let warning = output
        .stderr
        .lines()
        .find_map(|line| line.strip_prefix("W: Failed to fetch "));
    Err(match (warning, errors(&output.stderr).first()) {
        (Some(warning), _) => format!("failed to fetch {}", warning.trim()),
        (None, Some(error)) => error.clone(),
        (None, None) => format!("`apt-get update` failed: {}", output.stderr.trim()),
    })
}

/// apt's configuration for checks, read after the system's: lists and caches in `dir` (real path), and none of the
/// scripts the system runs around `apt-get update`, which expect root and the system's lists.
fn check_config(dir: &Path) -> Result<String, SourceError> {
    let dir = dir.to_string_lossy();
    if dir.contains('"') {
        return Err(SourceError::parse(
            "the cache folder",
            format!("apt cannot be given {dir}"),
        ));
    }
    Ok(format!(
        "Dir::State::Lists \"{dir}/lists\";\nDir::Cache \"{dir}/cache\";\n\
         #clear APT::Update::Pre-Invoke;\n#clear APT::Update::Post-Invoke;\n#clear APT::Update::Post-Invoke-Success;\n"
    ))
}

/// The installed packages a simulated upgrade replaces, from its `Inst <name> [<installed>] (<version> <archive>,
/// <archive>… [<arch>])` lines; packages it would add have no installed version and are left out. An archive whose
/// suite ends in `-security` (`Ubuntu:24.04/noble-security`, `Debian-Security:13/stable-security`) makes it a security
/// fix.
fn upgrades(stdout: &str, installed: &[Package]) -> Vec<Update> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("Inst "))
        .filter_map(|rest| {
            let (name, rest) = rest.split_once(" [")?;
            let (_, rest) = rest.split_once("] (")?;
            let (inside, _) = rest.split_once("])")?;
            let (version, rest) = inside.split_once(' ')?;
            let (archives, arch) = rest.rsplit_once(" [")?;
            let qualified = format!("{name}:{arch}");
            let package = installed
                .iter()
                .find(|package| package.id == name)
                .or_else(|| installed.iter().find(|package| package.id == qualified))?;
            let security = archives.split(", ").any(|archive| {
                archive
                    .rsplit('/')
                    .next()
                    .is_some_and(|suite| suite.ends_with("-security"))
            });
            Some(Update::of(package, version).origin(archives).security(security))
        })
        .collect()
}

/// apt's front-end lock, then dpkg's own (which `dpkg` run by hand takes alone).
impl PackageLock for Apt {
    fn holder(&self, host: &Host) -> Option<LockHolder> {
        lock::holder(
            host,
            &[
                LockFile::Locked("/var/lib/dpkg/lock-frontend"),
                LockFile::Locked("/var/lib/dpkg/lock"),
            ],
        )
    }
}

/// The tool's own command empties what it downloaded and can download again (D69).
impl housekeeper_core::PackageCache for Apt {
    fn cache_folders(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/var/cache/apt/archives")]
    }

    fn clean_command(&self) -> Vec<String> {
        command_for(&["apt-get", "clean"], &[])
    }
}

impl PackageRemoval for Apt {
    fn tool(&self) -> &'static str {
        "apt"
    }

    /// dpkg lists the package, by its exact id, as installed. dpkg-query reads names as patterns, which the helper's
    /// name check rules out.
    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        let cmd = Cmd::new("dpkg-query").args([
            "--show",
            "--showformat=${binary:Package}\\t${db:Status-Status}\\n",
            package,
        ]);
        // Exits 1 when dpkg has never heard of it.
        let listing = host.run(&cmd)?.stdout;
        Ok(listing
            .lines()
            .any(|line| line.split_once('\t') == Some((package, "installed"))))
    }

    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["apt-get", "remove", "--yes"], packages)
    }
}

impl Remover for Apt {
    /// By its dpkg id, which carries the architecture when several are installed (`libc6:i386`).
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(removal(self, &package.id))
    }

    fn simulator(&self) -> Option<&dyn Simulator> {
        Some(self)
    }
}

/// `apt-get --simulate remove`, which needs no root: apt's own answer, packages that need this one included.
impl Simulator for Apt {
    fn simulate(&self, host: &Host, package: &Package) -> Result<Simulation, SourceError> {
        let cmd = Cmd::new("apt-get").args(["--simulate", "remove", package.id.as_str()]);
        let output = host.run(&cmd)?;
        let by = "`apt-get --simulate remove`".to_string();
        // apt exits 100 when it will not do it, saying why in `E:` messages.
        if output.code == Some(100) {
            let refused = errors(&output.stderr);
            if !refused.is_empty() {
                return Ok(Simulation {
                    by,
                    removes: Vec::new(),
                    refused,
                });
            }
        }
        if output.code != Some(0) {
            return Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            });
        }
        let names = removed(&output.stdout);
        Ok(Simulation {
            by,
            removes: ids(host, package, &names)?,
            refused: Vec::new(),
        })
    }
}

/// apt says which packages nothing needs any more (`apt-get --simulate autoremove`, no root needed); they are removed by
/// name with `apt-get remove`, as one package is, so the root helper builds the command and apt's own simulation of
/// exactly that removal is shown.
impl housekeeper_core::OrphanFinder for Apt {
    fn orphans(&self, host: &Host, _: &[Package]) -> Result<housekeeper_core::OrphansFound, SourceError> {
        let output = host.run_ok(&Cmd::new("apt-get").args(["--simulate", "autoremove"]))?;
        Ok(housekeeper_core::OrphansFound {
            by: "`apt-get --simulate autoremove`".to_string(),
            ids: resolve(host, &removed(&output), "")?,
        })
    }

    fn plan(&self, host: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let mut plan = removal_of_all(self, packages);
        let cmd = Cmd::new("apt-get")
            .args(["--simulate", "remove"])
            .args(packages.iter().map(|package| package.id.as_str()));
        let output = host.run(&cmd)?;
        let by = "`apt-get --simulate remove`".to_string();
        if output.code == Some(100) {
            let refused = errors(&output.stderr);
            if !refused.is_empty() {
                plan.simulation = Some(Simulation {
                    by,
                    removes: Vec::new(),
                    refused,
                });
                return Ok(plan);
            }
        }
        if output.code != Some(0) {
            return Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            });
        }
        let mut removes: Vec<String> = packages.iter().map(|package| package.id.clone()).collect();
        for id in resolve(host, &removed(&output.stdout), "")? {
            if !removes.contains(&id) {
                removes.push(id);
            }
        }
        plan.simulation = Some(Simulation {
            by,
            removes,
            refused: Vec::new(),
        });
        Ok(plan)
    }
}

/// `apt-get install` with the file's path, which installs what it depends on from the repositories too.
impl PackageInstall for Apt {
    fn formats(&self) -> &'static [&'static str] {
        &["deb"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        Ok(install_command_for(&["apt-get", "install", "--yes"], host, file))
    }
}

impl FileInstaller for Apt {
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        installation(self, host, file)
    }

    fn simulator(&self) -> Option<&dyn InstallSimulator> {
        Some(self)
    }
}

/// `apt-get --simulate install`, which needs no root: the packages apt would install (the file's among them) and
/// those it would remove because they conflict.
impl InstallSimulator for Apt {
    fn simulate(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
        let cmd = Cmd::new("apt-get")
            .args(["--simulate", "install"])
            .arg(path_arg(host, file.path));
        let output = host.run(&cmd)?;
        let by = "`apt-get --simulate install`".to_string();
        if output.code == Some(100) {
            let refused = errors(&output.stderr);
            if !refused.is_empty() {
                return Ok(InstallSimulation {
                    by,
                    refused,
                    ..InstallSimulation::default()
                });
            }
        }
        if output.code != Some(0) {
            return Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            });
        }
        Ok(InstallSimulation {
            by,
            installs: installed(&output.stdout),
            removes: resolve(host, &removed(&output.stdout), "")?,
            ..InstallSimulation::default()
        })
    }
}

/// apt's `E:` messages, each with the indented lines that explain it (apt 3's solver says which package forced the
/// refusal) joined into one line.
fn errors(stderr: &str) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    for line in stderr.lines() {
        if let Some(message) = line.strip_prefix("E: ") {
            errors.push(message.trim().to_string());
        } else if line.starts_with(char::is_whitespace) && !line.trim().is_empty() {
            if let Some(last) = errors.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        }
    }
    errors
}

/// The packages in `Remv <name>[:<arch>] [<version>]` lines, in apt's order.
fn removed(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("Remv "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect()
}

/// dpkg ids for the names apt printed, the item first.
fn ids(host: &Host, package: &Package, names: &[&str]) -> Result<Vec<String>, SourceError> {
    let mut ids = vec![package.id.clone()];
    for id in resolve(host, names, &package.id)? {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// dpkg ids for installed packages apt named, in apt's order, `known` (already an id) left as it is. apt leaves out
/// the architecture of the system's own packages, while dpkg's id carries it for packages installed for several
/// architectures (`libgcc-s1:amd64`); dpkg resolves those.
fn resolve(host: &Host, names: &[&str], known: &str) -> Result<Vec<String>, SourceError> {
    let bare: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !name.contains(':') && *name != known)
        .collect();
    let listing = if bare.is_empty() {
        String::new()
    } else {
        // Exits 1 when a name is not installed (it was just listed, so only in a race); the rest still prints.
        let cmd = Cmd::new("dpkg-query")
            .args(["--show", "--showformat=${binary:Package}\\t${Architecture}\\n"])
            .args(bare.iter().copied());
        host.run(&cmd)?.stdout
    };
    let installed: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, _)| id)
        .collect();
    let native = if installed.iter().any(|id| id.contains(':')) {
        Some(
            host.run_ok(&Cmd::new("dpkg").arg("--print-architecture"))?
                .trim()
                .to_string(),
        )
    } else {
        None
    };
    let mut ids: Vec<String> = Vec::new();
    for name in names {
        let id = if name.contains(':') || *name == known {
            name.to_string()
        } else {
            let own_arch = native.as_deref().map(|arch| format!("{name}:{arch}"));
            installed
                .iter()
                .find(|id| *id == name)
                .or_else(|| installed.iter().find(|id| Some(**id) == own_arch.as_deref()))
                .map_or_else(|| name.to_string(), |id| id.to_string())
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// `name version` for each `Inst <name> [<old version>] (<version> <origin>…)` line, in apt's order.
fn installed(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("Inst "))
        .filter_map(|rest| {
            let name = rest.split_whitespace().next()?;
            let version = rest.split_once('(')?.1.split_whitespace().next()?;
            Some(format!("{name} {version}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};
    use housekeeper_core::{Action, OrphanFinder, Output, Scope, SourceId};

    use crate::files::set_mtime;

    fn dpkg(id: &str, name: &str) -> Package {
        Package::new(SourceId::new("dpkg"), id, name, Scope::System)
    }

    /// The dpkg package `id`, installed at `version`.
    fn at_version(id: &str, version: &str) -> Package {
        let mut package = dpkg(id, id.split(':').next().unwrap());
        package.version = Some(version.into());
        package
    }

    /// What `apt-get --simulate dist-upgrade` printed on Ubuntu 24.04, with a kernel it would add and a package of a
    /// second architecture.
    const UPGRADE: &str = "NOTE: This is only a simulation!\n\
        Inst libc6 [2.39-0ubuntu8.9] (2.39-0ubuntu8.12 Ubuntu:24.04/noble-updates, \
        Ubuntu:24.04/noble-security [amd64])\n\
        Inst libssl3t64 [3.0.13-0ubuntu3.16] (3.0.13-0ubuntu3.17 Ubuntu:24.04/noble-updates [amd64]) []\n\
        Inst linux-image-6.8.0-90-generic (6.8.0-90.91 Ubuntu:24.04/noble-updates [amd64])\n\
        Inst libgcc-s1 [14.2.0-4ubuntu2] (14.2.0-4ubuntu2.1 Ubuntu:24.04/noble-updates [i386])\n\
        Conf libc6 (2.39-0ubuntu8.12 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [amd64])\n";

    /// The real path of the configuration the check hands apt.
    fn config(fixture: &Fixture) -> String {
        let path = format!("{HOME}/.cache/housekeeper/apt/apt.conf");
        fixture
            .host(FakeRunner::new())
            .real_path(path)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn a_fresh_copy_of_the_lists_gives_each_upgrade_with_its_archives_and_security_fixes() {
        let fixture = Fixture::new();
        let config = config(&fixture);
        let runner = FakeRunner::new()
            .respond(
                &format!("apt-get -c {config} update"),
                "Hit:1 http://archive.ubuntu.com/ubuntu noble InRelease\n",
            )
            .respond(&format!("apt-get -c {config} --simulate dist-upgrade"), UPGRADE);
        let installed = [
            at_version("libc6", "2.39-0ubuntu8.9"),
            at_version("libssl3t64", "3.0.13-0ubuntu3.16"),
            at_version("libgcc-s1:amd64", "14.2.0-4ubuntu2"),
            at_version("libgcc-s1:i386", "14.2.0-4ubuntu2"),
        ];
        let checked = Updater::check(&Apt, &fixture.host(runner), &installed).unwrap();

        let found: Vec<(&str, Option<&str>, &str, bool)> = checked
            .updates
            .iter()
            .map(|update| {
                (
                    update.id.as_str(),
                    update.installed.as_deref(),
                    update.version.as_str(),
                    update.security,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("libc6", Some("2.39-0ubuntu8.9"), "2.39-0ubuntu8.12", true),
                ("libssl3t64", Some("3.0.13-0ubuntu3.16"), "3.0.13-0ubuntu3.17", false),
                ("libgcc-s1:i386", Some("14.2.0-4ubuntu2"), "14.2.0-4ubuntu2.1", false),
            ]
        );
        assert_eq!(
            checked.updates[0].origin.as_deref(),
            Some("Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security")
        );
        assert!(checked.warnings.is_empty());
        assert!(
            checked.data_from.is_some_and(|at| at > 1_700_000_000),
            "fetched just now"
        );
    }

    #[test]
    fn offline_the_check_compares_against_an_earlier_copy_or_the_systems_lists_and_says_which() {
        let fixture = Fixture::new();
        fixture.dir("/var/lib/apt/lists");
        set_mtime(&fixture.host(FakeRunner::new()), "/var/lib/apt/lists", 1_790_000_000);
        let config = config(&fixture);
        // What apt 3 printed on Debian 13 without a network: it exits 0.
        let offline = Output {
            code: Some(0),
            stdout: "Ign:1 http://deb.debian.org/debian stable InRelease\n\
                     Err:1 http://deb.debian.org/debian stable InRelease\n  \
                     Temporary failure resolving 'deb.debian.org'\nReading package lists...\n"
                .into(),
            stderr: "W: Failed to fetch http://deb.debian.org/debian/dists/stable/InRelease  Temporary failure \
                     resolving 'deb.debian.org'\n\
                     W: Some index files failed to download. They have been ignored, or old ones used instead.\n"
                .into(),
        };
        let runner = || {
            FakeRunner::new()
                .respond_with(&format!("apt-get -c {config} update"), offline.clone())
                .respond("apt-get --simulate dist-upgrade", UPGRADE)
                .respond(&format!("apt-get -c {config} --simulate dist-upgrade"), "")
        };
        let installed = [at_version("libc6", "2.39-0ubuntu8.9")];

        let checked = Updater::check(&Apt, &fixture.host(runner()), &installed).unwrap();
        assert_eq!(checked.updates.len(), 1, "against the system's lists");
        assert_eq!(checked.data_from, Some(1_790_000_000));
        assert_eq!(
            checked.warnings,
            [
                "could not fetch the repository data (failed to fetch http://deb.debian.org/debian/dists/stable/\
                 InRelease  Temporary failure resolving 'deb.debian.org'); compared against the system's, as root \
                 last fetched it"
            ]
        );

        fixture.file(&format!("{HOME}/.cache/housekeeper/apt/fetched"), "1795000000\n");
        let checked = Updater::check(&Apt, &fixture.host(runner()), &installed).unwrap();
        assert!(checked.updates.is_empty(), "against the earlier copy");
        assert_eq!(checked.data_from, Some(1_795_000_000));
        assert!(checked.warnings[0].ends_with("compared against the copy fetched earlier"));
    }

    #[test]
    fn an_update_installs_each_package_at_its_checked_version_and_says_what_comes_with_it() {
        let fixture = Fixture::new();
        let libc = Update::of(&at_version("libc6", "2.41-12+deb13u4"), "2.41-12+deb13u5");
        let i386 = Update::of(&at_version("libgcc-s1:i386", "14.2.0-19"), "14.2.0-20");
        // `Inst` and `Conf` lines as apt 3 printed them on Debian 13; the added kernel and the removal written for the
        // test.
        let stdout = "Inst base-files [13.8+deb13u7] (13.8+deb13u8 Debian:13.8/stable [amd64])\n\
                      Inst libc6 [2.41-12+deb13u4] (2.41-12+deb13u5 Debian:13.8/stable [amd64])\n\
                      Inst linux-image-6.12.57 (6.12.57-1 Debian:13.8/stable [amd64])\n\
                      Remv libfoo:amd64 [1.0-1]\n\
                      Conf libc6 (2.41-12+deb13u5 Debian:13.8/stable [amd64])\n";
        let runner = FakeRunner::new().respond(
            "apt-get --simulate install --only-upgrade libc6=2.41-12+deb13u5 libgcc-s1:i386=14.2.0-20",
            stdout,
        );
        let plan = Updater::plan(&Apt, &fixture.host(runner), &[], &[libc, i386]).unwrap();
        assert_eq!(
            plan.steps,
            [Step::upgrade_packages(
                "apt",
                vec![
                    UpgradeTo {
                        package: "libc6".into(),
                        version: "2.41-12+deb13u5".into()
                    },
                    UpgradeTo {
                        package: "libgcc-s1:i386".into(),
                        version: "14.2.0-20".into()
                    },
                ],
                [
                    "env",
                    "DEBIAN_FRONTEND=noninteractive",
                    "apt-get",
                    "install",
                    "--only-upgrade",
                    "--yes",
                    "-o",
                    "Dpkg::Options::=--force-confdef",
                    "-o",
                    "Dpkg::Options::=--force-confold",
                    "libc6=2.41-12+deb13u5",
                    "libgcc-s1:i386=14.2.0-20"
                ]
                .map(String::from)
                .to_vec()
            )]
        );
        let simulation = plan.simulation.unwrap();
        let shown = |changes: &[VersionChange]| changes.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            shown(&simulation.upgrades),
            [
                "base-files 13.8+deb13u7 → 13.8+deb13u8",
                "libc6 2.41-12+deb13u4 → 2.41-12+deb13u5"
            ]
        );
        assert_eq!(shown(&simulation.installs), ["linux-image-6.12.57 6.12.57-1"]);
        assert_eq!(simulation.removes, ["libfoo:amd64"]);
        assert!(plan.cautions.is_empty());
    }

    #[test]
    fn a_version_apt_no_longer_has_is_its_refusal() {
        let fixture = Fixture::new();
        let update = Update::of(&at_version("base-files", "13.8+deb13u7"), "9:9.9");
        // What apt 3 printed on Debian 13 for a version its lists do not have.
        let runner = FakeRunner::new().respond_with(
            "apt-get --simulate install --only-upgrade base-files=9:9.9",
            Output {
                code: Some(100),
                stdout: String::new(),
                stderr: "E: Version '9:9.9' for 'base-files' was not found\n".into(),
            },
        );
        let plan = Updater::plan(&Apt, &fixture.host(runner), &[], &[update]).unwrap();
        assert_eq!(
            plan.simulation.unwrap().refused,
            ["Version '9:9.9' for 'base-files' was not found"]
        );
    }

    #[test]
    fn the_user_plans_against_housekeepers_lists_and_the_root_helper_against_the_systems() {
        let fixture = Fixture::new();
        let dir = format!("{HOME}/.cache/housekeeper/apt");
        fixture.file(&format!("{dir}/fetched"), "1795000000\n");
        fixture.file(&format!("{dir}/apt.conf"), "Dir::State::Lists \"x\";\n");
        let to = [UpgradeTo {
            package: "vim".into(),
            version: "2:9.1-2".into(),
        }];
        let config = fixture.host(FakeRunner::new()).real_path(format!("{dir}/apt.conf"));
        let users = format!(
            "apt-get -c {} --simulate install --only-upgrade vim=2:9.1-2",
            config.display()
        );
        let runner = FakeRunner::new()
            .respond(&users, "Inst vim [2:9.1-1] (2:9.1-2 Debian:13.8/stable [amd64])\n")
            .respond(
                "apt-get --simulate install --only-upgrade vim=2:9.1-2",
                "Inst vim [2:9.1-1] (2:9.1-2 Debian:13.8/stable [amd64])\n",
            );
        let host = fixture.host(runner);
        assert!(simulate_upgrade(&host, &to, true).is_ok());
        let as_root = PackageUpgrade::simulate(&Apt, &host, Some(&to)).unwrap().unwrap();
        assert_eq!(as_root.upgrades[0].to_string(), "vim 2:9.1-1 → 2:9.1-2");
        assert_eq!(PackageUpgrade::refresh(&Apt).unwrap(), ["apt-get", "update"]);
    }

    #[test]
    fn simulation_lists_dpkg_ids_of_everything_apt_would_remove() {
        let stdout = "NOTE: This is only a simulation!\n\
                      The following packages will be REMOVED:\n  libgcc-s1 libstdc++6 libsemanage2 passwd\n\
                      Remv passwd [1:4.17.4-2]\nRemv libstdc++6:i386 [14.2.0-19]\nRemv libsemanage2 [3.8.1-1]\n\
                      Remv libgcc-s1 [14.2.0-19]\n";
        let runner = FakeRunner::new()
            .respond("apt-get --simulate remove libgcc-s1:amd64", stdout)
            .respond(
                "dpkg-query --show --showformat=${binary:Package}\\t${Architecture}\\n passwd libsemanage2 libgcc-s1",
                "passwd\tamd64\nlibsemanage2:amd64\tamd64\nlibsemanage2:i386\ti386\nlibgcc-s1:amd64\tamd64\n",
            )
            .respond("dpkg --print-architecture", "amd64\n");
        let host = Fixture::new().host(runner);
        let simulation = Simulator::simulate(&Apt, &host, &dpkg("libgcc-s1:amd64", "libgcc-s1")).unwrap();
        assert_eq!(
            simulation.removes,
            ["libgcc-s1:amd64", "passwd", "libstdc++6:i386", "libsemanage2:amd64"]
        );
        assert!(simulation.refused.is_empty());
    }

    #[test]
    fn what_apt_would_autoremove_is_the_orphans_and_removing_them_is_simulated_as_one_removal() {
        let autoremove = "NOTE: This is only a simulation!\nRemv libold1 [1.0]\nRemv oldtool [2.0]\n";
        let removal = "Remv oldtool [2.0]\nRemv libold1 [1.0]\n";
        let listing = "libold1\tamd64\noldtool\tamd64\n";
        let runner = FakeRunner::new()
            .respond("apt-get --simulate autoremove", autoremove)
            .respond(
                "dpkg-query --show --showformat=${binary:Package}\\t${Architecture}\\n libold1 oldtool",
                listing,
            )
            .respond(
                "dpkg-query --show --showformat=${binary:Package}\\t${Architecture}\\n oldtool libold1",
                listing,
            )
            .respond("apt-get --simulate remove libold1 oldtool", removal);
        let host = Fixture::new().host(runner);

        let found = OrphanFinder::orphans(&Apt, &host, &[]).unwrap();
        assert_eq!(found.ids, ["libold1", "oldtool"]);
        let plan = OrphanFinder::plan(&Apt, &host, &[dpkg("libold1", "libold1"), dpkg("oldtool", "oldtool")]).unwrap();
        let [step] = &plan.steps[..] else {
            panic!("one step: {plan:?}")
        };
        assert!(matches!(&step.action, Action::RemovePackages { packages, argv, .. }
            if packages == &["libold1", "oldtool"] && argv.join(" ") == "apt-get remove --yes libold1 oldtool"));
        assert_eq!(plan.simulation.unwrap().removes, ["libold1", "oldtool"]);
    }

    #[test]
    fn a_refusal_is_reported_in_apts_words_with_its_explanation() {
        let runner = FakeRunner::new().respond_with(
            "apt-get --simulate remove python3",
            Output {
                code: Some(100),
                stdout: "Reading package lists...\n".into(),
                stderr: "E: Unable to satisfy dependencies. Reached two conflicting assignments:\n   \
                         1. shim-signed:amd64 is selected for install\n   \
                         2. shim-signed:amd64 Depends grub2-common (>= 2.04-1ubuntu24)\n\n\
                         E: Error, pkgProblemResolver::Resolve generated breaks.\n"
                    .into(),
            },
        );
        let host = Fixture::new().host(runner);
        let simulation = Simulator::simulate(&Apt, &host, &dpkg("python3", "python3")).unwrap();
        assert!(simulation.removes.is_empty());
        assert_eq!(
            simulation.refused,
            [
                "Unable to satisfy dependencies. Reached two conflicting assignments: \
                 1. shim-signed:amd64 is selected for install \
                 2. shim-signed:amd64 Depends grub2-common (>= 2.04-1ubuntu24)",
                "Error, pkgProblemResolver::Resolve generated breaks."
            ]
        );
    }

    #[test]
    fn a_package_dpkg_selects_to_hold_is_held_with_apt_mark() {
        let runner = FakeRunner::new().respond(
            "dpkg-query --show --showformat=${binary:Package}\\t${db:Status-Want}\\n",
            "vim\thold\nlibc6:amd64\tinstall\ncurl\thold\n",
        );
        let host = Fixture::new().host(runner);
        let installed = [at_version("vim", "2:9.1-1"), at_version("libc6:amd64", "2.41-12")];
        assert_eq!(
            Holds::held(&Apt, &host, &installed).unwrap(),
            [("vim".to_string(), "held with apt-mark".to_string())],
            "a held package that is not installed is left out"
        );
        assert_eq!(
            Holds::plan(&Apt, &host, &installed[0], false).unwrap().steps,
            [Step::hold_package(
                "apt",
                "vim",
                false,
                vec!["apt-mark".into(), "unhold".into(), "vim".into()]
            )]
        );
    }

    /// The start of what `apt-get changelog bsdutils` printed on Ubuntu 26.04: apt's download line, then the source
    /// package's entries, which name versions without the binary package's epoch.
    const CHANGELOG: &str = "Get:1 https://changelogs.ubuntu.com util-linux 2.41.3-3ubuntu2.4 Changelog [80 kB]\n\
        util-linux (2.41.3-3ubuntu2.4) resolute-security; urgency=medium\n\
        \n\
        \x20 * SECURITY UPDATE: Improper validation of mount helper exit status\n\
        \x20   - CVE-2026-76642\n\
        \n\
        \x20-- Charles Cochran <charles.cochran@canonical.com>  Mon, 23 Nov 2026 14:53:26 -0500\n\
        \n\
        util-linux (2.41.3-3ubuntu2.2) resolute-security; urgency=medium\n\
        \n\
        \x20 * SECURITY UPDATE: Heap use-after-free via crafted block device image\n";

    #[test]
    fn notes_are_the_changelog_entries_newer_than_the_installed_version() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new().respond("apt-get changelog bsdutils", CHANGELOG));
        let package = at_version("bsdutils:amd64", "1:2.41.3-3ubuntu2.2");
        let update = Update::of(&package, "1:2.41.3-3ubuntu2.4");
        let notes = Apt.notes(&host, &package, &update).unwrap().unwrap();
        assert!(
            notes.text.starts_with("util-linux (2.41.3-3ubuntu2.4)"),
            "{}",
            notes.text
        );
        assert!(notes.text.ends_with("-0500"), "{}", notes.text);

        // Installed at a version the changelog does not name: its latest entries.
        let package = at_version("bsdutils:amd64", "2.40-1");
        let notes = Apt.notes(&host, &package, &update).unwrap().unwrap();
        assert!(notes.text.ends_with("block device image"), "{}", notes.text);
    }
}
