//! zypper, which changes the RPM database on openSUSE and SUSE Linux Enterprise.

use std::path::{Path, PathBuf};

use housekeeper_core::text::{key_values, wildcard_match};
use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, HoldPlan, Holds, Host, InstallFile, InstallPlan, InstallSimulation,
    InstallSimulator, LockHolder, Package, PackageHold, PackageInstall, PackageLock, PackageRemoval, PackageUpgrade,
    ReleaseNotes, RemovalPlan, Remover, Simulation, Simulator, SourceError, Step, Update, UpdatePlan, UpdateSimulation,
    Updater, UpgradeTo, VersionChange,
};

use super::{
    RPM_LOCKS, command_for, install_command_for, installation, installed_rpm, removal, rpm_install_simulation,
    rpm_installed, rpm_signed, rpm_simulation, rpm_upgrade_to,
};
use crate::appstream::{self, upstream_version};
use crate::files::mtime;
use crate::lock::{self, LockFile};
use crate::provider::{LinuxTool, PackageTool, Serves, register_package_tool};
use crate::xml::{attribute, first_tag, tagged, unescape};

pub struct Zypper;

impl LinuxTool for Zypper {
    const SERVES: Serves = Serves {
        families: &["suse"],
        image_based: false,
    };

    fn create() -> Self {
        Self
    }
}
register_package_tool!(Zypper);

impl PackageTool for Zypper {
    fn package_cache(&self) -> Option<&dyn housekeeper_core::PackageCache> {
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

/// One folder per repository, which refreshing it (as root) touches.
const RAW_CACHE: &str = "/var/cache/zypp/raw";

/// `zypper --xmlout list-updates`, as the user, against the repository data as root last refreshed it, since only root
/// may refresh it (D57). How old that data is comes from the repository refreshed longest ago.
impl Updater for Zypper {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let cmd = Cmd::new("zypper")
            .args(["--non-interactive", "--xmlout", "list-updates"])
            .timeout(CHECK_TIMEOUT);
        let output = host.run(&cmd)?;
        let messages = |kind: &str| -> Vec<String> {
            tagged(&output.stdout, "message")
                .filter(|(attributes, _)| attribute(attributes, "type") == Some(kind))
                .map(|(_, text)| unescape(text.trim()))
                .collect()
        };
        if !output.success() {
            let mut errors = messages("error");
            if errors.is_empty() {
                errors.push(output.stderr.trim().to_string());
            }
            return Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: errors.join(" "),
            });
        }
        let updates = tagged(&output.stdout, "update")
            .filter(|(attributes, _)| attribute(attributes, "kind") == Some("package"))
            .filter_map(|(attributes, body)| {
                let name = unescape(attribute(attributes, "name")?);
                let package = installed_rpm(installed, &name, attribute(attributes, "arch")?)?;
                let repository = first_tag(body, "source")
                    .and_then(|source| attribute(source, "alias"))
                    .map(unescape)
                    .unwrap_or_default();
                Some(Update::of(package, unescape(attribute(attributes, "edition")?)).origin(repository))
            })
            .collect();
        let data_from = host
            .read_dir(RAW_CACHE)
            .unwrap_or_default()
            .iter()
            .filter_map(|repository| mtime(host, &repository.path))
            .min();
        Ok(Checked {
            updates,
            data_from,
            warnings: messages("warning"),
        })
    }

    /// openSUSE's rolling releases (Tumbleweed, Slowroll) are updated only as a whole, with `zypper dist-upgrade`;
    /// the others by name, with `zypper update` (D58). zypper simulates only as root, so the plan has no simulation.
    fn plan(&self, host: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let as_root = "zypper works out what else the update takes only as root, so the root helper asks it before \
                       changing anything and stops if it would remove a package, naming it so you can allow it";
        if rolling(host)? {
            return Ok(
                UpdatePlan::new(updates, vec![Step::upgrade_system("zypper", system_command())])
                    .caution(
                        "openSUSE Tumbleweed is updated only as a whole (`zypper dist-upgrade`): every package with \
                         a newer version is updated, not only the ones chosen",
                    )
                    .caution(as_root),
            );
        }
        let packages: Vec<_> = updates.iter().map(rpm_upgrade_to).collect();
        let argv = upgrade_command(&packages);
        Ok(UpdatePlan::new(updates, vec![Step::upgrade_packages("zypper", packages, argv)]).caution(as_root))
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }

    /// The release notes in the AppStream data of the repositories zypper last refreshed
    /// (`/var/cache/zypp/raw/<repository>/repodata/*-appdata.xml.gz`) of the app the package ships (D61). Packages
    /// that ship no app, and repositories without such data, have none.
    fn notes(&self, host: &Host, package: &Package, update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        let mut catalogs = Vec::new();
        if host.exists(RAW_CACHE) {
            for repository in host.read_dir(RAW_CACHE)? {
                let repodata = repository.path.join("repodata");
                if host.exists(&repodata) {
                    catalogs.extend(
                        host.read_dir(&repodata)?
                            .into_iter()
                            .filter(|file| file.name.ends_with("-appdata.xml.gz"))
                            .map(|file| file.path),
                    );
                }
            }
        }
        catalogs.sort();
        let installed = package.version.as_deref().map(upstream_version);
        let available = upstream_version(&update.version);
        Ok(
            appstream::catalog_notes(host, &catalogs, &package.name, installed, available)?.map(|text| ReleaseNotes {
                from: "the repositories' AppStream data".to_string(),
                text,
            }),
        )
    }
}

