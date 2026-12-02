//! dnf, which changes the RPM database on Fedora, RHEL and their rebuilds.

use std::collections::HashSet;
use std::path::Path;

use housekeeper_core::history::unix_now;
use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, Host, InstallFile, InstallPlan, InstallSimulation, InstallSimulator,
    LockHolder, Package, PackageInstall, PackageLock, PackageRemoval, RemovalPlan, Remover, Simulation, Simulator,
    SourceError, Update, Updater,
};

use super::{
    RPM_LOCKS, command_for, install_command_for, installation, installed_rpm, removal, rpm_install_simulation,
    rpm_installed, rpm_simulation, without_epoch,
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
                        reason(&refresh)
                    ));
                    listing
                }
                Err(_) => return Err(refresh),
            },
        };
        let security = security_fixes(host).unwrap_or_else(|error| {
            checked
                .warnings
                .push(format!("could not read dnf's security advisories: {}", reason(&error)));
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

/// What dnf said when it failed, without its long command line.
fn reason(error: &SourceError) -> String {
    match error {
        SourceError::CommandFailed { stderr, .. } if !stderr.is_empty() => stderr.clone(),
        other => other.to_string(),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};
    use housekeeper_core::{Output, Scope, SourceId};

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
}
