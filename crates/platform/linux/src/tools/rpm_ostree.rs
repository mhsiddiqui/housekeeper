//! rpm-ostree, which layers packages on the image of Fedora Silverblue, Kinoite, Bazzite and the other Fedora Atomic
//! systems (decision D3).

use std::path::Path;

use housekeeper_core::{
    Checked, Cmd, FileInstaller, Host, InstallFile, InstallPlan, InstallReason, InstallSimulation, InstallSimulator,
    Package, PackageInstall, PackageRemoval, PackageUpgrade, RemovalPlan, Remover, SourceError, Step, Tier, Update,
    UpdatePlan, Updater, UpgradeTo,
};
use serde::Deserialize;

use super::{
    command_for, install_command_for, installation, installed_rpm, removal, rpm_install_simulation, rpm_installed,
};
use crate::provider::{LinuxTool, PackageTool, Serves, register_package_tool};

pub struct RpmOstree;

impl LinuxTool for RpmOstree {
    const SERVES: Serves = Serves {
        families: &["fedora"],
        image_based: true,
    };

    fn create() -> Self {
        Self
    }
}
register_package_tool!(RpmOstree);

impl PackageTool for RpmOstree {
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

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }

    fn package_upgrade(&self) -> Option<&dyn PackageUpgrade> {
        Some(self)
    }
}

/// rpm-ostree's daemon keeps what its last look for a new image found (`rpm-ostree upgrade --check`, or its automatic
/// update policy) as `cached-update` in `rpm-ostree status --json`. It is read, never refreshed: looking needs root
/// (D57). The format follows rpm-ostree's source: `rpm-diff.upgraded` holds `[kind, name, [evr, arch], [evr, arch]]`.
impl Updater for RpmOstree {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let json = host.run_ok(&Cmd::new("rpm-ostree").args(["status", "--json"]))?;
        let status: Status =
            serde_json::from_str(&json).map_err(|e| SourceError::parse("rpm-ostree status", e.to_string()))?;
        let Some(update) = status.cached_update else {
            return Ok(Checked {
                warnings: vec![
                    "rpm-ostree has not looked for a new image; it does when `rpm-ostree upgrade --check` runs as \
                     root, or by its automatic update policy"
                        .to_string(),
                ],
                ..Checked::default()
            });
        };
        let origin = update.version.map(|version| format!("image {version}"));
        let updates = update
            .rpm_diff
            .upgraded
            .iter()
            .filter_map(|(_, name, _, (evr, arch))| {
                let package = installed_rpm(installed, name, arch)?;
                Some(Update::of(package, evr.as_str()).origin(origin.clone().unwrap_or_default()))
            })
            .collect();
        Ok(Checked {
            updates,
            ..Checked::default()
        })
    }

    /// A new deployment of the whole image with the packages layered on it (`rpm-ostree upgrade`), used after a
    /// restart (D3, D58).
    fn plan(&self, _: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let argv = command_for(UPGRADE, &[]);
        Ok(UpdatePlan::new(updates, vec![Step::upgrade_system("rpm-ostree", argv)])
            .needs_restart()
            .caution(
                "the whole system image is updated, with the packages layered on it, not only the ones chosen; the \
                 running system stays as it is until the restart, and the image before it can still be started",
            ))
    }

    fn in_update_all(&self) -> bool {
        true
    }
}

/// A new deployment of the image and its layered packages.
const UPGRADE: &[&str] = &["rpm-ostree", "upgrade"];

/// `rpm-ostree upgrade` makes the new deployment; rpm-ostree fetches what it needs itself, and the running system is
/// left as it is (D59).
impl PackageUpgrade for RpmOstree {
    fn upgrade_command(&self, _: &Host, _: &[UpgradeTo]) -> Option<Vec<String>> {
        None
    }

    fn system_command(&self, _: &Host) -> Option<Vec<String>> {
        Some(command_for(UPGRADE, &[]))
    }
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "cached-update")]
    cached_update: Option<CachedUpdate>,
}

#[derive(Deserialize)]
struct CachedUpdate {
    version: Option<String>,
    #[serde(rename = "rpm-diff", default)]
    rpm_diff: RpmDiff,
}

/// One package an image update changes: `[kind, name, [evr, arch] before, [evr, arch] after]`.
type Changed = (u32, String, (String, String), (String, String));

#[derive(Deserialize, Default)]
struct RpmDiff {
    #[serde(default)]
    upgraded: Vec<Changed>,
}

impl PackageRemoval for RpmOstree {
    fn tool(&self) -> &'static str {
        "rpm-ostree"
    }

    /// The booted deployment's RPM database lists it (a layered package is in it, by name).
    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        rpm_installed(host, package)
    }

    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["rpm-ostree", "uninstall"], packages)
    }
}

impl Remover for RpmOstree {
    /// Only what the user layered (the rpm source marks it `Explicit`) is uninstalled, by the name it was layered
    /// with; the change applies to the next boot. The image's own packages can only be hidden (`override remove`),
    /// which is not removing what the user installed.
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(match package.reason {
            InstallReason::Explicit => removal(self, &package.name).needs_restart(),
            InstallReason::System => RemovalPlan::new(Tier::PackageManager, Vec::new())
                .blocked("part of the system image; rpm-ostree only uninstalls packages layered on it"),
            InstallReason::Dependency | InstallReason::Unknown => RemovalPlan::new(Tier::PackageManager, Vec::new())
                .blocked("rpm-ostree did not say whether it was layered on the system image"),
        })
    }
}

