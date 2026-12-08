//! One file per package tool: the program a distribution changes its packages with (decision D24).
//!
//! Every file here is a tool and is registered automatically by `build.rs`, which declares it as a module and lists
//! its `TOOL`. Each file must call `register_package_tool!(<Type>);` for its `impl LinuxTool for <Type>` (see
//! [`crate::provider`]). Tools never import from each other; what they share is below.

use std::path::{Path, PathBuf};

use housekeeper_core::history::unix_now;
use housekeeper_core::{
    Checked, Cmd, Host, InstallFile, InstallPlan, InstallSimulation, Package, PackageInstall, PackageRemoval,
    RemovalPlan, Simulation, SourceError, Step, Tier, Update, UpgradeTo,
};

use crate::files::mtime;
use crate::formats::path_arg;
use crate::lock::LockFile;
use crate::rpmdb::removal_closure;

/// The RPM database's own lock, which every transaction holds (dnf, zypper and rpm itself): in `/usr/lib/sysimage/rpm`
/// on current Fedora and openSUSE, `/var/lib/rpm` elsewhere (often a link to the same file).
pub(crate) const RPM_LOCKS: [LockFile; 2] = [
    LockFile::Locked("/usr/lib/sysimage/rpm/.rpm.lock"),
    LockFile::Locked("/var/lib/rpm/.rpm.lock"),
];

include!(concat!(env!("OUT_DIR"), "/tools.rs"));

/// Where Housekeeper keeps `tool`'s own copy of the repository data for update checks (D57).
pub(crate) fn check_dir(host: &Host, tool: &str) -> PathBuf {
    host.cache_home().join("housekeeper").join(tool)
}

/// After fetching a copy of the repository data into `dir` (`fetch`: how it went), says in `checked` how fresh the
/// data compared against is, and whether to compare against the copy: a fresh one; else one fetched earlier; else
/// none, and the system's own data, which root last fetched when `system` (a file or folder fetching changes) was
/// modified.
pub(crate) fn use_copy(
    host: &Host,
    dir: &Path,
    fetch: Result<(), String>,
    system: &str,
    checked: &mut Checked,
) -> Result<bool, SourceError> {
    let stamp = dir.join("fetched");
    let why = match fetch {
        Ok(()) => {
            let now = unix_now();
            host.write_atomic(&stamp, now.to_string().as_bytes())?;
            checked.data_from = Some(now);
            return Ok(true);
        }
        Err(why) => why,
    };
    let earlier = host
        .read_optional(&stamp)?
        .and_then(|text| text.trim().parse::<i64>().ok());
    let (copy, compared) = match earlier {
        Some(at) => {
            checked.data_from = Some(at);
            (true, "the copy fetched earlier")
        }
        None => {
            checked.data_from = mtime(host, Path::new(system));
            (false, "the system's, as root last fetched it")
        }
    };
    checked.warnings.push(format!(
        "could not fetch the repository data ({why}); compared against {compared}"
    ));
    Ok(copy)
}

/// The installed package of `name` for the processor `arch` (an RPM database id ends `.<arch>`), the newest install
/// when there are several (kernels).
pub(crate) fn installed_rpm<'a>(installed: &'a [Package], name: &str, arch: &str) -> Option<&'a Package> {
    let suffix = format!(".{arch}");
    installed
        .iter()
        .filter(|package| package.name == name && package.id.ends_with(&suffix))
        .max_by_key(|package| package.installed_at)
}

/// `[epoch:]version-release` without its epoch, as dnf and zypper name packages (`curl-8.1-2.fc45.x86_64`).
pub(crate) fn without_epoch(evr: &str) -> &str {
    evr.split_once(':').map_or(evr, |(_, rest)| rest)
}

/// An RPM update as dnf and zypper name the package: `name.arch` (the processor from the installed NEVRA, so one of
/// several installed for different processors), and its new `[epoch:]version-release`.
pub(crate) fn rpm_upgrade_to(update: &Update) -> UpgradeTo {
    let package = match update.id.rsplit_once('.') {
        Some((_, arch)) => format!("{}.{arch}", update.name),
        None => update.name.clone(),
    };
    UpgradeTo {
        package,
        version: update.version.clone(),
    }
}

/// Removing `package` with `tool`'s command: one step for the root helper (D25), which builds the same command itself.
pub(crate) fn removal(tool: &dyn PackageRemoval, package: &str) -> RemovalPlan {
    let packages = vec![package.to_string()];
    let argv = tool.command(&packages);
    RemovalPlan::new(
        Tier::PackageManager,
        vec![Step::remove_packages(tool.tool(), packages, argv)],
    )
}

