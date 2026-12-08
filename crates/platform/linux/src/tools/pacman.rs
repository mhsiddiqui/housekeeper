//! pacman, which changes its own database on Arch Linux and its derivatives.

use std::path::{Path, PathBuf};

use housekeeper_core::text::wildcard_match;
use housekeeper_core::{
    CHECK_TIMEOUT, Checked, Cmd, FileInstaller, HoldPlan, Holds, Host, InstallFile, InstallPlan, InstallSimulation,
    InstallSimulator, LockHolder, Package, PackageInstall, PackageLock, PackageRemoval, PackageUpgrade, ReleaseNotes,
    RemovalPlan, Remover, Simulation, Simulator, SourceError, Step, Update, UpdatePlan, UpdateSimulation, Updater,
    UpgradeTo, VersionChange,
};

use super::{check_dir, command_for, install_command_for, installation, removal, removal_of_all, use_copy};
use crate::appstream::{self, upstream_version};
use crate::formats::path_arg;
use crate::lock::{self, LockFile};
use crate::provider::{LinuxTool, PackageTool, Serves, register_package_tool};

pub struct Pacman;

impl LinuxTool for Pacman {
    const SERVES: Serves = Serves {
        families: &["arch"],
        image_based: false,
    };

    fn create() -> Self {
        Self
    }
}
register_package_tool!(Pacman);

impl PackageTool for Pacman {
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
}

/// `pacman --sync --sysupgrade`, after the root helper refreshed the sync databases: together, `pacman -Syu`.
const SYSTEM_UPGRADE: &[&str] = &["pacman", "--sync", "--sysupgrade", "--noconfirm"];

/// pacman's databases: `local` (what is installed) and `sync` (the repositories), whose folder `pacman -Sy` touches
/// each time it refreshes them.
const DB_PATH: &str = "/var/lib/pacman";
const SYSTEM_SYNC: &str = "/var/lib/pacman/sync";

/// pacman syncs its own copy of the sync databases into Housekeeper's cache with `fakeroot`, as `checkupdates` does,
/// and lists what is newer there (D57). Refreshing the system's alone (`pacman -Sy`) would set up a partial upgrade.
impl Updater for Pacman {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let dir = check_dir(host, "pacman");
        let db = dir.join("db");
        let db_arg = host.real_path(&db).to_string_lossy().into_owned();
        let fetch = sync(host, &db, &db_arg);
        let mut checked = Checked::default();
        let mut query = Cmd::new("pacman").args(["--query", "--upgrades"]);
        if use_copy(host, &dir, fetch, SYSTEM_SYNC, &mut checked)? {
            query = query.args(["--dbpath", db_arg.as_str()]);
        }
        let output = host.run(&query)?;
        // pacman exits 1 when nothing is newer.
        if !output.success() && !(output.code == Some(1) && output.stdout.trim().is_empty()) {
            return Err(SourceError::CommandFailed {
                command: query.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            });
        }
        // `name installed -> new`, and ` [ignored]` after a package pacman.conf holds back.
        checked.updates = output
            .stdout
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let (name, _, arrow, version) = (words.next()?, words.next()?, words.next()?, words.next()?);
                let package = installed.iter().find(|package| package.id == name)?;
                (arrow == "->").then(|| Update::of(package, version))
            })
            .collect();
        Ok(checked)
    }

    /// The whole system, whichever packages were chosen: Arch supports no partial upgrades (D58). Simulated as the
    /// user.
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let argv = command_for(SYSTEM_UPGRADE, &[]);
        Ok(UpdatePlan::new(updates, vec![Step::upgrade_system("pacman", argv)])
            .caution(
                "Arch is updated only as a whole: every package with a newer version is updated, not only the ones \
                 chosen, because updating some alone is a partial upgrade, which Arch does not support",
            )
            .simulated(simulate_upgrade(host, installed, true)))
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }

    /// The release notes in Arch's AppStream catalog (`/usr/share/swcatalog/xml`, from `archlinux-appstream-data`)
    /// of the app the package ships (D61). Packages that ship no app, and systems without the catalog, have none.
    fn notes(&self, host: &Host, package: &Package, update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        let catalogs = appstream::catalogs_in(host, Path::new(CATALOGS))?;
        let installed = package.version.as_deref().map(upstream_version);
        let available = upstream_version(&update.version);
        Ok(
            appstream::catalog_notes(host, &catalogs, &package.name, installed, available)?.map(|text| ReleaseNotes {
                from: "Arch's AppStream catalog".to_string(),
                text,
            }),
        )
    }
}

