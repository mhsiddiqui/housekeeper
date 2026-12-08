//! Homebrew on Linux: formulae in `<prefix>/Cellar`, casks in `<prefix>/Caskroom`.
//!
//! Read from the files Homebrew writes for every install (`INSTALL_RECEIPT.json`, the `opt/` links), never by running
//! `brew`, which starts Ruby and can take seconds (decision D12).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use housekeeper_core::SourceCache;
use housekeeper_core::{
    Actor, Availability, CHECK_TIMEOUT, Checked, Cmd, FileType, HoldPlan, Holds, Host, InstallReason, OrphanFinder,
    OrphansFound, Package, PackageKind, RemovalPlan, Remover, ScanContext, Scope, Source, SourceError, SourceId,
    SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, Updater,
};
use serde::Deserialize;
use serde_json::Value;

use crate::files::mtime;
use crate::formats::path_arg;
use crate::provider::{Context, LinuxSource, register};
use crate::published::compare_versions;

pub const ID: SourceId = SourceId::new("homebrew");

/// Where the official installer puts Homebrew on Linux.
const DEFAULT_PREFIX: &str = "/home/linuxbrew/.linuxbrew";

/// Formulae installed from the default tap name it differently in older receipts.
const CORE_TAP: &str = "homebrew/core";

pub struct HomebrewSource;

impl LinuxSource for HomebrewSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(HomebrewSource);

impl Source for HomebrewSource {
    /// `~/.cache/Homebrew`, or where `HOMEBREW_CACHE` puts Homebrew's cache: the bottles and sources it downloaded.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        let cache = host
            .var("HOMEBREW_CACHE")
            .filter(|dir| dir.starts_with('/'))
            .map_or_else(|| host.cache_home().join("Homebrew"), PathBuf::from);
        vec![SourceCache {
            id: "homebrew".into(),
            label: "Homebrew's download cache".into(),
            folders: vec![cache],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("homebrew", "Homebrew", SourceKind::Universal)
            .evidence("Homebrew's install receipts in its Cellar and Caskroom")
    }

    fn probe(&self, host: &Host) -> Availability {
        if prefixes(host).is_empty() {
            Availability::unavailable("Homebrew is not installed")
        } else {
            Availability::Available { version: None }
        }
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let prefixes = prefixes(host);
        let qualify = prefixes.len() > 1;
        let mut packages = Vec::new();
        for prefix in &prefixes {
            let scope = if prefix.starts_with(host.home()) {
                Scope::User
            } else {
                Scope::System
            };
            // Ids only need the prefix when two installations exist side by side.
            let id = |kind: &str, name: &str| {
                if qualify {
                    format!("{}:{kind}/{name}", prefix.display())
                } else {
                    format!("{kind}/{name}")
                }
            };
            packages.extend(formulae(host, prefix, scope, &id)?);
            packages.extend(casks(host, prefix, scope, &id)?);
        }
        Ok(packages)
    }

    fn orphan_finder(&self) -> Option<&dyn OrphanFinder> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// What `brew autoremove` would remove, by each prefix's own `brew`, as the user: formulae installed only as
/// dependencies that nothing installed needs now (`--dry-run` lists them and changes nothing). They are removed by name
/// with `brew uninstall`, so exactly what was reviewed goes.
impl OrphanFinder for HomebrewSource {
    fn orphans(&self, host: &Host, installed: &[Package]) -> Result<OrphansFound, SourceError> {
        let mut prefixes: Vec<&Path> = installed
            .iter()
            .filter_map(prefix_of)
            .filter(|(_, cask)| !cask)
            .map(|(prefix, _)| prefix)
            .collect();
        prefixes.sort();
        prefixes.dedup();
        let mut ids = Vec::new();
        for prefix in prefixes {
            let cmd = Cmd::new(prefix.join("bin/brew").display().to_string())
                .args(["autoremove", "--dry-run"])
                .timeout(CHECK_TIMEOUT);
            let listing = host.run_ok(&cmd)?;
            for name in autoremoved(&listing) {
                let found = installed.iter().find(|package| {
                    package.name == name && prefix_of(package).is_some_and(|(own, cask)| own == prefix && !cask)
                });
                if let Some(package) = found {
                    if !ids.contains(&package.id) {
                        ids.push(package.id.clone());
                    }
                }
            }
        }
        Ok(OrphansFound {
            by: "`brew autoremove --dry-run`".to_string(),
            ids,
        })
    }

    fn plan(&self, _: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let mut prefixes: Vec<&Path> = packages
            .iter()
            .filter_map(prefix_of)
            .map(|(prefix, _)| prefix)
            .collect();
        prefixes.sort();
        prefixes.dedup();
        let steps = prefixes
            .into_iter()
            .map(|prefix| {
                let mut argv = vec![prefix.join("bin/brew").display().to_string(), "uninstall".to_string()];
                argv.push("--formula".to_string());
                argv.extend(
                    packages
                        .iter()
                        .filter(|package| prefix_of(package).is_some_and(|(own, _)| own == prefix))
                        .map(|package| package.name.clone()),
                );
                Step::run(Actor::User, argv)
            })
            .collect();
        Ok(RemovalPlan::new(Tier::PackageManager, steps))
    }
}

/// The formulae `brew autoremove --dry-run` names: the lines after `==> Would autoremove N unneeded formulae:`. When
/// there are none it prints nothing, or a header with no lines.
fn autoremoved(listing: &str) -> Vec<&str> {
    let mut lines = listing.lines();
    let mut names = Vec::new();
    if lines.any(|line| line.starts_with("==> Would autoremove")) {
        names.extend(
            lines
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("==>")),
        );
    }
    names
}

impl Remover for HomebrewSource {
    /// `<prefix>/bin/brew uninstall [--cask] <name>` with the `brew` of the prefix the package is in, as the user.
    fn plan(&self, _host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let Some((prefix, cask)) = prefix_of(package) else {
            return Ok(RemovalPlan::unknown());
        };
        let mut argv = vec![prefix.join("bin/brew").display().to_string(), "uninstall".to_string()];
        if cask {
            argv.push("--cask".to_string());
        }
        argv.push(package.name.clone());
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, argv)],
        ))
    }
}