/// Layered on the image with `rpm-ostree install`, which imports the file then, so the copy the helper installs may go
/// before the restart.
impl PackageInstall for RpmOstree {
    fn formats(&self) -> &'static [&'static str] {
        &["rpm"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        Ok(install_command_for(&["rpm-ostree", "install"], host, file))
    }
}

impl FileInstaller for RpmOstree {
    /// Effective after a restart. The product's advice for image-based systems is a Flatpak for apps (D3).
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        Ok(installation(self, host, file)?
            .needs_restart()
            .caution("layered packages slow down every system update; for an app, a Flatpak is the usual choice here"))
    }

    fn simulator(&self) -> Option<&dyn InstallSimulator> {
        Some(self)
    }
}

/// rpm-ostree resolves against the image's RPM database, which `rpm -U --test` reads without root.
impl InstallSimulator for RpmOstree {
    fn simulate(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
        rpm_install_simulation(host, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};
    use housekeeper_core::{Action, Actor, Scope, SourceId};

    fn package(name: &str, reason: InstallReason) -> Package {
        let mut package = Package::new(
            SourceId::new("rpm"),
            format!("{name}-1.0-1.fc41.x86_64"),
            name,
            Scope::System,
        );
        package.reason = reason;
        package
    }

    #[test]
    fn layered_packages_are_uninstalled_by_name_after_a_restart_and_image_packages_are_blocked() {
        let host = Fixture::new().host(FakeRunner::new());
        let layered = Remover::plan(&RpmOstree, &host, &package("htop", InstallReason::Explicit)).unwrap();
        assert!(layered.restart && layered.blockers.is_empty());
        assert_eq!(layered.steps.len(), 1);
        assert_eq!(layered.steps[0].by, Actor::Helper);
        assert_eq!(
            layered.steps[0].action,
            Action::RemovePackages {
                tool: "rpm-ostree".into(),
                packages: vec!["htop".into()],
                argv: vec!["rpm-ostree".into(), "uninstall".into(), "htop".into()],
            }
        );

        for reason in [InstallReason::System, InstallReason::Unknown] {
            let image = Remover::plan(&RpmOstree, &host, &package("glibc", reason)).unwrap();
            assert!(image.steps.is_empty(), "{reason:?}");
            assert_eq!(image.blockers.len(), 1, "{reason:?}");
        }
    }

    #[test]
    fn the_daemons_last_look_for_a_new_image_names_the_packages_it_upgrades() {
        // Shaped after rpm-ostree's source (a GVariant `a(us(ss)(ss))` serialized by json-glib), not a captured run.
        let status = r#"{
            "deployments": [],
            "transaction": null,
            "cached-update": {
                "osname": "fedora",
                "version": "43.20261201.0",
                "timestamp": 1796000000,
                "ref-has-new-commit": true,
                "rpm-diff": {
                    "upgraded": [
                        [1, "glib2", ["2.86.0-1.fc43", "x86_64"], ["2.86.1-1.fc43", "x86_64"]],
                        [1, "not-installed", ["1-1.fc43", "noarch"], ["2-1.fc43", "noarch"]]
                    ],
                    "downgraded": [],
                    "removed": [],
                    "added": [[1, "newdep", "1.0-1.fc43", "x86_64"]]
                }
            },
            "update-driver": null
        }"#;
        let host = Fixture::new().host(FakeRunner::new().respond("rpm-ostree status --json", status));
        let mut glib = package("glib2", InstallReason::System);
        glib.version = Some("2.86.0-1.fc43".into());
        let checked = Updater::check(&RpmOstree, &host, &[glib]).unwrap();
        assert_eq!(checked.updates.len(), 1);
        assert_eq!(checked.updates[0].version, "2.86.1-1.fc43");
        assert_eq!(checked.updates[0].installed.as_deref(), Some("2.86.0-1.fc43"));
        assert_eq!(checked.updates[0].origin.as_deref(), Some("image 43.20261201.0"));

        let never_looked = r#"{"deployments": [], "transaction": null, "cached-update": null}"#;
        let host = Fixture::new().host(FakeRunner::new().respond("rpm-ostree status --json", never_looked));
        let checked = Updater::check(&RpmOstree, &host, &[]).unwrap();
        assert!(checked.updates.is_empty());
        assert_eq!(checked.warnings.len(), 1, "says that nothing has looked yet");
    }

    #[test]
    fn the_image_is_updated_as_a_new_deployment_after_a_restart() {
        let host = Fixture::new().host(FakeRunner::new());
        let update = Update::of(&package("glib2", InstallReason::System), "2.86.1-1.fc43");
        let plan = Updater::plan(&RpmOstree, &host, &[], &[update]).unwrap();
        assert!(plan.restart);
        assert_eq!(
            plan.steps,
            [Step::upgrade_system(
                "rpm-ostree",
                vec!["rpm-ostree".into(), "upgrade".into()]
            )]
        );
    }
}