/// zypper's locks, which anyone may read.
const LOCKS: &str = "/etc/zypp/locks";

/// zypper's holds are package locks (`zypper addlock`, D60): blocks of `key: value` lines in `/etc/zypp/locks`, one
/// per lock, whose `solvable_name` may be a pattern (`libz*`).
impl Holds for Zypper {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let patterns = locked(&host.read_optional(LOCKS)?.unwrap_or_default());
        Ok(installed
            .iter()
            .filter(|package| patterns.iter().any(|pattern| wildcard_match(pattern, &package.name)))
            .map(|package| (package.id.clone(), format!("locked in {LOCKS}")))
            .collect())
    }

    /// `zypper addlock <name>`, or `removelock` of the lock naming it. A lock by a pattern that covers other packages
    /// too is left to the user, who can see what else it covers.
    fn plan(&self, host: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        if !hold {
            let patterns = locked(&host.read_optional(LOCKS)?.unwrap_or_default());
            if let Some(pattern) = patterns
                .iter()
                .find(|pattern| **pattern != package.name && wildcard_match(pattern, &package.name))
            {
                return Ok(HoldPlan::blocked(format!(
                    "it is locked by the pattern {pattern}, which may cover other packages too; remove that lock \
                     with `zypper removelock` yourself"
                )));
            }
        }
        let argv = lock_command(&package.name, hold);
        Ok(HoldPlan::new(vec![Step::hold_package(
            "zypper",
            &package.name,
            hold,
            argv,
        )]))
    }
}

/// `zypper addlock` or `removelock`, through the root helper.
impl PackageHold for Zypper {
    fn hold_command(&self, _: &Host, package: &str, hold: bool) -> Option<Vec<String>> {
        Some(lock_command(package, hold))
    }
}

fn lock_command(package: &str, hold: bool) -> Vec<String> {
    let verb = if hold { "addlock" } else { "removelock" };
    command_for(&["zypper", "--non-interactive", verb], &[package.to_string()])
}

/// The `solvable_name`s of the package locks in zypper's locks file (a lock without a `type` is a package's).
fn locked(locks: &str) -> Vec<String> {
    locks
        .split("\n\n")
        .filter_map(|block| {
            let field = |key: &str| {
                block
                    .lines()
                    .find_map(|line| line.strip_prefix(key)?.strip_prefix(':').map(str::trim))
            };
            let package = field("type").is_none_or(|kind| kind == "package");
            field("solvable_name").filter(|_| package).map(str::to_string)
        })
        .collect()
}

/// The root helper refreshes the repositories, asks zypper what the update takes (`--dry-run`), and updates the
/// whole system on openSUSE's rolling releases, the chosen packages elsewhere (D58, D59). Without a readable
/// `os-release`, it does neither.
impl PackageUpgrade for Zypper {
    fn refresh(&self) -> Option<Vec<String>> {
        Some(command_for(&["zypper", "--non-interactive", "refresh"], &[]))
    }

    fn simulate(&self, host: &Host, packages: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
        Some(dry_run(host, packages))
    }

