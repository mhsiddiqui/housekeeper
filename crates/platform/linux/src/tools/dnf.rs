//! dnf, which changes the RPM database on Fedora, RHEL and their rebuilds.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use housekeeper_core::history::unix_now;
use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, HoldPlan, Holds, Host, InstallFile, InstallPlan, InstallSimulation,
    InstallSimulator, LockHolder, Package, PackageHold, PackageInstall, PackageLock, PackageRemoval, PackageUpgrade,
    ReleaseNotes, RemovalPlan, Remover, Simulation, Simulator, SourceError, Step, Update, UpdatePlan, UpdateSimulation,
    Updater, UpgradeTo, VersionChange,
};

use super::{
    RPM_LOCKS, command_for, install_command_for, installation, installed_rpm, removal, removal_of_all,
    rpm_install_simulation, rpm_installed, rpm_simulation, rpm_upgrade_to, without_epoch,
};
use crate::lock;
use crate::provider::{LinuxTool, PackageTool, Serves, register_package_tool};

pub struct Dnf;

impl LinuxTool for Dnf {
    const SERVES: Serves = Serves {
        families: &["fedora"],
        image_based: false,
    };

    fn create() -> Self {
        Self
    }
}
register_package_tool!(Dnf);

impl PackageTool for Dnf {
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

/// One line per newest version of an installed package: name, processor, `[epoch:]version-release` and repository.
/// Real tabs, which dnf5 does not expand from `\t`; dnf4 adds a newline of its own, so lines may be blank.
const QUERY_FORMAT: &str = "%{name}\t%{arch}\t%{evr}\t%{repoid}\n";

/// dnf answers as the user, from the user's own copy of the repository metadata, refreshed first (D57).
impl Updater for Dnf {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut checked = Checked::default();
        let listing = match newest(host, "--refresh") {
            Ok(listing) => {
                checked.data_from = Some(unix_now());
                listing
            }
            // Without a cache to fall back on, why the refresh failed is the answer.
            Err(refresh) => match newest(host, "--cacheonly") {
                Ok(listing) => {
                    checked.warnings.push(format!(
                        "could not fetch the repository metadata ({}); compared against dnf's cache",
                        refresh.reason()
                    ));
                    listing
                }
                Err(_) => return Err(refresh),
            },
        };
        let security = security_fixes(host).unwrap_or_else(|error| {
            checked
                .warnings
                .push(format!("could not read dnf's security advisories: {}", error.reason()));
            HashSet::new()
        });
        checked.updates = listing
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let (name, arch, evr, repo) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
                let package = installed_rpm(installed, name, arch)?;
                let nevra = format!("{name}-{}.{arch}", without_epoch(evr));
                Some(
                    Update::of(package, evr)
                        .origin(repo.trim())
                        .security(security.contains(&nevra)),
                )
            })
            .collect();
        Ok(checked)
    }

    /// By `name-[epoch:]version-release.arch` at the version the check found (`dnf upgrade`), so dnf installs what was
    /// reviewed (D58). dnf5 says as the user what the update takes (`dnf upgrade --assumeno`); dnf4 does so only as
    /// root, and then the root helper asks it before changing anything (D59).
    fn plan(&self, host: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let packages: Vec<_> = updates.iter().map(rpm_upgrade_to).collect();
        let argv = command_for(&["dnf", "upgrade", "--assumeyes"], &specs(&packages));
        let plan = UpdatePlan::new(updates, vec![Step::upgrade_packages("dnf", packages.clone(), argv)]);
        match simulate_upgrade(host, &packages) {
            Err(error) if error.reason().contains("superuser privileges") => Ok(plan.caution(
                "this dnf works out what else the update takes only as root, so the root helper asks it before \
                 changing anything and stops if it would remove a package, naming it so you can allow it",
            )),
            simulation => Ok(plan.simulated(simulation)),
        }
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }

    /// The repositories' advisories for the package's available update (`dnf advisory info --contains-pkgs` on
    /// dnf5, `dnf updateinfo info` on dnf4), without the advisories' package lists (D61). Many repositories, and every
    /// third-party one, publish none.
    fn notes(&self, host: &Host, package: &Package, _: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        let (cmd, from) = if host.exists("/usr/bin/dnf5") {
            let cmd = Cmd::new("dnf").args(["--quiet", "advisory", "info"]);
            (
                cmd.arg(format!("--contains-pkgs={}", package.name)),
                "`dnf advisory info`",
            )
        } else {
            let cmd = Cmd::new("dnf").args(["--quiet", "updateinfo", "info", package.name.as_str()]);
            (cmd, "`dnf updateinfo info`")
        };
        let advisories = without_package_lists(&host.run_ok(&cmd.timeout(CHECK_TIMEOUT))?);
        Ok((!advisories.is_empty()).then(|| ReleaseNotes {
            from: from.to_string(),
            text: advisories,
        }))
    }
}