/// The prefix `package` is installed in, and whether it is a cask. The prefix comes from the package's location:
/// `<prefix>/Cellar/<name>/<version>` or `<prefix>/Caskroom/<name>`; ids are `<kind>/<name>`, with `<prefix>:` in front
/// when several prefixes exist.
fn prefix_of(package: &Package) -> Option<(&Path, bool)> {
    let kind_and_name = package
        .id
        .rsplit_once(':')
        .map_or(package.id.as_str(), |(_, rest)| rest);
    let cask = kind_and_name.starts_with("cask/");
    let levels_up = if cask { 2 } else { 3 };
    let prefix = package.location.as_deref()?.ancestors().nth(levels_up)?;
    Some((prefix, cask))
}

/// `brew outdated --json=v2` by each prefix's own `brew`, as the user, without `brew update` (which changes Homebrew's
/// own checkout and taps; `HOMEBREW_NO_AUTO_UPDATE`). It compares against the formula and cask data Homebrew fetched
/// last, whose age is that of its copy in Homebrew's cache (D57).
impl Updater for HomebrewSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut prefixes: Vec<&Path> = installed
            .iter()
            .filter_map(prefix_of)
            .map(|(prefix, _)| prefix)
            .collect();
        prefixes.sort();
        prefixes.dedup();
        let mut updates = Vec::new();
        let mut failed = Vec::new();
        for prefix in &prefixes {
            let answer = match outdated(host, prefix) {
                Ok(answer) => answer,
                Err(error) => {
                    failed.push((prefix, error));
                    continue;
                }
            };
            for (list, cask) in [("formulae", false), ("casks", true)] {
                for entry in answer[list].as_array().into_iter().flatten() {
                    let (Some(full_name), Some(version)) = (entry["name"].as_str(), entry["current_version"].as_str())
                    else {
                        continue;
                    };
                    // Formulae of other taps are named `user/tap/name`.
                    let name = full_name.rsplit('/').next().unwrap_or(full_name);
                    let package = installed
                        .iter()
                        .find(|package| package.name == name && prefix_of(package) == Some((prefix, cask)));
                    if let Some(package) = package {
                        let tap = package.origin.clone().unwrap_or_default();
                        updates.push(Update::of(package, version).origin(tap));
                    }
                }
            }
        }
        if !failed.is_empty() && failed.len() == prefixes.len() {
            return Err(failed.remove(0).1);
        }
        let warnings = failed
            .into_iter()
            .map(|(prefix, error)| format!("could not check {}: {}", prefix.display(), error.reason()))
            .collect();
        let cache = match host.var("HOMEBREW_CACHE").filter(|dir| dir.starts_with('/')) {
            Some(dir) => PathBuf::from(dir),
            None => host.cache_home().join("Homebrew"),
        };
        let data_from = ["formula.jws.json", "cask.jws.json"]
            .iter()
            .filter_map(|file| mtime(host, &cache.join("api").join(file)))
            .min();
        Ok(Checked {
            updates,
            data_from,
            warnings,
        })
    }

    /// `brew upgrade` of the chosen formulae, and `brew upgrade --cask` of the chosen casks, by each prefix's own
    /// `brew`, as the user (D58). Homebrew installs its newest version, which the check found.
    fn plan(&self, _: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let mut groups: Vec<((&Path, bool), Vec<String>)> = Vec::new();
        for update in updates {
            let Some(key) = installed
                .iter()
                .find(|package| package.id == update.id)
                .and_then(prefix_of)
            else {
                return Err(SourceError::parse(
                    "Homebrew",
                    format!("{} is not installed in a Homebrew prefix", update.id),
                ));
            };
            match groups.iter_mut().find(|(group, _)| *group == key) {
                Some((_, names)) => names.push(update.name.clone()),
                None => groups.push((key, vec![update.name.clone()])),
            }
        }
        let steps = groups
            .into_iter()
            .map(|((prefix, cask), names)| {
                let mut argv = vec![prefix.join("bin/brew").display().to_string(), "upgrade".to_string()];
                if cask {
                    argv.push("--cask".to_string());
                }
                argv.extend(names);
                Step::run(Actor::User, argv)
            })
            .collect();
        Ok(UpdatePlan::new(updates, steps))
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }
}