    fn upgrade_command(&self, host: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>> {
        (!rolling(host).ok()?).then(|| upgrade_command(packages))
    }

    fn system_command(&self, host: &Host) -> Option<Vec<String>> {
        rolling(host).ok()?.then(system_command)
    }
}

fn system_command() -> Vec<String> {
    command_for(&["zypper", "--non-interactive", "dist-upgrade"], &[])
}

/// `zypper update` of each package by `name.arch`.
fn upgrade_command(packages: &[UpgradeTo]) -> Vec<String> {
    let names: Vec<String> = packages.iter().map(|to| to.package.clone()).collect();
    command_for(&["zypper", "--non-interactive", "update"], &names)
}

/// What `zypper --xmlout update --dry-run <packages>` (or `dist-upgrade --dry-run` for the whole system) says it would
/// do: its `install-summary`'s packages to upgrade, install and remove. Only root may ask.
fn dry_run(host: &Host, packages: Option<&[UpgradeTo]>) -> Result<UpdateSimulation, SourceError> {
    let cmd = Cmd::new("zypper").args(["--non-interactive", "--xmlout"]);
    let (cmd, by) = match packages {
        Some(packages) => (
            cmd.args(["update", "--dry-run"])
                .args(packages.iter().map(|to| to.package.clone())),
            "`zypper update --dry-run`",
        ),
        None => (
            cmd.args(["dist-upgrade", "--dry-run"]),
            "`zypper dist-upgrade --dry-run`",
        ),
    };
    let cmd = cmd.timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd)?;
    let errors: Vec<String> = tagged(&output.stdout, "message")
        .filter(|(attributes, _)| attribute(attributes, "type") == Some("error"))
        .map(|(_, text)| unescape(text.trim()))
        .collect();
    if !output.success() {
        return Err(SourceError::CommandFailed {
            command: cmd.to_string(),
            code: output.code,
            stderr: if errors.is_empty() {
                output.stderr.trim().to_string()
            } else {
                errors.join(" ")
            },
        });
    }
    Ok(install_summary(&output.stdout, by))
}

/// The packages of zypper's `<install-summary>`: `<to-upgrade>` (with `edition-old`), `<to-install>` and `<to-remove>`
/// solvables of type `package`, removals as RPM ids (`name-edition.arch`). Empty when zypper has nothing to do.
fn install_summary(xml: &str, by: &str) -> UpdateSimulation {
    let mut simulation = UpdateSimulation {
        by: by.to_string(),
        ..UpdateSimulation::default()
    };
    let packages = |group: &str| -> Vec<(String, String, String, Option<String>)> {
        tagged(xml, group)
            .flat_map(|(_, body)| solvables(body))
            .filter(|attributes| attribute(attributes, "type") == Some("package"))
            .filter_map(|attributes| {
                Some((
                    unescape(attribute(attributes, "name")?),
                    unescape(attribute(attributes, "edition")?),
                    unescape(attribute(attributes, "arch")?),
                    attribute(attributes, "edition-old").map(unescape),
                ))
            })
            .collect()
    };
    for (name, edition, _, old) in packages("to-upgrade") {
        simulation.upgrades.push(VersionChange::new(name, old, edition));
    }
    for (name, edition, _, _) in packages("to-install") {
        simulation.installs.push(VersionChange::new(name, None, edition));
    }
    for (name, edition, arch, _) in packages("to-remove") {
        simulation.removes.push(format!("{name}-{edition}.{arch}"));
    }
    simulation
}

/// The attributes of every `<solvable …>` in `body`, with or without a body of its own.
fn solvables(body: &str) -> Vec<&str> {
    body.split("<solvable")
        .skip(1)
        .filter(|rest| rest.starts_with([' ', '\t', '\n', '\r']))
        .filter_map(|rest| rest.find('>').map(|end| rest[..end].trim_end_matches('/')))
        .collect()
}

/// Whether this is one of openSUSE's rolling releases, by its `os-release` ID.
fn rolling(host: &Host) -> Result<bool, SourceError> {
    let text = match host.read_optional("/etc/os-release")? {
        Some(text) => text,
        None => host.read_optional("/usr/lib/os-release")?.unwrap_or_default(),
    };
    Ok(key_values(&text)
        .any(|(key, value)| key == "ID" && matches!(value.as_str(), "opensuse-tumbleweed" | "opensuse-slowroll")))
}