/// Where `archlinux-appstream-data` puts the catalogs of Arch's repositories.
const CATALOGS: &str = "/usr/share/swcatalog/xml";

/// pacman's configuration, whose `IgnorePkg` lines name the packages `pacman -Syu` leaves alone.
const PACMAN_CONF: &str = "/etc/pacman.conf";

/// pacman's holds are the `IgnorePkg` patterns in `pacman.conf`: shown, never changed, because the file is not
/// Housekeeper's to edit (D42) and holding one package back on Arch is a partial upgrade (D60).
impl Holds for Pacman {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let conf = host.read_optional(PACMAN_CONF)?.unwrap_or_default();
        let patterns = ignored(&conf);
        Ok(installed
            .iter()
            .filter(|package| patterns.iter().any(|pattern| wildcard_match(pattern, &package.name)))
            .map(|package| (package.id.clone(), format!("IgnorePkg in {PACMAN_CONF}")))
            .collect())
    }

    fn plan(&self, _: &Host, _: &Package, _: bool) -> Result<HoldPlan, SourceError> {
        Ok(HoldPlan::blocked(format!(
            "pacman keeps its holds in IgnorePkg in {PACMAN_CONF}, which Housekeeper does not change; edit it \
             yourself, knowing that holding one package back on Arch is a partial upgrade"
        )))
    }
}

/// The `IgnorePkg` patterns of `[options]` in `pacman.conf`, which may be given on several lines.
fn ignored(conf: &str) -> Vec<String> {
    let mut section = "";
    let mut patterns = Vec::new();
    for line in conf.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = name;
        } else if let Some((key, value)) = line.split_once('=') {
            if section == "options" && key.trim() == "IgnorePkg" {
                patterns.extend(value.split_whitespace().map(str::to_string));
            }
        }
    }
    patterns
}

/// The root helper refreshes the system's sync databases (`pacman -Sy`), asks pacman what the whole update takes, and
/// runs it (`pacman -Su`), which together are the `pacman -Syu` Arch asks for (D58, D59).
impl PackageUpgrade for Pacman {
    fn refresh(&self) -> Option<Vec<String>> {
        Some(command_for(&["pacman", "--sync", "--refresh"], &[]))
    }

    fn simulate(&self, host: &Host, packages: Option<&[UpgradeTo]>) -> Option<Result<UpdateSimulation, SourceError>> {
        packages.is_none().then(|| simulate_upgrade(host, &[], false))
    }

    fn upgrade_command(&self, _: &Host, _: &[UpgradeTo]) -> Option<Vec<String>> {
        None
    }

    fn system_command(&self, _: &Host) -> Option<Vec<String>> {
        Some(command_for(SYSTEM_UPGRADE, &[]))
    }
}

/// `pacman --sync --sysupgrade --print`: every package the update would install, in pacman's order, those of
/// `installed` as upgrades. With `own_copy`, against the copy of the sync databases the check compared against (the
/// system's when it has never fetched one); otherwise against the system's, as the root helper asks.
fn simulate_upgrade(host: &Host, installed: &[Package], own_copy: bool) -> Result<UpdateSimulation, SourceError> {
    let dir = check_dir(host, "pacman");
    let mut cmd = Cmd::new("pacman").args(["--sync", "--sysupgrade", "--print", "--print-format", "%n %v"]);
    if own_copy && host.exists(dir.join("fetched")) {
        cmd = cmd.args(["--dbpath".to_string(), path_arg(host, &dir.join("db"))]);
    }
    let output = host.run(&cmd)?;
    let by = "`pacman --sync --sysupgrade --print`".to_string();
    if !output.success() {
        // A refusal names its reasons on `:: ` lines (`:: unable to satisfy dependency …`, `:: a and b are in
        // conflict`); an error alone (`could not find database`) means pacman could not be asked.
        let said = || output.stdout.lines().chain(output.stderr.lines());
        if output.code == Some(1) && said().any(|line| line.starts_with(":: ")) {
            return Ok(UpdateSimulation {
                by,
                refused: said()
                    .filter_map(|line| line.strip_prefix(":: ").or_else(|| line.strip_prefix("error: ")))
                    .map(str::to_string)
                    .collect(),
                ..UpdateSimulation::default()
            });
        }
        return Err(SourceError::CommandFailed {
            command: cmd.to_string(),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        });
    }
    let mut simulation = UpdateSimulation {
        by,
        ..UpdateSimulation::default()
    };
    for (name, version) in output.stdout.lines().filter_map(|line| line.trim().split_once(' ')) {
        match installed.iter().find(|package| package.id == name) {
            Some(package) => simulation
                .upgrades
                .push(VersionChange::new(name, package.version.clone(), version)),
            None => simulation.installs.push(VersionChange::new(name, None, version)),
        }
    }
    Ok(simulation)
}