/// dnf's advisory text without what comes before the first advisory (repository loading) and without the
/// `Collection` lists, which name every build of every package in the advisory, for every architecture.
fn without_package_lists(info: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut started = false;
    let mut in_collection = false;
    for line in info.lines() {
        // dnf4 opens each advisory with a line of `=`, dnf5 with its `Name`.
        started = started || line.starts_with("====") || line.starts_with("Name ");
        if line.starts_with("Collection") {
            in_collection = true;
            continue;
        }
        if in_collection && line.starts_with(char::is_whitespace) {
            continue;
        }
        in_collection = false;
        if started {
            kept.push(line);
        }
    }
    kept.join("\n").trim().to_string()
}

/// dnf5's version locks (`dnf versionlock`, built in).
const DNF5_LOCKS: &str = "/etc/dnf/versionlock.toml";
/// dnf4's version locks, kept by its versionlock plugin.
const DNF4_LOCKS: &str = "/etc/dnf/plugins/versionlock.list";
/// The plugin's configuration, there when dnf4's versionlock plugin is installed.
const DNF4_PLUGIN: &str = "/etc/dnf/plugins/versionlock.conf";

/// dnf's holds are version locks (D60), read from their files, which anyone may read: dnf5's TOML (`name = "curl"`
/// under `[[packages]]`) and dnf4's plugin's list (`curl-0:8.6.0-1.fc40.*`; `!` lines exclude, not lock).
impl Holds for Dnf {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let mut names = Vec::new();
        if let Some(toml) = host.read_optional(DNF5_LOCKS)? {
            names.extend(dnf5_locked(&toml));
        }
        if let Some(list) = host.read_optional(DNF4_LOCKS)? {
            names.extend(dnf4_locked(&list));
        }
        Ok(installed
            .iter()
            .filter(|package| names.contains(&package.name))
            .map(|package| (package.id.clone(), "locked with dnf versionlock".to_string()))
            .collect())
    }

    fn plan(&self, host: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        Ok(match self.hold_command(host, &package.name, hold) {
            Some(argv) => HoldPlan::new(vec![Step::hold_package("dnf", &package.name, hold, argv)]),
            None => HoldPlan::blocked(
                "this dnf locks versions only with its versionlock plugin, which is not installed \
                 (python3-dnf-plugin-versionlock)",
            ),
        })
    }
}

/// `dnf versionlock add` (which locks the installed version) or `delete`, through the root helper; with dnf4 only when
/// its plugin is installed.
impl PackageHold for Dnf {
    fn hold_command(&self, host: &Host, package: &str, hold: bool) -> Option<Vec<String>> {
        let dnf5 = host.exists("/usr/bin/dnf5");
        if !dnf5 && !host.exists(DNF4_PLUGIN) {
            return None;
        }
        let verb = if hold { "add" } else { "delete" };
        Some(command_for(&["dnf", "versionlock", verb], &[package.to_string()]))
    }
}

/// The package names dnf5's `versionlock.toml` locks: each `name` of a `[[packages]]` table.
fn dnf5_locked(toml: &str) -> Vec<String> {
    let mut table = "";
    let mut names = Vec::new();
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            table = line;
        } else if let Some((key, value)) = line.split_once('=') {
            if table == "[[packages]]" && key.trim() == "name" {
                names.push(value.trim().trim_matches('"').to_string());
            }
        }
    }
    names
}

