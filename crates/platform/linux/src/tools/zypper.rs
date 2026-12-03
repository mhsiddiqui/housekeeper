//! zypper, which changes the RPM database on openSUSE and SUSE Linux Enterprise.

use std::path::Path;

use housekeeper_core::text::key_values;
use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, Host, InstallFile, InstallPlan, InstallSimulation, InstallSimulator,
    LockHolder, Package, PackageInstall, PackageLock, PackageRemoval, RemovalPlan, Remover, Simulation, Simulator,
    SourceError, Step, Update, UpdatePlan, Updater,
};

use super::{
    RPM_LOCKS, command_for, install_command_for, installation, installed_rpm, removal, rpm_install_simulation,
    rpm_installed, rpm_signed, rpm_simulation, rpm_upgrade_to,
};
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
                       changing anything and stops if it would remove a package";
        if rolling(host)? {
            let argv = command_for(&["zypper", "--non-interactive", "dist-upgrade"], &[]);
            return Ok(UpdatePlan::new(updates, vec![Step::upgrade_system("zypper", argv)])
                .caution(
                    "openSUSE Tumbleweed is updated only as a whole (`zypper dist-upgrade`): every package with a \
                     newer version is updated, not only the ones chosen",
                )
                .caution(as_root));
        }
        let packages: Vec<_> = updates.iter().map(rpm_upgrade_to).collect();
        let names: Vec<String> = packages.iter().map(|to| to.package.clone()).collect();
        let argv = command_for(&["zypper", "--non-interactive", "update"], &names);
        Ok(UpdatePlan::new(updates, vec![Step::upgrade_packages("zypper", packages, argv)]).caution(as_root))
    }

    fn in_update_all(&self) -> bool {
        true
    }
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
    }
}