/// Refreshes the copy of the sync databases at `db` (logical; `db_arg` is its real path), which sees what is installed
/// through a link to the system's `local` database. pacman refreshes only as root, so `fakeroot` pretends it is.
fn sync(host: &Host, db: &Path, db_arg: &str) -> Result<(), String> {
    if !host.has_program("fakeroot") {
        return Err("fakeroot is not installed".to_string());
    }
    let local = db.join("local");
    if host.symlink_metadata(&local).is_none() {
        host.symlink(Path::new(DB_PATH).join("local"), &local)
            .map_err(|e| e.to_string())?;
    }
    let cmd = Cmd::new("fakeroot")
        .args(["--", "pacman", "--sync", "--refresh", "--dbpath", db_arg])
        .args(["--logfile", "/dev/null"])
        .timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd).map_err(|e| e.to_string())?;
    if output.success() {
        return Ok(());
    }
    Err(output
        .stderr
        .lines()
        .find_map(|line| line.strip_prefix("error: "))
        .map_or_else(|| format!("`{cmd}` failed"), str::to_string))
}

/// pacman's `db.lck`, which exists while pacman (or an AUR helper running it) changes packages, and which a pacman
/// that crashed leaves behind; then nothing frees it but removing the file, so the queue's wait runs out.
impl PackageLock for Pacman {
    fn holder(&self, host: &Host) -> Option<LockHolder> {
        lock::holder(host, &[LockFile::Exists("/var/lib/pacman/db.lck")])
    }
}

/// The tool's own command empties what it downloaded and can download again (D69).
impl housekeeper_core::PackageCache for Pacman {
    fn cache_folders(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/var/cache/pacman/pkg")]
    }

    fn clean_command(&self) -> Vec<String> {
        command_for(&["pacman", "--sync", "--clean", "--noconfirm"], &[])
    }

    /// `--clean` keeps the packages that are installed.
    fn keeps(&self) -> Option<&'static str> {
        Some("the packages that are installed")
    }
}

impl PackageRemoval for Pacman {
    fn tool(&self) -> &'static str {
        "pacman"
    }

    /// `pacman --query` exits 0 only when its local database has the package by that name.
    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        Ok(host.run(&Cmd::new("pacman").args(["--query", package]))?.success())
    }

    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["pacman", "--remove", "--noconfirm"], packages)
    }
}

impl Remover for Pacman {
    /// Packages from the AUR are removed the same way: pacman installed them, whichever helper built them.
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(removal(self, &package.id))
    }

    fn simulator(&self) -> Option<&dyn Simulator> {
        Some(self)
    }
}

/// `pacman --remove --print`, which needs no root. pacman removes only what it is given and refuses when another
/// package needs it, naming each one.
impl Simulator for Pacman {
    fn simulate(&self, host: &Host, package: &Package) -> Result<Simulation, SourceError> {
        simulate_remove(host, &[package.id.as_str()])
    }
}