/// The package names dnf4's plugin locks: `name-[epoch:]version-release.*` lines, without comments and excludes.
fn dnf4_locked(list: &str) -> Vec<String> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!'))
        .filter_map(|line| {
            let nevr = line.strip_suffix(".*").unwrap_or(line);
            let (name_version, _release) = nevr.rsplit_once('-')?;
            let (name, _version) = name_version.rsplit_once('-')?;
            Some(name.to_string())
        })
        .collect()
}

/// The root helper refreshes dnf's metadata, asks dnf as root what the update takes, and updates by
/// `name-version.arch` at the reviewed versions (D59).
impl PackageUpgrade for Dnf {
    fn refresh(&self) -> Option<Vec<String>> {
        Some(command_for(&["dnf", "makecache", "--refresh"], &[]))
    }

    fn simulate(&self, host: &Host, packages: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
        packages.map(|packages| simulate_upgrade(host, packages))
    }

    fn upgrade_command(&self, _: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>> {
        Some(command_for(&["dnf", "upgrade", "--assumeyes"], &specs(packages)))
    }

    fn system_command(&self, _: &Host) -> Option<Vec<String>> {
        None
    }
}

/// `name-version.arch` for each `name.arch` package, as `dnf upgrade` takes a version.
fn specs(packages: &[UpgradeTo]) -> Vec<String> {
    packages
        .iter()
        .map(|to| match to.package.rsplit_once('.') {
            Some((name, arch)) => format!("{name}-{}.{arch}", to.version),
            None => format!("{}-{}", to.package, to.version),
        })
        .collect()
}

/// `dnf upgrade --assumeno` of `packages`, which resolves the transaction and stops before it. dnf4 answers only root
/// ("superuser privileges", in the error).
fn simulate_upgrade(host: &Host, packages: &[UpgradeTo]) -> Result<UpdateSimulation, SourceError> {
    let cmd = Cmd::new("dnf")
        .args(["upgrade", "--assumeno"])
        .args(specs(packages))
        .timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd)?;
    let said = format!("{}\n{}", output.stdout, output.stderr);
    transaction(&said).ok_or_else(|| SourceError::CommandFailed {
        command: cmd.to_string(),
        code: output.code,
        stderr: output.stderr.trim().to_string(),
    })
}

/// What dnf's transaction table says: its `Upgrading:` entries with the version each `replacing` line names (dnf5),
/// the packages under `Installing…:` and `Removing…:`, or the problems after `Failed to resolve the transaction:`
/// (dnf5) or `Error:` (dnf4). dnf4 puts a name too long for its column on a line of its own. `None` when the output
/// has none of these (dnf failed otherwise).
fn transaction(said: &str) -> Option<UpdateSimulation> {
    let mut simulation = UpdateSimulation {
        by: "`dnf upgrade --assumeno`".to_string(),
        ..UpdateSimulation::default()
    };
    let problems = said
        .split_once("Failed to resolve the transaction:")
        .or_else(|| said.split_once("Error: \n"))
        .map(|(_, problems)| problems);
    if let Some(problems) = problems {
        for line in problems.lines().map(str::trim).filter(|line| !line.is_empty()) {
            match simulation.refused.last_mut() {
                Some(last) if line.starts_with('-') => {
                    last.push(' ');
                    last.push_str(line);
                }
                _ => simulation.refused.push(line.to_string()),
            }
        }
        return Some(simulation);
    }
    if !said.contains("Transaction Summary") {
        return None;
    }
    let evr = |word: &str| word.strip_prefix("0:").unwrap_or(word).to_string();
    let mut section = "";
    let mut wrapped: Option<&str> = None;
    for line in said.lines() {
        if !line.starts_with(' ') {
            section = line.trim_end();
            wrapped = None;
            continue;
        }
        let mut words: Vec<&str> = line.split_whitespace().collect();
        if let [name] = words.as_slice() {
            wrapped = Some(name);
            continue;
        }
        if let Some(name) = wrapped.take() {
            words.insert(0, name);
        }
        match (section, words.as_slice()) {
            ("Upgrading:", ["replacing", _, _, old, ..]) => {
                if let Some(last) = simulation.upgrades.last_mut() {
                    last.from = Some(evr(old));
                }
            }
            ("Upgrading:", [name, _, version, ..]) => {
                simulation.upgrades.push(VersionChange::new(*name, None, evr(version)));
            }
            (section, [name, _, version, ..]) if section.starts_with("Installing") => {
                simulation.installs.push(VersionChange::new(*name, None, evr(version)));
            }
            (section, [name, arch, version, ..]) if section.starts_with("Removing") => {
                simulation.removes.push(format!("{name}-{}.{arch}", evr(version)));
            }
            _ => {}
        }
    }
    Some(simulation)
}