/// Homebrew's holds are pins: `brew pin` keeps a formula at its version, and `brew upgrade` leaves it alone. Each pin
/// is a link in `<prefix>/var/homebrew/pinned` named after the formula (D60). Casks cannot be pinned.
impl Holds for HomebrewSource {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        Ok(installed
            .iter()
            .filter(|package| {
                prefix_of(package).is_some_and(|(prefix, cask)| {
                    !cask && host.symlink_metadata(prefix.join(PINNED).join(&package.name)).is_some()
                })
            })
            .map(|package| (package.id.clone(), "pinned with brew pin".to_string()))
            .collect())
    }

    fn plan(&self, _: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        Ok(match prefix_of(package) {
            Some((_, true)) => HoldPlan::blocked("Homebrew pins formulae only, not casks"),
            Some((prefix, false)) => {
                let verb = if hold { "pin" } else { "unpin" };
                let brew = prefix.join("bin/brew").display().to_string();
                HoldPlan::new(vec![Step::run(
                    Actor::User,
                    [brew, verb.to_string(), package.name.clone()],
                )])
            }
            None => HoldPlan::blocked(format!("{} is not installed in a Homebrew prefix", package.name)),
        })
    }
}

/// Where a prefix keeps its pins, one link per pinned formula.
const PINNED: &str = "var/homebrew/pinned";

/// What `brew outdated --json=v2` of the prefix at `prefix` answers: `{"formulae": […], "casks": […]}`, each entry
/// with its `name` and `current_version`.
fn outdated(host: &Host, prefix: &Path) -> Result<Value, SourceError> {
    let brew = path_arg(host, &prefix.join("bin/brew"));
    let cmd = Cmd::new("env")
        .args(["HOMEBREW_NO_AUTO_UPDATE=1", brew.as_str(), "outdated", "--json=v2"])
        .timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd)?;
    match serde_json::from_str::<Value>(&output.stdout) {
        Ok(answer) if matches!(output.code, Some(0 | 1)) && answer.is_object() => Ok(answer),
        _ => Err(SourceError::CommandFailed {
            command: format!("{} outdated --json=v2", prefix.join("bin/brew").display()),
            code: output.code,
            stderr: output.stderr.trim().to_string(),
        }),
    }
}

/// Installed prefixes: `$HOMEBREW_PREFIX`, the default `/home/linuxbrew/.linuxbrew`, then `~/.linuxbrew`.
fn prefixes(host: &Host) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(prefix) = host.var("HOMEBREW_PREFIX").filter(|p| p.starts_with('/')) {
        candidates.push(PathBuf::from(prefix));
    }
    candidates.push(PathBuf::from(DEFAULT_PREFIX));
    candidates.push(host.home().join(".linuxbrew"));
    let mut found: Vec<PathBuf> = Vec::new();
    for prefix in candidates {
        if host.exists(prefix.join("bin/brew")) && !found.contains(&prefix) {
            found.push(prefix);
        }
    }
    found
}