/// `pacman --remove --print` for `ids` together.
fn simulate_remove(host: &Host, ids: &[&str]) -> Result<Simulation, SourceError> {
    let cmd = Cmd::new("pacman")
        .args(["--remove", "--print", "--print-format", "%n"])
        .args(ids.iter().copied());
    let output = host.run(&cmd)?;
    let by = "`pacman --remove --print`".to_string();
    if output.code == Some(0) {
        let removes = output
            .stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        return Ok(Simulation {
            by,
            removes,
            refused: Vec::new(),
        });
    }
    // `:: removing gzip breaks dependency 'gzip' required by base`, one line per package that needs it.
    let refused: Vec<String> = output
        .stdout
        .lines()
        .chain(output.stderr.lines())
        .filter_map(|line| line.strip_prefix(":: "))
        .map(str::to_string)
        .collect();
    if output.code == Some(1) && !refused.is_empty() {
        return Ok(Simulation {
            by,
            removes: Vec::new(),
            refused,
        });
    }
    Err(SourceError::CommandFailed {
        command: cmd.to_string(),
        code: output.code,
        stderr: output.stderr.trim().to_string(),
    })
}

/// pacman's unrequired dependencies: packages installed as dependencies that no package requires, and no package
/// lists as an optional dependency either (`pacman --query --deps --unrequired`, which exits 1 when there are none).
/// They are removed by name, as one package is, and pacman's own `--print` shows what that takes.
impl housekeeper_core::OrphanFinder for Pacman {
    fn orphans(&self, host: &Host, installed: &[Package]) -> Result<housekeeper_core::OrphansFound, SourceError> {
        let cmd = Cmd::new("pacman").args(["--query", "--deps", "--unrequired", "--quiet"]);
        let output = host.run(&cmd)?;
        if output.code != Some(0) && !(output.code == Some(1) && output.stdout.trim().is_empty()) {
            return Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            });
        }
        Ok(housekeeper_core::OrphansFound {
            by: "`pacman --query --deps --unrequired`".to_string(),
            ids: output
                .stdout
                .lines()
                .map(str::trim)
                .filter(|name| installed.iter().any(|package| package.id == *name))
                .map(str::to_string)
                .collect(),
        })
    }

    fn plan(&self, host: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let mut plan = removal_of_all(self, packages);
        let ids: Vec<&str> = packages.iter().map(|package| package.id.as_str()).collect();
        plan.simulation = Some(simulate_remove(host, &ids)?);
        Ok(plan)
    }
}

/// `pacman --upgrade` with the file's path, which installs what it depends on from the sync repositories too.
impl PackageInstall for Pacman {
    fn formats(&self) -> &'static [&'static str] {
        &["pacman"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        Ok(install_command_for(&["pacman", "--upgrade", "--noconfirm"], host, file))
    }
}

impl FileInstaller for Pacman {
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        installation(self, host, file)
    }

    fn simulator(&self) -> Option<&dyn InstallSimulator> {
        Some(self)
    }
}