/// Removing `packages` together with `tool`'s command: one step for the root helper for each batch it takes at most
/// (`MAX_PACKAGES`), which builds the same command itself.
pub(crate) fn removal_of_all(tool: &dyn PackageRemoval, packages: &[Package]) -> RemovalPlan {
    let steps = packages
        .chunks(housekeeper_core::helper::MAX_PACKAGES)
        .map(|batch| {
            let ids: Vec<String> = batch.iter().map(|package| package.id.clone()).collect();
            let argv = tool.command(&ids);
            Step::remove_packages(tool.tool(), ids, argv)
        })
        .collect();
    RemovalPlan::new(Tier::PackageManager, steps)
}

/// `command` followed by `packages`.
pub(crate) fn command_for(command: &[&str], packages: &[String]) -> Vec<String> {
    command
        .iter()
        .map(|arg| arg.to_string())
        .chain(packages.iter().cloned())
        .collect()
}

/// Whether the RPM database lists `package` (a name or a full NEVRA): `rpm -q` exits 0 only then.
pub(crate) fn rpm_installed(host: &Host, package: &str) -> Result<bool, SourceError> {
    Ok(host.run(&Cmd::new("rpm").args(["-q", "--quiet", package]))?.success())
}

/// What dnf and zypper would remove with `package`: it and every installed package that needs it, directly or through
/// others, from the RPM database. Their own simulations need root on most releases (D33).
pub(crate) fn rpm_simulation(host: &Host, package: &Package) -> Result<Simulation, SourceError> {
    Ok(Simulation {
        by: "the RPM database (what needs it, and what needs those)".to_string(),
        removes: removal_closure(host, &package.id)?,
        refused: Vec::new(),
    })
}

/// Installing `file` with `tool`'s command: one step for the root helper (D46), which builds the same command for its
/// own copy of the file (D47).
pub(crate) fn installation(
    tool: &dyn PackageInstall,
    host: &Host,
    file: &InstallFile<'_>,
) -> Result<InstallPlan, SourceError> {
    let argv = tool.install_command(host, file.path)?;
    Ok(InstallPlan::new(vec![Step::install_package_file(
        tool.tool(),
        file.path,
        argv,
    )]))
}

/// `command` followed by the real path of `file`.
pub(crate) fn install_command_for(command: &[&str], host: &Host, file: &Path) -> Vec<String> {
    command_for(command, &[path_arg(host, file)])
}

/// rpm's signature tags, one per line: header-only RSA and DSA, and header-and-payload PGP and GPG. rpm prints
/// `(none)` for each the package lacks.
pub(crate) const RPM_SIGNATURES: &str =
    r"%{RSAHEADER:pgpsig}\n%{DSAHEADER:pgpsig}\n%{SIGPGP:pgpsig}\n%{SIGGPG:pgpsig}\n";

/// Whether the `.rpm` at `file` is signed, by anyone: whether the key is trusted is the installing tool's to check.
pub(crate) fn rpm_signed(host: &Host, file: &Path) -> Result<bool, SourceError> {
    let cmd = Cmd::new("rpm")
        .args(["-qp", "--nosignature", "--nodigest", "--queryformat", RPM_SIGNATURES])
        .arg(path_arg(host, file));
    let output = host.run_ok(&cmd)?;
    Ok(output
        .lines()
        .map(str::trim)
        .any(|line| !line.is_empty() && line != "(none)"))
}

/// What installing an `.rpm` would take, from the RPM database (`rpm -U --test`, which needs no root): the
/// capabilities nothing installed provides, which dnf, zypper or rpm-ostree would fetch from their repositories, and
/// rpm's other objections (conflicts, an equal or newer version installed). Signatures are left to the installing
/// tool, whose policy for local files differs from rpm's.
pub(crate) fn rpm_install_simulation(host: &Host, file: &InstallFile<'_>) -> Result<InstallSimulation, SourceError> {
    let cmd = Cmd::new("rpm")
        .args(["-U", "--test", "--nosignature", "--nodigest"])
        .arg(path_arg(host, file.path));
    let output = host.run(&cmd)?;
    let mut simulation = InstallSimulation {
        by: "the RPM database (`rpm -U --test`)".to_string(),
        installs: file
            .package
            .and_then(|package| Some(format!("{} {}", package.name.as_deref()?, package.version.as_deref()?)))
            .into_iter()
            .collect(),
        ..InstallSimulation::default()
    };
    // Each problem is a tab-indented line under rpm's `error:` heading. `X is needed by (installed) Y` means the new
    // version would break an installed package, which no repository fixes.
    for line in output.stderr.lines().filter_map(|line| line.strip_prefix('\t')) {
        match line.split_once(" is needed by ") {
            Some((capability, by)) if !by.starts_with("(installed)") => {
                simulation.needs.push(capability.trim().to_string())
            }
            _ => simulation.refused.push(line.trim().to_string()),
        }
    }
    if !output.success() && simulation.needs.is_empty() && simulation.refused.is_empty() {
        return Err(SourceError::CommandFailed {
            command: cmd.to_string(),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        });
    }
    Ok(simulation)
}