/// `zypper install` with the file's path, which installs what it requires from the repositories too. zypper refuses a
/// package nobody signed unless told `--allow-unsigned-rpm`, which the plan then says.
impl PackageInstall for Zypper {
    fn formats(&self) -> &'static [&'static str] {
        &["rpm"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        let command: &[&str] = if rpm_signed(host, file)? {
            &["zypper", "--non-interactive", "install"]
        } else {
            &["zypper", "--non-interactive", "install", "--allow-unsigned-rpm"]
        };
        Ok(install_command_for(command, host, file))
    }
}

impl FileInstaller for Zypper {
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        let plan = installation(self, host, file)?;
        Ok(if rpm_signed(host, file.path)? {
            plan
        } else {
            plan.caution(
                "it is not signed, so nobody vouches for where it came from; zypper installs it only with \
                 --allow-unsigned-rpm",
            )
        })
    }

    fn simulator(&self) -> Option<&dyn InstallSimulator> {
        Some(self)
    }
}

/// zypper's `--dry-run` needs root, so the RPM database answers (D33).
impl InstallSimulator for Zypper {
    fn simulate(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
        rpm_install_simulation(host, file)
    }
}

/// libzypp's lock, held by zypper, YaST and PackageKit for their whole run, then the RPM database's.
impl PackageLock for Zypper {
    fn holder(&self, host: &Host) -> Option<LockHolder> {
        let [rpm, rpm_old] = RPM_LOCKS;
        lock::holder(host, &[LockFile::Pid("/run/zypp.pid"), rpm, rpm_old])
    }
}

/// The tool's own command empties what it downloaded and can download again (D69).
impl housekeeper_core::PackageCache for Zypper {
    fn cache_folders(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/var/cache/zypp")]
    }

    fn clean_command(&self) -> Vec<String> {
        command_for(&["zypper", "--non-interactive", "clean", "--all"], &[])
    }
}

impl PackageRemoval for Zypper {
    fn tool(&self) -> &'static str {
        "zypper"
    }

    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        rpm_installed(host, package)
    }

    /// Without remote repositories: removing needs only what is installed, and zypper would otherwise refresh them
    /// first, failing when a mirror is down.
    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["zypper", "--non-interactive", "--no-remote", "remove"], packages)
    }
}

impl Remover for Zypper {
    /// By its full name-edition-arch (`bash-5.3.20-11.1.x86_64`), which zypper accepts, so one of several installed
    /// kernels goes and not all of them.
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(removal(self, &package.id))
    }

    fn simulator(&self) -> Option<&dyn Simulator> {
        Some(self)
    }
}