/// `pacman --upgrade --print`, which needs no root: every package it would install, those from the repositories
/// first and the file's last.
impl InstallSimulator for Pacman {
    fn simulate(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
        let cmd = Cmd::new("pacman")
            .args(["--upgrade", "--print", "--print-format", "%n %v"])
            .arg(path_arg(host, file.path));
        let output = host.run(&cmd)?;
        let by = "`pacman --upgrade --print`".to_string();
        if output.code == Some(0) {
            let installs = output
                .stdout
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            return Ok(InstallSimulation {
                by,
                installs,
                ..InstallSimulation::default()
            });
        }
        // `:: package … does not have a valid architecture`, then `error: failed to prepare transaction (…)`.
        let refused: Vec<String> = output
            .stdout
            .lines()
            .chain(output.stderr.lines())
            .filter_map(|line| line.strip_prefix(":: ").or_else(|| line.strip_prefix("error: ")))
            .map(str::to_string)
            .collect();
        if output.code == Some(1) && !refused.is_empty() {
            return Ok(InstallSimulation {
                by,
                refused,
                ..InstallSimulation::default()
            });
        }
        Err(SourceError::CommandFailed {
            command: cmd.to_string(),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};
    use housekeeper_core::{OrphanFinder, Output, Scope, SourceId};

    use crate::files::set_mtime;

    fn package(name: &str) -> Package {
        Package::new(SourceId::new("pacman"), name, name, Scope::System)
    }

    #[test]
    fn unrequired_dependencies_are_the_orphans_and_none_is_not_an_error() {
        let installed = [package("libold"), package("oldtool"), package("bash")];
        let runner = FakeRunner::new().respond(
            "pacman --query --deps --unrequired --quiet",
            "libold\noldtool\nmissing\n",
        );
        let host = Fixture::new().host(runner);
        let found = OrphanFinder::orphans(&Pacman, &host, &installed).unwrap();
        assert_eq!(
            found.ids,
            ["libold", "oldtool"],
            "what the scan does not have is left out"
        );

        // pacman exits 1 and prints nothing when there are none.
        let runner = FakeRunner::new().respond_with(
            "pacman --query --deps --unrequired --quiet",
            Output {
                code: Some(1),
                stdout: String::new(),
                stderr: String::new(),
            },
        );
        let host = Fixture::new().host(runner);
        assert!(
            OrphanFinder::orphans(&Pacman, &host, &installed)
                .unwrap()
                .ids
                .is_empty()
        );
    }

    /// `pacman --query --upgrades`, with a package pacman.conf holds back.
    const UPGRADES: &str = "coreutils 9.12-2 -> 9.12-3\ncryptsetup 2.8.8-1 -> 2.8.9-1 [ignored]\n";

    #[test]
    fn a_copy_of_the_sync_databases_is_refreshed_with_fakeroot_and_compared_against() {
        let fixture = Fixture::new();
        let db = format!("{HOME}/.cache/housekeeper/pacman/db");
        let db_arg = fixture
            .host(FakeRunner::new())
            .real_path(&db)
            .to_string_lossy()
            .into_owned();
        let runner = FakeRunner::new()
            .respond(
                &format!("fakeroot -- pacman --sync --refresh --dbpath {db_arg} --logfile /dev/null"),
                ":: Synchronizing package databases...\n",
            )
            .respond(&format!("pacman --query --upgrades --dbpath {db_arg}"), UPGRADES);
        let host = fixture.host(runner);
        let mut coreutils = package("coreutils");
        coreutils.version = Some("9.12-2".into());
        let checked = Updater::check(&Pacman, &host, &[coreutils, package("cryptsetup")]).unwrap();

        let found: Vec<(&str, Option<&str>, &str)> = checked
            .updates
            .iter()
            .map(|update| (update.id.as_str(), update.installed.as_deref(), update.version.as_str()))
            .collect();
        assert_eq!(
            found,
            [("coreutils", Some("9.12-2"), "9.12-3"), ("cryptsetup", None, "2.8.9-1")]
        );
        assert!(checked.warnings.is_empty());
        assert!(checked.data_from.is_some());
        assert_eq!(
            host.link_target(format!("{db}/local")),
            Some(std::path::PathBuf::from("/var/lib/pacman/local")),
            "the copy sees what is installed"
        );
    }

    #[test]
    fn without_fakeroot_the_systems_databases_are_read_and_nothing_newer_is_no_update() {
        let fixture = Fixture::new();
        fixture.dir(SYSTEM_SYNC);
        set_mtime(&fixture.host(FakeRunner::new()), SYSTEM_SYNC, 1_790_000_000);
        let runner = FakeRunner::new().respond_with(
            "pacman --query --upgrades",
            Output {
                code: Some(1),
                ..Output::default()
            },
        );
        let checked = Updater::check(&Pacman, &fixture.host(runner), &[package("coreutils")]).unwrap();
        assert!(checked.updates.is_empty());
        assert_eq!(checked.data_from, Some(1_790_000_000));
        assert_eq!(
            checked.warnings,
            [
                "could not fetch the repository data (fakeroot is not installed); compared against the system's, \
                 as root last fetched it"
            ]
        );
    }

    #[test]
    fn one_chosen_package_is_planned_as_the_whole_system_with_what_it_brings() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(
            "pacman --sync --sysupgrade --print --print-format %n %v",
            "coreutils 9.12-3\ncryptsetup 2.8.9-1\nnewdep 1.0-1\n",
        );
        let mut coreutils = package("coreutils");
        coreutils.version = Some("9.12-2".into());
        let mut cryptsetup = package("cryptsetup");
        cryptsetup.version = Some("2.8.8-1".into());
        let chosen = [Update::of(&coreutils, "9.12-3")];
        let plan = Updater::plan(&Pacman, &fixture.host(runner), &[coreutils, cryptsetup], &chosen).unwrap();

        assert_eq!(
            plan.steps,
            [Step::upgrade_system(
                "pacman",
                ["pacman", "--sync", "--sysupgrade", "--noconfirm"]
                    .map(String::from)
                    .to_vec()
            )]
        );
        assert_eq!(plan.cautions.len(), 1, "says why everything is updated");
        let simulation = plan.simulation.unwrap();
        let shown = |changes: &[VersionChange]| changes.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            shown(&simulation.upgrades),
            ["coreutils 9.12-2 → 9.12-3", "cryptsetup 2.8.8-1 → 2.8.9-1"]
        );
        assert_eq!(shown(&simulation.installs), ["newdep 1.0-1"]);
    }