/// The parts of `INSTALL_RECEIPT.json` Housekeeper uses.
#[derive(Deserialize)]
struct Receipt {
    #[serde(default)]
    installed_on_request: bool,
    #[serde(default)]
    installed_as_dependency: bool,
    time: Option<i64>,
    source: Option<ReceiptSource>,
}

#[derive(Deserialize)]
struct ReceiptSource {
    tap: Option<String>,
}

fn formulae(
    host: &Host,
    prefix: &Path,
    scope: Scope,
    id: &dyn Fn(&str, &str) -> String,
) -> Result<Vec<Package>, SourceError> {
    let mut packages = Vec::new();
    for formula in host.read_dir(prefix.join("Cellar"))? {
        if formula.file_type != Some(FileType::Dir) {
            continue;
        }
        let Some(version) = current_version(host, prefix, &formula.name, &formula.path)? else {
            continue;
        };
        let keg = formula.path.join(&version);
        let mut package = Package::new(ID, id("formula", &formula.name), &formula.name, scope);
        package.version = Some(version);
        package.location = Some(keg.clone());
        package.commands = host
            .read_dir(keg.join("bin"))?
            .into_iter()
            .filter(|entry| matches!(entry.file_type, Some(FileType::File { executable: true })))
            .map(|entry| entry.name)
            .collect();
        package.kind = if package.commands.is_empty() {
            PackageKind::Library
        } else {
            PackageKind::App
        };
        let receipt_path = keg.join("INSTALL_RECEIPT.json");
        match host.read_optional(&receipt_path)? {
            Some(text) => {
                let receipt: Receipt = serde_json::from_str(&text)
                    .map_err(|e| SourceError::parse(receipt_path.display().to_string(), e.to_string()))?;
                package.reason = if receipt.installed_on_request {
                    InstallReason::Explicit
                } else if receipt.installed_as_dependency {
                    InstallReason::Dependency
                } else {
                    InstallReason::Unknown
                };
                package.installed_at = receipt.time;
                package.origin = Some(
                    receipt
                        .source
                        .and_then(|source| source.tap)
                        .unwrap_or_else(|| CORE_TAP.to_string()),
                );
            }
            // Kegs installed by very old Homebrew versions, or half-finished installs.
            None => package.origin = Some(CORE_TAP.to_string()),
        }
        packages.push(package);
    }
    Ok(packages)
}

/// The version `opt/<name>` links to (the one in use), else the highest installed one.
fn current_version(host: &Host, prefix: &Path, name: &str, cellar: &Path) -> Result<Option<String>, SourceError> {
    let linked = host
        .link_target(prefix.join("opt").join(name))
        .filter(|target| target.parent() == Some(cellar))
        .and_then(|target| target.file_name().map(|v| v.to_string_lossy().into_owned()));
    if linked.is_some() {
        return Ok(linked);
    }
    Ok(host
        .read_dir(cellar)?
        .into_iter()
        .filter(|entry| entry.file_type == Some(FileType::Dir))
        .map(|entry| entry.name)
        .max_by(|a, b| compare_versions(a, b)))
}