/// zypper removes what needs a package along with it; its `--dry-run` needs root, so the RPM database answers.
impl Simulator for Zypper {
    fn simulate(&self, host: &Host, package: &Package) -> Result<Simulation, SourceError> {
        rpm_simulation(host, package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};
    use housekeeper_core::{Action, Scope, SourceId};

    use crate::files::set_mtime;

    /// `zypper --non-interactive --xmlout list-updates` as an ordinary user on Tumbleweed, cut to two updates, with a
    /// warning of the kind zypper gives when a repository is out of date (that line written for the test).
    const LIST_UPDATES: &str = r#"<?xml version='1.0'?>
<stream>
<message type="info">Loading repository data...</message>
<message type="warning">Repository &apos;repo-update&apos; is out-of-date. You can run &apos;zypper refresh&apos; as root to update it.</message>
<message type="info">Reading installed packages...</message>
<update-status version="0.6">
<update-list>
<update kind="package" name="glibc" edition="2.44-5.1" arch="x86_64" edition-old="2.44-4.1"><summary>Standard Shared Libraries (from the GNU C Library)</summary><description>The GNU C Library provides the most important standard libraries used
by nearly all programs.</description><license/><source url="http://download.opensuse.org/tumbleweed/repo/oss/" alias="repo-oss"/></update><update kind="package" name="login_defs" edition="4.20.4-2.1" arch="noarch" edition-old="4.20.3-1.1"><summary>Login and password configuration</summary><description>The login.defs file.</description><license/><source url="http://download.opensuse.org/update/tumbleweed/" alias="repo-update"/></update></update-list>
</update-status>
</stream>
"#;

    fn rpm(name: &str, version: &str, arch: &str) -> Package {
        let mut package = Package::new(
            SourceId::new("rpm"),
            format!("{name}-{version}.{arch}"),
            name,
            Scope::System,
        );
        package.version = Some(version.into());
        package
    }

    #[test]
    fn lists_each_update_with_its_repository_and_how_old_the_repository_data_is() {
        let fixture = Fixture::new();
        let probe = fixture.host(FakeRunner::new());
        for (repository, refreshed) in [("repo-oss", 1_796_218_807), ("repo-update", 1_796_218_787)] {
            let folder = format!("{RAW_CACHE}/{repository}");
            fixture.dir(&folder);
            set_mtime(&probe, &folder, refreshed);
        }
        let runner = FakeRunner::new().respond("zypper --non-interactive --xmlout list-updates", LIST_UPDATES);
        let installed = [
            rpm("glibc", "2.44-4.1", "x86_64"),
            rpm("login_defs", "4.20.3-1.1", "noarch"),
        ];
        let checked = Updater::check(&Zypper, &fixture.host(runner), &installed).unwrap();

        let found: Vec<(&str, &str, Option<&str>)> = checked
            .updates
            .iter()
            .map(|update| (update.id.as_str(), update.version.as_str(), update.origin.as_deref()))
            .collect();
        assert_eq!(
            found,
            [
                ("glibc-2.44-4.1.x86_64", "2.44-5.1", Some("repo-oss")),
                ("login_defs-4.20.3-1.1.noarch", "4.20.4-2.1", Some("repo-update")),
            ]
        );
        assert_eq!(
            checked.data_from,
            Some(1_796_218_787),
            "the repository refreshed longest ago"
        );
        assert_eq!(
            checked.warnings,
            ["Repository 'repo-update' is out-of-date. You can run 'zypper refresh' as root to update it."]
        );
    }

    #[test]
    fn tumbleweed_is_updated_as_a_whole_and_leap_by_name() {
        let fixture = Fixture::new();
        let update = Update::of(&rpm("glibc", "2.44-4.1", "x86_64"), "2.44-5.1");
        fixture.file(
            "/etc/os-release",
            "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\n",
        );
        let tumbleweed = Updater::plan(
            &Zypper,
            &fixture.host(FakeRunner::new()),
            &[],
            std::slice::from_ref(&update),
        )
        .unwrap();
        assert_eq!(
            tumbleweed.steps,
            [Step::upgrade_system(
                "zypper",
                ["zypper", "--non-interactive", "dist-upgrade"]
                    .map(String::from)
                    .to_vec()
            )]
        );
        assert_eq!(tumbleweed.cautions.len(), 2);

        fixture.file("/etc/os-release", "NAME=\"openSUSE Leap\"\nID=\"opensuse-leap\"\n");
        let leap = Updater::plan(&Zypper, &fixture.host(FakeRunner::new()), &[], &[update]).unwrap();
        let Action::UpgradePackages { packages, argv, .. } = &leap.steps[0].action else {
            panic!("{:?}", leap.steps);
        };
        assert_eq!(
            (packages[0].package.as_str(), packages[0].version.as_str()),
            ("glibc.x86_64", "2.44-5.1")
        );
        assert_eq!(argv.join(" "), "zypper --non-interactive update glibc.x86_64");
        assert!(leap.simulation.is_none());

        // The root helper builds the same commands, and refuses the other kind of update.
        let host = fixture.host(FakeRunner::new());
        let packages = [rpm_upgrade_to(&Update::of(
            &rpm("glibc", "2.44-4.1", "x86_64"),
            "2.44-5.1",
        ))];
        assert_eq!(
            PackageUpgrade::upgrade_command(&Zypper, &host, &packages).as_ref(),
            Some(argv)
        );
        assert_eq!(PackageUpgrade::system_command(&Zypper, &host), None);
    }

    /// `zypper --non-interactive --xmlout update --dry-run glibc.x86_64` as root on Tumbleweed, with the descriptions
    /// and the prompt after the summary cut, and a `to-remove` group written for the test.
    const DRY_RUN: &str = r#"<?xml version='1.0'?>
<stream>
<message type="info">Resolving package dependencies...</message>
<install-summary download-size="2336617" space-usage-diff="55" packages-to-change="2" need-restart="0" need-reboot="0">
<to-upgrade>
<solvable type="package" name="glibc" edition="2.44-5.1" arch="x86_64" repository="repo-oss" edition-old="2.44-4.1" arch-old="x86_64" summary="Standard Shared Libraries (from the GNU C Library)">
<description>The GNU C Library provides the most important standard libraries.</description></solvable>
</to-upgrade>
<to-install>
<solvable type="package" name="patterns-glibc-hwcaps-x86_64_v3" edition="20230201-3.7" arch="x86_64" repository="repo-oss" summary="Install x86-64-v3 optimized libraries">
<description>This package triggers the installation of x86-64-v3 optimized glibc HWCAPS overlay libraries.</description></solvable>
<solvable type="pattern" name="x86_64_v3" edition="20230201-3.7" arch="x86_64" repository="repo-oss" summary="Install x86-64-v3 optimized libraries">
<description>This package triggers the installation of x86-64-v3 optimized glibc HWCAPS overlay libraries.</description></solvable>
</to-install>
<to-remove>
<solvable type="package" name="glibc-extra" edition="2.44-4.1" arch="x86_64" repository="@System"/>
</to-remove>
</install-summary>
</stream>
"#;

    #[test]
    fn the_root_helper_reads_what_zyppers_dry_run_would_upgrade_install_and_remove() {
        let simulation = install_summary(DRY_RUN, "`zypper update --dry-run`");
        let shown = |changes: &[VersionChange]| changes.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(shown(&simulation.upgrades), ["glibc 2.44-4.1 → 2.44-5.1"]);
        assert_eq!(
            shown(&simulation.installs),
            ["patterns-glibc-hwcaps-x86_64_v3 20230201-3.7"],
            "packages only, not patterns"
        );
        assert_eq!(simulation.removes, ["glibc-extra-2.44-4.1.x86_64"]);
    }

    #[test]
    fn zypper_locks_are_holds_and_a_lock_by_pattern_is_left_to_the_user() {
        let fixture = Fixture::new();
        // `zypper addlock curl` and `zypper addlock 'libz*'` on Tumbleweed, and a lock of a pattern (not a package).
        fixture.file(
            "/etc/zypp/locks",
            "\ntype: package\nmatch_type: glob\ncase_sensitive: on\nsolvable_name: curl\n\n\n\
             type: package\nmatch_type: glob\ncase_sensitive: on\nsolvable_name: libz*\n\n\
             type: pattern\nsolvable_name: devel_basis\n",
        );
        let installed = [
            rpm("curl", "8.23.0-3.1", "x86_64"),
            rpm("libzstd1", "1.5.7-1.1", "x86_64"),
            rpm("devel_basis", "1-1", "noarch"),
        ];
        let host = fixture.host(FakeRunner::new());
        let held: Vec<String> = Holds::held(&Zypper, &host, &installed)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(held, [installed[0].id.clone(), installed[1].id.clone()]);

        let release = Holds::plan(&Zypper, &host, &installed[0], false).unwrap();
        let Action::HoldPackage { argv, .. } = &release.steps[0].action else {
            panic!("{release:?}");
        };
        assert_eq!(argv.join(" "), "zypper --non-interactive removelock curl");
        let by_pattern = Holds::plan(&Zypper, &host, &installed[1], false).unwrap();
        assert!(by_pattern.blockers[0].contains("libz*"), "{by_pattern:?}");
    }

    #[test]
    fn notes_come_from_the_appstream_data_zypper_downloaded_with_each_repository() {
        let catalog = "<components><component><id>org.example.Tagger</id><pkgname>tagger</pkgname><releases>\
            <release timestamp=\"1786924800\" version=\"1.0.3\"><description><p>Fixed loading files</p>\
            </description></release><release version=\"1.0.2\"/></releases></component></components>";
        let fixture = Fixture::new();
        fixture.file("/var/cache/zypp/raw/repo-oss/repodata/1c22-appdata.xml.gz", "");
        fixture.file("/var/cache/zypp/raw/repo-oss/repodata/5c1b-appdata-icons.tar.gz", "");
        fixture.file("/var/cache/zypp/raw/repo-oss/repodata/76b6-primary.xml.zst", "");
        let appdata = fixture
            .host(FakeRunner::new())
            .real_path("/var/cache/zypp/raw/repo-oss/repodata/1c22-appdata.xml.gz");
        let host = fixture.host(FakeRunner::new().respond(&format!("gzip -dc {}", appdata.display()), catalog));
        let mut tagger = Package::new(SourceId::new("rpm"), "tagger", "tagger", Scope::System);
        tagger.version = Some("1.0.2-1.3".into());
        let notes = Zypper
            .notes(&host, &tagger, &Update::of(&tagger, "1.0.3-1.1"))
            .unwrap()
            .unwrap();
        assert_eq!(notes.text, "1.0.3 (2026-08-17)\nFixed loading files");
    }
}