    #[test]
    fn a_dependency_pacman_cannot_satisfy_blocks_and_a_missing_database_is_only_a_caution() {
        let print = "pacman --sync --sysupgrade --print --print-format %n %v";
        let refusing = FakeRunner::new().respond_with(
            print,
            Output {
                code: Some(1),
                stdout: String::new(),
                // pacman's layout, written for the test.
                stderr: "error: failed to prepare transaction (could not satisfy dependencies)\n:: unable to satisfy \
                         dependency 'libfoo.so=2-64' required by bar\n"
                    .into(),
            },
        );
        let update = Update::of(&package("bar"), "2-1");
        let refused = Updater::plan(
            &Pacman,
            &Fixture::new().host(refusing),
            &[],
            std::slice::from_ref(&update),
        );
        assert_eq!(
            refused.unwrap().simulation.unwrap().refused,
            [
                "failed to prepare transaction (could not satisfy dependencies)",
                "unable to satisfy dependency 'libfoo.so=2-64' required by bar"
            ]
        );

        // What pacman said in an Arch container when it could not be asked.
        let failing = FakeRunner::new().respond_with(
            print,
            Output {
                code: Some(1),
                stdout: String::new(),
                stderr: "error: failed to prepare transaction (could not find database)\n".into(),
            },
        );
        let plan = Updater::plan(&Pacman, &Fixture::new().host(failing), &[], &[update]).unwrap();
        assert!(plan.simulation.is_none());
        assert!(
            plan.cautions
                .iter()
                .any(|caution| caution.contains("could not find database")),
            "{:?}",
            plan.cautions
        );
    }

    #[test]
    fn a_leaf_goes_alone_and_a_needed_package_is_refused_with_who_needs_it() {
        let runner = FakeRunner::new()
            .respond("pacman --remove --print --print-format %n htop", "htop\n")
            .respond_with(
                "pacman --remove --print --print-format %n gzip",
                Output {
                    code: Some(1),
                    stdout: ":: removing gzip breaks dependency 'gzip' required by base\n\
                             :: removing gzip breaks dependency 'gzip' required by kbd\n"
                        .into(),
                    stderr: "error: failed to prepare transaction (could not satisfy dependencies)\n".into(),
                },
            );
        let host = Fixture::new().host(runner);
        let htop = Simulator::simulate(&Pacman, &host, &package("htop")).unwrap();
        assert_eq!((htop.removes, htop.refused.len()), (vec!["htop".to_string()], 0));
        let gzip = Simulator::simulate(&Pacman, &host, &package("gzip")).unwrap();
        assert!(gzip.removes.is_empty());
        assert_eq!(
            gzip.refused,
            [
                "removing gzip breaks dependency 'gzip' required by base",
                "removing gzip breaks dependency 'gzip' required by kbd"
            ]
        );
    }