fn casks(
    host: &Host,
    prefix: &Path,
    scope: Scope,
    id: &dyn Fn(&str, &str) -> String,
) -> Result<Vec<Package>, SourceError> {
    let mut packages = Vec::new();
    for cask in host.read_dir(prefix.join("Caskroom"))? {
        if cask.file_type != Some(FileType::Dir) {
            continue;
        }
        // `.metadata` holds Homebrew's own records, not an installed version.
        let versions: Vec<_> = host
            .read_dir(&cask.path)?
            .into_iter()
            .filter(|entry| entry.file_type == Some(FileType::Dir) && !entry.name.starts_with('.'))
            .collect();
        let Some(newest) = versions.iter().max_by(|a, b| compare_versions(&a.name, &b.name)) else {
            continue;
        };
        let mut package = Package::new(ID, id("cask", &cask.name), &cask.name, scope);
        package.version = Some(newest.name.clone());
        package.kind = PackageKind::App;
        package.reason = InstallReason::Explicit;
        package.origin = Some("homebrew/cask".to_string());
        package.location = Some(cask.path.clone());
        package.installed_at = host
            .metadata(&newest.path)
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|age| i64::try_from(age.as_secs()).ok());
        packages.push(package);
    }
    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    #[test]
    fn the_formulae_brew_would_autoremove_are_the_lines_after_its_header() {
        let listing = "==> Would autoremove 2 unneeded formulae:\nlibyaml\nopenssl@1.1\n";
        assert_eq!(autoremoved(listing), ["libyaml", "openssl@1.1"]);
        assert!(autoremoved("").is_empty());
        assert!(autoremoved("==> Would autoremove 0 unneeded formulae:\n").is_empty());
    }

    const PREFIX: &str = "/home/linuxbrew/.linuxbrew";
    const ELF: &[u8] = b"\x7fELF";

    /// A receipt as Homebrew 4 writes it (trimmed).
    fn receipt(on_request: bool, tap: &str) -> String {
        format!(
            r#"{{"homebrew_version":"4.4.6","used_options":[],"unused_options":[],"built_as_bottle":true,
"poured_from_bottle":true,"loaded_from_api":true,"installed_as_dependency":{dep},"installed_on_request":{on_request},
"changed_files":[],"time":1733400000,"source_modified_time":1733300000,"compiler":"gcc-11",
"aliases":[],"runtime_dependencies":[],"source":{{"spec":"stable","versions":{{"stable":"1.7.1","head":null,
"version_scheme":0}},"path":"/home/linuxbrew/.linuxbrew/Homebrew/Library/Taps/homebrew/homebrew-core/Formula/j/jq.rb",
"tap":"{tap}","tap_git_head":null}},"arch":"x86_64","built_on":{{"os":"Linux"}}}}"#,
            dep = !on_request
        )
    }

    fn brew(fixture: &Fixture, prefix: &str) {
        fixture.executable(&format!("{prefix}/bin/brew"), "#!/bin/bash\n");
    }

    fn scan(fixture: &Fixture, vars: &[(&str, &str)]) -> Vec<Package> {
        HomebrewSource
            .inventory(
                &fixture.host_with_vars(FakeRunner::new(), vars),
                &ScanContext::default(),
            )
            .unwrap()
    }

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("{id} missing"))
    }

    #[test]
    fn formulae_with_reasons_versions_and_commands() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture
            .file(
                &format!("{PREFIX}/Cellar/jq/1.7.1/INSTALL_RECEIPT.json"),
                receipt(true, "homebrew/core"),
            )
            .executable(&format!("{PREFIX}/Cellar/jq/1.7.1/bin/jq"), ELF)
            .file(
                &format!("{PREFIX}/Cellar/oniguruma/6.9.9/INSTALL_RECEIPT.json"),
                receipt(false, "homebrew/core"),
            )
            .file(&format!("{PREFIX}/Cellar/oniguruma/6.9.9/lib/libonig.so"), "")
            .symlink(&format!("{PREFIX}/opt/jq"), "../Cellar/jq/1.7.1");
        let packages = scan(&fixture, &[]);

        let jq = find(&packages, "formula/jq");
        assert_eq!(jq.version.as_deref(), Some("1.7.1"));
        assert_eq!((jq.reason, jq.kind), (InstallReason::Explicit, PackageKind::App));
        assert_eq!(jq.commands, ["jq"]);
        assert_eq!(jq.installed_at, Some(1_733_400_000));
        assert_eq!(jq.origin.as_deref(), Some("homebrew/core"));
        assert_eq!(jq.scope, Scope::System);
        assert_eq!(
            jq.location.as_deref(),
            Some(Path::new("/home/linuxbrew/.linuxbrew/Cellar/jq/1.7.1"))
        );

        let onig = find(&packages, "formula/oniguruma");
        assert_eq!(
            (onig.reason, onig.kind),
            (InstallReason::Dependency, PackageKind::Library)
        );
    }

    #[test]
    fn brew_outdated_names_newer_formulae_and_casks_and_the_check_is_as_old_as_homebrews_data() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture
            .file(
                &format!("{PREFIX}/Cellar/jq/1.7.1/INSTALL_RECEIPT.json"),
                receipt(true, "homebrew/core"),
            )
            .file(
                &format!("{PREFIX}/Cellar/gh/2.60.0/INSTALL_RECEIPT.json"),
                receipt(true, "cli/cli"),
            )
            .dir(&format!("{PREFIX}/Caskroom/font-fira-code/6.2"))
            .file(&format!("{HOME}/.cache/Homebrew/api/formula.jws.json"), "{}");
        let probe = fixture.host(FakeRunner::new());
        crate::files::set_mtime(
            &probe,
            &format!("{HOME}/.cache/Homebrew/api/formula.jws.json"),
            1_796_000_000,
        );
        let brew = probe.real_path(format!("{PREFIX}/bin/brew")).display().to_string();
        // The shape of `brew outdated --json=v2` from Homebrew's `cmd/outdated.rb`: formulae by full name (with the
        // tap for other taps), casks by token; Homebrew 4.6 printed `{"formulae": [], "casks": []}` with exit 0.
        let outdated = r#"{
  "formulae": [
    {"name": "jq", "installed_versions": ["1.7.1"], "current_version": "1.8.1", "pinned": false, "pinned_version": null},
    {"name": "cli/cli/gh", "installed_versions": ["2.60.0"], "current_version": "2.83.1", "pinned": false,
     "pinned_version": null}
  ],
  "casks": [
    {"name": "font-fira-code", "installed_versions": ["6.2"], "current_version": "6.2.1"}
  ]
}"#;
        let runner = FakeRunner::new().respond(
            &format!("env HOMEBREW_NO_AUTO_UPDATE=1 {brew} outdated --json=v2"),
            outdated,
        );
        let host = fixture.host(runner);
        let installed = HomebrewSource.inventory(&host, &ScanContext::default()).unwrap();
        let checked = Updater::check(&HomebrewSource, &host, &installed).unwrap();

        let found: Vec<(&str, Option<&str>, &str, Option<&str>)> = checked
            .updates
            .iter()
            .map(|u| {
                (
                    u.id.as_str(),
                    u.installed.as_deref(),
                    u.version.as_str(),
                    u.origin.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("formula/jq", Some("1.7.1"), "1.8.1", Some("homebrew/core")),
                ("formula/gh", Some("2.60.0"), "2.83.1", Some("cli/cli")),
                ("cask/font-fira-code", Some("6.2"), "6.2.1", Some("homebrew/cask")),
            ]
        );
        assert_eq!(
            checked.data_from,
            Some(1_796_000_000),
            "when Homebrew last fetched its formula data"
        );

        let plan = Updater::plan(&HomebrewSource, &host, &installed, &checked.updates).unwrap();
        let commands: Vec<String> = plan
            .steps
            .iter()
            .map(|step| match &step.action {
                housekeeper_core::Action::Run { argv } => argv.join(" "),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            commands,
            [
                format!("{PREFIX}/bin/brew upgrade jq gh"),
                format!("{PREFIX}/bin/brew upgrade --cask font-fira-code"),
            ]
        );
    }

    #[test]
    fn the_linked_version_wins_over_newer_unlinked_ones() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture
            .file(
                &format!("{PREFIX}/Cellar/node/22.11.0/INSTALL_RECEIPT.json"),
                receipt(true, "homebrew/core"),
            )
            .file(
                &format!("{PREFIX}/Cellar/node/23.3.0/INSTALL_RECEIPT.json"),
                receipt(true, "homebrew/core"),
            )
            .symlink(&format!("{PREFIX}/opt/node"), "../Cellar/node/22.11.0");
        assert_eq!(
            find(&scan(&fixture, &[]), "formula/node").version.as_deref(),
            Some("22.11.0")
        );
    }

    #[test]
    fn without_a_link_the_highest_version_is_used() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture
            .dir(&format!("{PREFIX}/Cellar/go/1.9.2"))
            .dir(&format!("{PREFIX}/Cellar/go/1.10.0"));
        let go = find(&scan(&fixture, &[]), "formula/go").clone();
        assert_eq!(go.version.as_deref(), Some("1.10.0"));
        assert_eq!(go.reason, InstallReason::Unknown, "no receipt");
    }

    #[test]
    fn third_party_taps_are_the_origin() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture.file(
            &format!("{PREFIX}/Cellar/k9s/0.32.7/INSTALL_RECEIPT.json"),
            receipt(true, "derailed/k9s"),
        );
        assert_eq!(
            find(&scan(&fixture, &[]), "formula/k9s").origin.as_deref(),
            Some("derailed/k9s")
        );
    }

    #[test]
    fn casks_skip_homebrew_metadata() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture
            .dir(&format!("{PREFIX}/Caskroom/font-fira-code/6.2"))
            .dir(&format!(
                "{PREFIX}/Caskroom/font-fira-code/.metadata/6.2/20241201000000.000/Casks"
            ));
        let packages = scan(&fixture, &[]);
        assert_eq!(packages.len(), 1);
        let font = find(&packages, "cask/font-fira-code");
        assert_eq!(font.version.as_deref(), Some("6.2"));
        assert_eq!(font.origin.as_deref(), Some("homebrew/cask"));
    }

    #[test]
    fn home_prefix_and_env_override_are_found_and_kept_apart() {
        let fixture = Fixture::new();
        let home_prefix = format!("{HOME}/.linuxbrew");
        brew(&fixture, &home_prefix);
        brew(&fixture, "/opt/brew");
        fixture
            .dir(&format!("{home_prefix}/Cellar/hello/2.12.1"))
            .dir("/opt/brew/Cellar/hello/2.12.1");
        let packages = scan(&fixture, &[("HOMEBREW_PREFIX", "/opt/brew")]);
        assert_eq!(packages.len(), 2);
        let mine = find(&packages, &format!("{home_prefix}:formula/hello"));
        assert_eq!(mine.scope, Scope::User);
        assert_eq!(find(&packages, "/opt/brew:formula/hello").scope, Scope::System);
    }

    #[test]
    fn removal_uses_the_brew_of_the_packages_prefix() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        brew(&fixture, "/opt/brew");
        fixture
            .dir(&format!("{PREFIX}/Cellar/hello/2.12.1"))
            .dir("/opt/brew/Cellar/hello/2.12.1")
            .dir("/opt/brew/Caskroom/font-fira-code/6.2");
        let host = fixture.host_with_vars(FakeRunner::new(), &[("HOMEBREW_PREFIX", "/opt/brew")]);
        let packages = HomebrewSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = |id: &str| Remover::plan(&HomebrewSource, &host, find(&packages, id)).unwrap();
        assert_eq!(
            plan("/opt/brew:formula/hello"),
            RemovalPlan::new(
                Tier::PackageManager,
                vec![Step::run(Actor::User, ["/opt/brew/bin/brew", "uninstall", "hello"])]
            )
        );
        assert_eq!(
            plan("/opt/brew:cask/font-fira-code"),
            RemovalPlan::new(
                Tier::PackageManager,
                vec![Step::run(
                    Actor::User,
                    ["/opt/brew/bin/brew", "uninstall", "--cask", "font-fira-code"]
                )]
            )
        );
    }

    #[test]
    fn probe_needs_a_brew_executable() {
        let fixture = Fixture::new();
        fixture.dir(&format!("{PREFIX}/Cellar"));
        let host = fixture.host(FakeRunner::new());
        assert!(matches!(HomebrewSource.probe(&host), Availability::Unavailable { .. }));
        brew(&fixture, PREFIX);
        assert_eq!(HomebrewSource.probe(&host), Availability::Available { version: None });
    }

    #[test]
    fn a_broken_receipt_is_reported() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        fixture.file(&format!("{PREFIX}/Cellar/bad/1.0/INSTALL_RECEIPT.json"), "{not json");
        let host = fixture.host(FakeRunner::new());
        assert!(matches!(
            HomebrewSource.inventory(&host, &ScanContext::default()),
            Err(SourceError::Parse { .. })
        ));
    }

    #[test]
    fn a_pinned_formula_is_held_and_released_with_its_own_brew() {
        let fixture = Fixture::new();
        brew(&fixture, PREFIX);
        for name in ["jq", "gh"] {
            fixture.file(
                &format!("{PREFIX}/Cellar/{name}/1.0/INSTALL_RECEIPT.json"),
                receipt(true, "homebrew/core"),
            );
        }
        fixture.symlink(&format!("{PREFIX}/var/homebrew/pinned/jq"), "../../../Cellar/jq/1.0");
        let installed = scan(&fixture, &[]);
        let host = fixture.host(FakeRunner::new());
        assert_eq!(
            Holds::held(&HomebrewSource, &host, &installed).unwrap(),
            [("formula/jq".to_string(), "pinned with brew pin".to_string())]
        );
        let plan = Holds::plan(&HomebrewSource, &host, find(&installed, "formula/jq"), false).unwrap();
        assert_eq!(
            plan.steps,
            [Step::run(
                Actor::User,
                [format!("{PREFIX}/bin/brew"), "unpin".into(), "jq".into()]
            )]
        );
    }
}