/// The newest version of each installed package that has one, `metadata` saying whether dnf refreshes its copy of
/// the repository metadata first (`--refresh`) or reads only what it has (`--cacheonly`). A failure names the command
/// without its query format, which holds a tab and a newline.
fn newest(host: &Host, metadata: &str) -> Result<String, SourceError> {
    let cmd = Cmd::new("dnf")
        .args(["repoquery", "--quiet", metadata, "--upgrades", "--latest-limit", "1"])
        .args(["--queryformat", QUERY_FORMAT])
        .timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd)?;
    if !output.success() {
        return Err(SourceError::CommandFailed {
            command: format!("dnf repoquery {metadata} --upgrades"),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        });
    }
    Ok(output.stdout)
}

/// The packages security advisories fix, as `name-version-release.arch`: every word of `dnf updateinfo list
/// --security`, whose layout differs between dnf4 (`ID severity/Sec. nevra`) and dnf5 (a table).
fn security_fixes(host: &Host) -> Result<HashSet<String>, SourceError> {
    let cmd = Cmd::new("dnf")
        .args(["updateinfo", "list", "--security", "--quiet"])
        .timeout(CHECK_TIMEOUT);
    Ok(host.run_ok(&cmd)?.split_whitespace().map(str::to_string).collect())
}

/// `dnf install` with the file's path, which installs what it requires from the repositories too.
impl PackageInstall for Dnf {
    fn formats(&self) -> &'static [&'static str] {
        &["rpm"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        Ok(install_command_for(&["dnf", "install", "--assumeyes"], host, file))
    }
}

impl FileInstaller for Dnf {
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        installation(self, host, file)
    }

    fn simulator(&self) -> Option<&dyn InstallSimulator> {
        Some(self)
    }
}

/// dnf4 will not resolve a transaction without root, so the RPM database answers (D33).
impl InstallSimulator for Dnf {
    fn simulate(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
        rpm_install_simulation(host, file)
    }
}

/// The RPM database's lock, which dnf (and anything else changing packages) holds through its transaction.
impl PackageLock for Dnf {
    fn holder(&self, host: &Host) -> Option<LockHolder> {
        lock::holder(host, &RPM_LOCKS)
    }
}

/// The tool's own command empties what it downloaded and can download again (D69).
impl housekeeper_core::PackageCache for Dnf {
    fn cache_folders(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/var/cache/libdnf5"), PathBuf::from("/var/cache/dnf")]
    }

    fn clean_command(&self) -> Vec<String> {
        command_for(&["dnf", "clean", "all"], &[])
    }
}

impl PackageRemoval for Dnf {
    fn tool(&self) -> &'static str {
        "dnf"
    }

    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        rpm_installed(host, package)
    }

    /// Without repositories: removing needs only what is installed, and a mirror that is down or slow must not stop it.
    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["dnf", "remove", "--assumeyes", "--disablerepo=*"], packages)
    }
}

impl Remover for Dnf {
    /// By its full NEVRA, so one of several installed kernels goes and not all of them.
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(removal(self, &package.id))
    }

    fn simulator(&self) -> Option<&dyn Simulator> {
        Some(self)
    }
}

/// dnf removes what needs a package along with it; dnf4 will not simulate without root, so the RPM database answers.
impl Simulator for Dnf {
    fn simulate(&self, host: &Host, package: &Package) -> Result<Simulation, SourceError> {
        rpm_simulation(host, package)
    }
}