    #[test]
    fn installing_a_file_lists_what_comes_from_the_repositories_or_why_pacman_refuses() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new());
        let path = |name: &str| std::path::PathBuf::from(format!("/home/user/Downloads/{name}"));
        let arg = |name: &str| host.real_path(path(name)).to_string_lossy().into_owned();
        let runner = FakeRunner::new()
            .respond(
                &format!(
                    "pacman --upgrade --print --print-format %n %v {}",
                    arg("cowsay.pkg.tar.zst")
                ),
                "db5.3 5.3.28-7\nperl 5.44.0-1\ncowsay 3.8.4-1\n",
            )
            .respond_with(
                &format!(
                    "pacman --upgrade --print --print-format %n %v {}",
                    arg("bar.pkg.tar.zst")
                ),
                Output {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "error: failed to prepare transaction (could not satisfy dependencies)\n\
                             :: unable to satisfy dependency 'libfoo' required by bar\n"
                        .into(),
                },
            );
        let host = fixture.host(runner);
        let file = |path: &std::path::Path| {
            let file = InstallFile {
                path,
                format: "pacman",
                package: None,
                replacing: None,
            };
            InstallSimulator::simulate(&Pacman, &host, &file).unwrap()
        };
        let cowsay = file(&path("cowsay.pkg.tar.zst"));
        assert_eq!(cowsay.installs, ["db5.3 5.3.28-7", "perl 5.44.0-1", "cowsay 3.8.4-1"]);
        assert!(cowsay.refused.is_empty());
        let bar = file(&path("bar.pkg.tar.zst"));
        assert_eq!(
            bar.refused,
            [
                "failed to prepare transaction (could not satisfy dependencies)",
                "unable to satisfy dependency 'libfoo' required by bar"
            ]
        );
    }

    #[test]
    fn ignorepkg_is_shown_as_a_hold_and_never_changed() {
        let fixture = Fixture::new();
        fixture.file(
            "/etc/pacman.conf",
            "[options]\nHoldPkg = pacman glibc\nIgnorePkg = linux* # the kernel waits\nIgnorePkg = vim\n\n\
             [core]\nIgnorePkg = curl\nInclude = /etc/pacman.d/mirrorlist\n",
        );
        let host = fixture.host(FakeRunner::new());
        let installed = [
            package("linux-lts"),
            package("vim"),
            package("curl"),
            package("util-linux"),
        ];
        let held: Vec<String> = Holds::held(&Pacman, &host, &installed)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(
            held,
            ["linux-lts", "vim"],
            "only [options] counts, and patterns match whole names"
        );
        assert!(
            !Holds::plan(&Pacman, &host, &installed[1], false)
                .unwrap()
                .blockers
                .is_empty()
        );
    }

    #[test]
    fn notes_come_from_the_appstream_catalog_of_the_app_the_package_ships() {
        // The shape of `archlinux-appstream-data`'s `extra.xml.gz`, unpacked.
        let catalog = "<components>\n<component type=\"desktop-application\">\n\
            <id>org.gnome.Calculator</id>\n<pkgname>gnome-calculator</pkgname>\n<releases>\n\
            <release type=\"stable\" version=\"51.1\" timestamp=\"1791590400\">\n\
            <description><ul><li>Updated translations</li></ul></description>\n</release>\n\
            <release type=\"stable\" version=\"51.0\" timestamp=\"1789084800\"/>\n\
            </releases>\n</component>\n</components>\n";
        let fixture = Fixture::new();
        fixture.file("/usr/share/swcatalog/xml/extra.xml.gz", "");
        let extra = fixture
            .host(FakeRunner::new())
            .real_path("/usr/share/swcatalog/xml/extra.xml.gz");
        let runner = FakeRunner::new().respond(&format!("gzip -dc {}", extra.display()), catalog);
        let host = fixture.host(runner);
        let mut calculator = Package::new(
            SourceId::new("pacman"),
            "gnome-calculator",
            "gnome-calculator",
            Scope::System,
        );
        calculator.version = Some("51.0-1".into());
        let notes = Pacman
            .notes(&host, &calculator, &Update::of(&calculator, "51.1-1"))
            .unwrap()
            .unwrap();
        assert_eq!(notes.text, "51.1 (2026-10-10)\n- Updated translations");
        // A package that ships no app.
        let zlib = Package::new(SourceId::new("pacman"), "zlib", "zlib", Scope::System);
        assert_eq!(Pacman.notes(&host, &zlib, &Update::of(&zlib, "1.3.2-1")).unwrap(), None);
    }
}