/// What dnf says is no longer needed: `dnf repoquery --unneeded`, the leaves it installed as dependencies, read from
/// the installed packages alone (no repository is loaded, so it needs no network and no root). dnf's own `autoremove`
/// simulation needs root (D33), so the RPM database answers what removing them takes, as for one package.
impl housekeeper_core::OrphanFinder for Dnf {
    fn orphans(&self, host: &Host, installed: &[Package]) -> Result<housekeeper_core::OrphansFound, SourceError> {
        let cmd = Cmd::new("dnf")
            .args(["repoquery", "--quiet", "--unneeded", "--disablerepo=*"])
            .args(["--queryformat", UNNEEDED_FORMAT]);
        let listing = host.run_ok(&cmd)?;
        Ok(housekeeper_core::OrphansFound {
            by: "`dnf repoquery --unneeded`".to_string(),
            ids: unneeded_ids(&listing, installed),
        })
    }

    fn plan(&self, host: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let mut plan = removal_of_all(self, packages);
        let mut removes: Vec<String> = Vec::new();
        for package in packages {
            for id in rpm_simulation(host, package)?.removes {
                if !removes.contains(&id) {
                    removes.push(id);
                }
            }
        }
        plan.simulation = Some(Simulation {
            by: "the RPM database (what needs them, and what needs those)".to_string(),
            removes,
            refused: Vec::new(),
        });
        Ok(plan)
    }
}

/// One line per package: name, processor and `[epoch:]version-release`, with real tabs (dnf5 does not expand `\t`).
const UNNEEDED_FORMAT: &str = "%{name}\t%{arch}\t%{evr}\n";

/// The ids of the installed packages `listing` names; blank lines (dnf4 adds one) and packages the scan does not have
/// are left out.
fn unneeded_ids(listing: &str, installed: &[Package]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for line in listing.lines() {
        let mut fields = line.split('\t');
        let (Some(name), Some(arch), Some(evr)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        let id = format!("{name}-{}.{arch}", without_zero_epoch(evr));
        if installed.iter().any(|package| package.id == id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// `evr` without an epoch of `0`, which the RPM database's ids leave out.
fn without_zero_epoch(evr: &str) -> &str {
    evr.strip_prefix("0:").unwrap_or(evr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};
    use housekeeper_core::{Action, Output, Scope, SourceId};

    fn rpm(name: &str, evr: &str, arch: &str, installed_at: i64) -> Package {
        let mut package = Package::new(
            SourceId::new("rpm"),
            format!("{name}-{evr}.{arch}"),
            name,
            Scope::System,
        );
        package.version = Some(evr.into());
        package.installed_at = Some(installed_at);
        package
    }

    fn query(metadata: &str) -> String {
        format!("dnf repoquery --quiet {metadata} --upgrades --latest-limit 1 --queryformat {QUERY_FORMAT}")
    }

    const ADVISORIES: &str = "dnf updateinfo list --security --quiet";

    #[test]
    fn what_dnf_calls_unneeded_is_matched_to_the_installed_packages() {
        let installed = [
            rpm("libfoo", "1.2-3.fc45", "x86_64", 10),
            rpm("libbar", "2:4.0-1.fc45", "i686", 10),
            rpm("vim-minimal", "2:9.2-2.fc45", "x86_64", 10),
        ];
        let listing = "libfoo\tx86_64\t0:1.2-3.fc45\n\nlibbar\ti686\t2:4.0-1.fc45\n\ngone\tnoarch\t1-1\n";
        assert_eq!(
            unneeded_ids(listing, &installed),
            ["libfoo-1.2-3.fc45.x86_64", "libbar-2:4.0-1.fc45.i686"],
        );
    }

    #[test]
    fn each_newer_version_names_its_repository_and_whether_an_advisory_calls_it_a_security_fix() {
        // dnf5: a table of advisories, and no blank lines between packages.
        let runner = FakeRunner::new()
            .respond(
                &query("--refresh"),
                "curl\tx86_64\t8.21.0-9.fc45\tupdates\nkernel\tx86_64\t6.19.3-200.fc45\tupdates\n\
                 vim-minimal\tx86_64\t2:9.2.1302-3.fc45\tupdates\n",
            )
            .respond(
                ADVISORIES,
                "Name                   Type     Severity  Package                    Issued\n\
                 FEDORA-2026-f2ecc7c470 security Important curl-8.21.0-9.fc45.x86_64  2026-11-08 17:08:59\n",
            );
        let installed = [
            rpm("curl", "8.21.0-8.fc45", "x86_64", 10),
            rpm("kernel", "6.19.1-200.fc45", "x86_64", 10),
            rpm("kernel", "6.19.2-200.fc45", "x86_64", 20),
            rpm("vim-minimal", "2:9.2.1302-2.fc45", "x86_64", 10),
        ];
        let checked = Updater::check(&Dnf, &Fixture::new().host(runner), &installed).unwrap();

        let found: Vec<(&str, &str, bool)> = checked
            .updates
            .iter()
            .map(|update| (update.id.as_str(), update.version.as_str(), update.security))
            .collect();
        assert_eq!(
            found,
            [
                ("curl-8.21.0-8.fc45.x86_64", "8.21.0-9.fc45", true),
                ("kernel-6.19.2-200.fc45.x86_64", "6.19.3-200.fc45", false),
                ("vim-minimal-2:9.2.1302-2.fc45.x86_64", "2:9.2.1302-3.fc45", false),
            ]
        );
        assert_eq!(checked.updates[0].origin.as_deref(), Some("updates"));
        assert!(checked.data_from.is_some() && checked.warnings.is_empty());
    }

    #[test]
    fn offline_dnfs_cache_answers_and_the_warning_says_why() {
        // dnf4: a blank line after each package, and `ID severity/Sec. nevra` advisories.
        let runner = FakeRunner::new()
            .respond_with(
                &query("--refresh"),
                Output {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "Error: Failed to download metadata for repo 'baseos'\n".into(),
                },
            )
            .respond(&query("--cacheonly"), "expat\tx86_64\t2.5.0-9.el9_9.8\tbaseos\n\n")
            .respond(
                ADVISORIES,
                "ALSA-2026:100679 Important/Sec. expat-2.5.0-9.el9_9.8.x86_64\n",
            );
        let installed = [rpm("expat", "2.5.0-9.el9_9.7", "x86_64", 10)];
        let checked = Updater::check(&Dnf, &Fixture::new().host(runner), &installed).unwrap();

        assert_eq!(checked.updates.len(), 1);
        assert!(checked.updates[0].security);
        assert_eq!(checked.data_from, None, "dnf does not say how old its cache is");
        assert_eq!(
            checked.warnings,
            [
                "could not fetch the repository metadata (Error: Failed to download metadata for repo 'baseos'); \
                 compared against dnf's cache"
            ]
        );
    }

    /// `dnf upgrade --assumeno curl-8.21.0-9.fc45.x86_64 dnf5-5.4.8.0-2.fc45.x86_64` as an ordinary user on Fedora 45,
    /// cut to those two upgrades (it also listed four libraries they need) and the summary counted again.
    const DNF5_UPGRADE: &str = "\
Package                          Arch   Version          Repository                            Size
Upgrading:
 curl                            x86_64 0:8.21.0-9.fc45  updates                          487.9 KiB
   replacing curl                x86_64 0:8.21.0-8.fc45  b704409885364945b3d86ac354cb16b4 487.9 KiB
 dnf5                            x86_64 0:5.4.8.0-2.fc45 updates                            3.7 MiB
   replacing dnf5                x86_64 0:5.4.6.0-3.fc45 f18332a422324da9b45596b39ceaf28a   3.4 MiB
Installing weak dependencies:
 libdnf5-plugin-expired-pgp-keys x86_64 0:5.4.8.0-2.fc45 updates                          101.7 KiB

Transaction Summary:
 Installing:         1 package
 Upgrading:          2 packages
 Replacing:          2 packages

Operation aborted by the user.
";

    fn curl_and_dnf5() -> [Update; 2] {
        [
            Update::of(&rpm("curl", "8.21.0-8.fc45", "x86_64", 10), "8.21.0-9.fc45"),
            Update::of(&rpm("dnf5", "5.4.6.0-3.fc45", "x86_64", 10), "5.4.8.0-2.fc45"),
        ]
    }

    const ASSUMENO: &str = "dnf upgrade --assumeno curl-8.21.0-9.fc45.x86_64 dnf5-5.4.8.0-2.fc45.x86_64";

    #[test]
    fn dnf5_says_as_the_user_what_the_update_takes() {
        let runner = FakeRunner::new().respond_with(
            ASSUMENO,
            Output {
                code: Some(1),
                stdout: DNF5_UPGRADE.into(),
                stderr: String::new(),
            },
        );
        let plan = Updater::plan(&Dnf, &Fixture::new().host(runner), &[], &curl_and_dnf5()).unwrap();
        let Action::UpgradePackages { packages, argv, .. } = &plan.steps[0].action else {
            panic!("{:?}", plan.steps);
        };
        assert_eq!(packages[0].package, "curl.x86_64");
        assert_eq!(
            argv.join(" "),
            "dnf upgrade --assumeyes curl-8.21.0-9.fc45.x86_64 dnf5-5.4.8.0-2.fc45.x86_64"
        );
        let simulation = plan.simulation.unwrap();
        let shown = |changes: &[VersionChange]| changes.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            shown(&simulation.upgrades),
            [
                "curl 8.21.0-8.fc45 → 8.21.0-9.fc45",
                "dnf5 5.4.6.0-3.fc45 → 5.4.8.0-2.fc45"
            ]
        );
        assert_eq!(
            shown(&simulation.installs),
            ["libdnf5-plugin-expired-pgp-keys 5.4.8.0-2.fc45"]
        );
        assert!(simulation.removes.is_empty() && simulation.refused.is_empty());
        assert!(plan.cautions.is_empty());
    }

    #[test]
    fn dnf4_resolves_only_as_root_so_the_plan_says_the_helper_asks_it() {
        let runner = FakeRunner::new().respond_with(
            ASSUMENO,
            Output {
                code: Some(1),
                stdout: String::new(),
                stderr: "Error: This command has to be run with superuser privileges (under the root user on most \
                         systems).\n"
                    .into(),
            },
        );
        let plan = Updater::plan(&Dnf, &Fixture::new().host(runner), &[], &curl_and_dnf5()).unwrap();
        assert!(plan.simulation.is_none());
        assert_eq!(plan.cautions.len(), 1, "{:?}", plan.cautions);
    }

    #[test]
    fn a_transaction_dnf5_cannot_resolve_is_its_refusal() {
        // dnf5's layout for a problem, written for the test.
        let said = "Failed to resolve the transaction:\nProblem: cannot install the best update candidate for package \
                    foo-1-1.x86_64\n  - nothing provides libbar.so.2 needed by foo-2-1.x86_64\n";
        let simulation = transaction(said).unwrap();
        assert_eq!(
            simulation.refused,
            [
                "Problem: cannot install the best update candidate for package foo-1-1.x86_64 - nothing provides \
                 libbar.so.2 needed by foo-2-1.x86_64"
            ]
        );
    }

    #[test]
    fn dnf4_as_root_says_what_the_update_takes_in_its_own_table() {
        // `dnf upgrade --assumeno curl-minimal-7.76.1-44.el9_9.1.x86_64 expat-2.5.0-9.el9_9.8.x86_64` as root on
        // AlmaLinux 9; the wrapped name and the removal are written for the test.
        let said = "\
Last metadata expiration check: 0:00:02 ago on Thu Dec  3 07:54:32 2026.
Dependencies resolved.
================================================================================
 Package               Architecture Version                  Repository    Size
================================================================================
Upgrading:
 curl-minimal          x86_64       7.76.1-44.el9_9.1        baseos       127 k
 expat                 x86_64       2.5.0-9.el9_9.8          baseos       123 k
 libcurl-minimal-with-a-very-long-name
                       x86_64       7.76.1-44.el9_9.1        baseos       226 k
Removing dependent packages:
 curl-plugin           x86_64       1.0-1.el9                @baseos       10 k

Transaction Summary
================================================================================
Upgrade  3 Packages

Total download size: 476 k
Operation aborted.
";
        let simulation = transaction(said).unwrap();
        let names: Vec<&str> = simulation
            .upgrades
            .iter()
            .map(|change| change.package.as_str())
            .collect();
        assert_eq!(
            names,
            ["curl-minimal", "expat", "libcurl-minimal-with-a-very-long-name"]
        );
        assert_eq!(simulation.upgrades[2].to, "7.76.1-44.el9_9.1");
        assert_eq!(simulation.removes, ["curl-plugin-1.0-1.el9.x86_64"]);
    }

    #[test]
    fn version_locks_of_dnf5_and_dnf4_are_holds_and_dnf4_needs_its_plugin_to_add_one() {
        let fixture = Fixture::new();
        // What `dnf versionlock add curl` wrote on Fedora 45, and dnf4's plugin on AlmaLinux 9 (an exclude added).
        fixture.file(
            "/etc/dnf/versionlock.toml",
            "version = \"1.0\"\n\n[[packages]]\nname = \"curl\"\ncomment = \"Added by 'versionlock add' command\"\n\n\
             [[packages.conditions]]\nkey = \"evr\"\ncomparator = \"=\"\nvalue = \"8.21.0-8.fc45\"\n",
        );
        fixture.file(
            "/etc/dnf/plugins/versionlock.list",
            "\n# Added lock on Thu Dec  3 10:01:42 2026\nexpat-0:2.5.0-9.el9_9.8.*\n!vim-enhanced-2:9.1-1.el9.*\n",
        );
        let installed = [
            rpm("curl", "8.21.0-8.fc45", "x86_64", 10),
            rpm("expat", "2.5.0-9.el9_9.8", "x86_64", 10),
            rpm("vim-enhanced", "2:9.1-1.el9", "x86_64", 10),
        ];
        let host = fixture.host(FakeRunner::new());
        let held: Vec<String> = Holds::held(&Dnf, &host, &installed)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(held, [installed[0].id.clone(), installed[1].id.clone()]);

        let blocked = Holds::plan(&Dnf, &host, &installed[2], true).unwrap();
        assert!(
            blocked.blockers[0].contains("python3-dnf-plugin-versionlock"),
            "{blocked:?}"
        );
        fixture.file("/usr/bin/dnf5", "");
        let plan = Holds::plan(&Dnf, &fixture.host(FakeRunner::new()), &installed[2], true).unwrap();
        assert_eq!(
            plan.steps,
            [Step::hold_package(
                "dnf",
                "vim-enhanced",
                true,
                vec!["dnf".into(), "versionlock".into(), "add".into(), "vim-enhanced".into()]
            )]
        );
    }

    #[test]
    fn notes_are_the_advisories_without_their_package_lists() {
        // dnf5 on Fedora 45, `--quiet`: the advisory, then every build it covers.
        let dnf5 = "Name        : FEDORA-2026-f2ecc7c470\n\
            Title       : curl-8.21.0-9.fc45\n\
            Type        : security\n\
            Description : - multi: adjust the cleanup order in multi_done (CVE-2026-92392)\n\
            Collection  : \n\
            \x20 Packages  : curl-8.21.0-9.fc45.src\n\
            \x20           : curl-8.21.0-9.fc45.x86_64\n";
        let fixture = Fixture::new();
        fixture.file("/usr/bin/dnf5", "");
        let host = fixture.host(FakeRunner::new().respond("dnf --quiet advisory info --contains-pkgs=curl", dnf5));
        let curl = Package::new(SourceId::new("rpm"), "curl", "curl", Scope::System);
        let notes = Dnf
            .notes(&host, &curl, &Update::of(&curl, "8.21.0-9.fc45"))
            .unwrap()
            .unwrap();
        assert_eq!(notes.from, "`dnf advisory info`");
        assert!(notes.text.ends_with("(CVE-2026-92392)"), "{}", notes.text);

        // dnf4 on AlmaLinux 9 prints the repositories it loads first.
        let dnf4 = "AlmaLinux 9 - BaseOS  532 kB/s |  11 MB     00:21\n\
            ===============================================================================\n\
            \x20 Important: expat security update\n\
            ===============================================================================\n\
            \x20 Update ID: ALSA-2026:100679\n";
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new().respond("dnf --quiet updateinfo info expat", dnf4));
        let expat = Package::new(SourceId::new("rpm"), "expat", "expat", Scope::System);
        let notes = Dnf
            .notes(&host, &expat, &Update::of(&expat, "2.5.0-6"))
            .unwrap()
            .unwrap();
        assert!(notes.text.starts_with("====="), "{}", notes.text);
        assert!(notes.text.ends_with("ALSA-2026:100679"), "{}", notes.text);
        // A package without advisories.
        let host = fixture.host(FakeRunner::new().respond("dnf --quiet updateinfo info expat", ""));
        assert_eq!(Dnf.notes(&host, &expat, &Update::of(&expat, "2.5.0-6")).unwrap(), None);
    }
}
