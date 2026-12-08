//! Global npm packages, read from each Node installation's `lib/node_modules`.

use std::path::{Path, PathBuf};

use housekeeper_core::SourceCache;
use housekeeper_core::history::unix_now;
use housekeeper_core::{
    Actor, Availability, CHECK_TIMEOUT, Checked, Cmd, FileType, Host, InstallReason, Package, PackageKind, RemovalPlan,
    Remover, ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan,
    Updater,
};
use serde_json::Value;

use crate::files::looks_like_version;
use crate::formats::path_arg;
use crate::provider::{Context, LinuxSource, register};

pub const ID: SourceId = SourceId::new("npm");

/// Shipped with Node itself rather than installed by the user.
const BUNDLED: [&str; 2] = ["npm", "corepack"];

pub struct NpmSource;

impl LinuxSource for NpmSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(NpmSource);

impl Source for NpmSource {
    /// `~/.npm/_cacache`, or where `NPM_CONFIG_CACHE` puts npm's cache: the packages it downloaded. `_logs` and `_npx`
    /// are not downloads.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        let cache = host
            .var("NPM_CONFIG_CACHE")
            .filter(|dir| dir.starts_with('/'))
            .map_or_else(|| host.home().join(".npm"), PathBuf::from);
        vec![SourceCache {
            id: "npm".into(),
            label: "npm's download cache".into(),
            folders: vec![cache.join("_cacache")],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("npm", "npm (global)", SourceKind::Language)
            .evidence("its `package.json` in a Node installation's global `node_modules`")
    }

    fn probe(&self, host: &Host) -> Availability {
        match roots(host) {
            Ok(roots) if roots.iter().any(|root| host.is_dir(&root.dir)) => Availability::Available { version: None },
            _ => Availability::unavailable("no global node_modules directory found"),
        }
    }

    /// Every global `node_modules`, plus the nvm and fnm directories whose Node versions hold them.
    fn install_roots(&self, host: &Host) -> Vec<PathBuf> {
        let mut roots = vec![
            PathBuf::from("/usr/lib/node_modules"),
            PathBuf::from("/usr/local/lib/node_modules"),
            host.home().join(".npm-global/lib/node_modules"),
            host.dir_from_var("NVM_DIR", ".nvm"),
            fnm_dir(host),
            host.home().join(".fnm"),
        ];
        if let Some(prefix) = npm_prefix(host) {
            roots.push(Path::new(prefix).join("lib/node_modules"));
        }
        roots
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let mut packages = Vec::new();
        for root in roots(host)? {
            for dir in package_dirs(host, &root.dir)? {
                if let Some(package) = read_package(host, &root, &dir)? {
                    packages.push(package);
                }
            }
        }
        Ok(packages)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// `npm outdated --global` for each Node installation that holds packages, by that installation's own npm, which asks
/// the registry as the user (D57). An installation whose npm cannot answer is a warning; the others still count.
impl Updater for NpmSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        fn prefix_of(package: &Package) -> Option<&Path> {
            package.location.as_deref().and_then(install_prefix)
        }
        let mut prefixes: Vec<&Path> = installed.iter().filter_map(prefix_of).collect();
        prefixes.sort();
        prefixes.dedup();
        let mut checked = Checked::default();
        let mut failed = Vec::new();
        for prefix in &prefixes {
            let newer = match outdated(host, prefix) {
                Ok(newer) => newer,
                Err(error) => {
                    failed.push((prefix, error));
                    continue;
                }
            };
            for (name, version) in newer {
                let package = installed
                    .iter()
                    .find(|package| package.name == name && prefix_of(package) == Some(prefix));
                if let Some(package) = package {
                    checked.updates.push(Update::of(package, version));
                }
            }
        }
        if !failed.is_empty() && failed.len() == prefixes.len() {
            return Err(failed.remove(0).1);
        }
        for (prefix, error) in failed {
            checked.warnings.push(format!(
                "could not check the packages in {}: {}",
                prefix.display(),
                error.reason()
            ));
        }
        checked.data_from = Some(unix_now());
        Ok(checked)
    }

    /// `npm install --global <name>@<version>` at the version the check found, by the npm of each Node installation
    /// that holds a chosen package, as the user. A package installed for every user needs root, which the helper does
    /// not lend to npm (D25), so its plan is blocked.
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let mut groups: Vec<(&Path, Vec<String>)> = Vec::new();
        let mut blockers = Vec::new();
        for update in updates {
            let Some(package) = installed.iter().find(|package| package.id == update.id) else {
                continue;
            };
            let Some(prefix) = package.location.as_deref().and_then(install_prefix) else {
                continue;
            };
            if package.scope == Scope::System {
                blockers.push(format!(
                    "{} is installed for every user under {}; updating it needs root, which Housekeeper's helper only \
                     uses for the system's package tool (D25)",
                    package.name,
                    prefix.display()
                ));
            }
            let spec = format!("{}@{}", update.name, update.version);
            match groups.iter_mut().find(|(group, _)| *group == prefix) {
                Some((_, specs)) => specs.push(spec),
                None => groups.push((prefix, vec![spec])),
            }
        }
        let steps = groups
            .into_iter()
            .map(|(prefix, specs)| {
                let argv = [npm_of(host, prefix), "install".to_string(), "--global".to_string()]
                    .into_iter()
                    .chain(["--prefix".to_string(), prefix.display().to_string()])
                    .chain(specs);
                Step::run(Actor::User, argv)
            })
            .collect();
        let mut plan = UpdatePlan::new(updates, steps);
        plan.blockers = blockers;
        Ok(plan)
    }
}

/// The npm of the Node installation at `prefix`, else the one on the `PATH`, so a command acts on that installation's
/// `node_modules`.
fn npm_of(host: &Host, prefix: &Path) -> String {
    let own_npm = prefix.join("bin/npm");
    if host.exists(&own_npm) {
        own_npm.display().to_string()
    } else {
        "npm".to_string()
    }
}

/// `(name, latest version)` of each package in the Node installation at `prefix` that has a newer one. npm exits 1 when
/// it finds some, and answers `{"error": {"summary": …}}` when it fails. Packages from a link or a folder have no
/// registry version (`"latest": "linked"`) and are left out.
fn outdated(host: &Host, prefix: &Path) -> Result<Vec<(String, String)>, SourceError> {
    let own_npm = prefix.join("bin/npm");
    let npm = if host.exists(&own_npm) {
        path_arg(host, &own_npm)
    } else {
        "npm".to_string()
    };
    let cmd = Cmd::new(npm)
        .args(["outdated", "--global", "--json", "--prefix"])
        .arg(path_arg(host, prefix))
        .timeout(CHECK_TIMEOUT);
    let output = host.run(&cmd)?;
    let failed = |detail: String| SourceError::CommandFailed {
        command: cmd.to_string(),
        code: output.code,
        stderr: detail,
    };
    let text = output.stdout.trim();
    let answer: Value = if text.is_empty() {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(text).map_err(|_| failed(output.stderr.trim().to_string()))?
    };
    if let Some(summary) = answer["error"]["summary"].as_str() {
        return Err(failed(summary.to_string()));
    }
    if !matches!(output.code, Some(0 | 1)) {
        return Err(failed(output.stderr.trim().to_string()));
    }
    let Some(packages) = answer.as_object() else {
        return Err(SourceError::parse("npm outdated", "not a JSON object"));
    };
    Ok(packages
        .iter()
        .filter_map(|(name, entry)| {
            let latest = entry["latest"].as_str().filter(|latest| looks_like_version(latest))?;
            (entry["current"].as_str() != Some(latest)).then(|| (name.clone(), latest.to_string()))
        })
        .collect())
}

/// `npm uninstall --global` run by the npm of the Node installation the package is in, so it acts on that
/// installation's `node_modules` and not on whichever Node is first on the `PATH`.
impl Remover for NpmSource {
    fn plan(&self, host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let Some(prefix) = package.location.as_deref().and_then(install_prefix) else {
            return Ok(RemovalPlan::unknown());
        };
        if package.scope == Scope::System {
            return Ok(RemovalPlan::new(Tier::PackageManager, Vec::new()).blocked(format!(
                "installed for every user under {}; removing it needs root, which Housekeeper's helper only uses for \
                 the system's package tool (D25)",
                prefix.display()
            )));
        }
        let argv = [
            npm_of(host, prefix),
            "uninstall".to_string(),
            "--global".to_string(),
            "--prefix".to_string(),
            prefix.display().to_string(),
            package.name.clone(),
        ];
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, argv)],
        ))
    }
}

/// The Node installation prefix a package directory is in: the folder holding its `lib/node_modules`.
fn install_prefix(location: &Path) -> Option<&Path> {
    location
        .ancestors()
        .find(|dir| dir.ends_with("lib/node_modules"))?
        .parent()?
        .parent()
}

/// A global `node_modules` directory and the Node installation it belongs to.
struct Root {
    dir: PathBuf,
    /// Human-readable Node installation, e.g. "Node v22.18.0 (nvm)".
    label: String,
    /// Prefix that keeps package ids unique across installations, e.g. `nvm-v22.18.0`.
    slug: String,
}

impl Root {
    fn new(dir: impl Into<PathBuf>, label: impl Into<String>, slug: impl Into<String>) -> Self {
        Self {
            dir: dir.into(),
            label: label.into(),
            slug: slug.into(),
        }
    }
}

/// Every place global packages may live, without duplicates.
fn roots(host: &Host) -> Result<Vec<Root>, SourceError> {
    let mut roots = vec![
        Root::new("/usr/lib/node_modules", "system Node", "system"),
        Root::new("/usr/local/lib/node_modules", "system Node", "usr-local"),
    ];
    if let Some(prefix) = npm_prefix(host) {
        roots.push(Root::new(
            Path::new(prefix).join("lib/node_modules"),
            format!("npm prefix {prefix}"),
            "prefix",
        ));
    }
    let npm_global = host.home().join(".npm-global");
    roots.push(Root::new(
        npm_global.join("lib/node_modules"),
        format!("npm prefix {}", npm_global.display()),
        "npm-global",
    ));

    let nvm = host.dir_from_var("NVM_DIR", ".nvm").join("versions/node");
    for version in version_dirs(host, &nvm)? {
        roots.push(Root::new(
            nvm.join(&version).join("lib/node_modules"),
            format!("Node {version} (nvm)"),
            format!("nvm-{version}"),
        ));
    }
    let fnm = fnm_dir(host).join("node-versions");
    for version in version_dirs(host, &fnm)? {
        roots.push(Root::new(
            fnm.join(&version).join("installation/lib/node_modules"),
            format!("Node {version} (fnm)"),
            format!("fnm-{version}"),
        ));
    }

    let mut unique: Vec<Root> = Vec::with_capacity(roots.len());
    for root in roots {
        if !unique.iter().any(|seen| seen.dir == root.dir) {
            unique.push(root);
        }
    }
    Ok(unique)
}

/// `$NPM_CONFIG_PREFIX` when set to an absolute path.
fn npm_prefix(host: &Host) -> Option<&str> {
    host.var("NPM_CONFIG_PREFIX").filter(|prefix| prefix.starts_with('/'))
}

/// `$FNM_DIR`, defaulting to `$XDG_DATA_HOME/fnm`.
fn fnm_dir(host: &Host) -> PathBuf {
    match host.var("FNM_DIR").filter(|dir| dir.starts_with('/')) {
        Some(dir) => PathBuf::from(dir),
        None => host.data_home().join("fnm"),
    }
}

/// Names of the per-version directories of a Node version manager.
fn version_dirs(host: &Host, dir: &Path) -> Result<Vec<String>, SourceError> {
    Ok(host
        .read_dir(dir)?
        .into_iter()
        .filter(|entry| is_visible_dir(&entry.name, entry.file_type))
        .map(|entry| entry.name)
        .collect())
}

/// Package directories in a `node_modules`, including `@scope/name` ones.
fn package_dirs(host: &Host, node_modules: &Path) -> Result<Vec<PathBuf>, SourceError> {
    let mut dirs = Vec::new();
    for entry in host.read_dir(node_modules)? {
        if !is_visible_dir(&entry.name, entry.file_type) {
            continue;
        }
        if entry.name.starts_with('@') {
            for scoped in host.read_dir(&entry.path)? {
                if is_visible_dir(&scoped.name, scoped.file_type) {
                    dirs.push(scoped.path);
                }
            }
        } else {
            dirs.push(entry.path);
        }
    }
    Ok(dirs)
}

/// Directories npm and version managers create for their own bookkeeping start with a dot (`.bin`, `.staging`).
fn is_visible_dir(name: &str, file_type: Option<FileType>) -> bool {
    !name.starts_with('.') && file_type == Some(FileType::Dir)
}

/// A package from its `package.json`; one without readable metadata is listed under its directory name.
fn read_package(host: &Host, root: &Root, dir: &Path) -> Result<Option<Package>, SourceError> {
    let manifest = host
        .read_optional(dir.join("package.json"))?
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let dir_name = dir_package_name(&root.dir, dir);
    let name = manifest
        .as_ref()
        .and_then(|m| m["name"].as_str())
        .unwrap_or(&dir_name)
        .to_string();
    if BUNDLED.contains(&name.as_str()) {
        return Ok(None);
    }
    let scope = if dir.starts_with(host.home()) {
        Scope::User
    } else {
        Scope::System
    };
    let mut package = Package::new(ID, format!("{}/{name}", root.slug), name.as_str(), scope);
    if let Some(manifest) = &manifest {
        package.version = manifest["version"].as_str().map(str::to_string);
        package.summary = manifest["description"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        package.commands = commands(&name, &manifest["bin"]);
    }
    package.kind = if package.commands.is_empty() {
        PackageKind::Library
    } else {
        PackageKind::App
    };
    package.reason = InstallReason::Explicit;
    package.origin = Some(root.label.clone());
    package.location = Some(dir.to_path_buf());
    Ok(Some(package))
}

/// `scope/name` relative to `node_modules`, written the way npm does (`@scope/name`).
fn dir_package_name(node_modules: &Path, dir: &Path) -> String {
    dir.strip_prefix(node_modules)
        .unwrap_or(dir)
        .to_string_lossy()
        .into_owned()
}

/// Commands from the `bin` field: a single path linked under the unscoped package name, or a name → path map.
fn commands(name: &str, bin: &Value) -> Vec<String> {
    match bin {
        Value::String(_) => vec![name.rsplit('/').next().unwrap_or(name).to_string()],
        Value::Object(map) => map.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    const NVM: &str = "/home/user/.nvm/versions/node";

    fn manifest(name: &str, version: &str, bin: &str) -> String {
        format!(r#"{{"name": "{name}", "version": "{version}", "description": "About {name}", "bin": {bin}}}"#)
    }

    #[test]
    fn each_node_installation_is_asked_by_its_own_npm_and_one_that_fails_is_a_warning() {
        let fixture = Fixture::new();
        let (v22, v24) = (format!("{NVM}/v22.18.0"), format!("{NVM}/v24.4.1"));
        fixture
            .file(
                &format!("{v22}/lib/node_modules/cowsay/package.json"),
                manifest("cowsay", "1.5.0", r#"{"cowsay": "./cli.js"}"#),
            )
            .file(
                &format!("{v22}/lib/node_modules/is-even/package.json"),
                manifest("is-even", "1.0.0", "{}"),
            )
            .executable(&format!("{v22}/bin/npm"), "#!/usr/bin/env node\n")
            .file(
                &format!("{v24}/lib/node_modules/cowsay/package.json"),
                manifest("cowsay", "1.6.0", r#"{"cowsay": "./cli.js"}"#),
            );
        let real = |path: &str| fixture.host(FakeRunner::new()).real_path(path).display().to_string();
        // cowsay as npm 10 printed it for a prefix with cowsay 1.5.0 (it exits 1 when something is outdated); is-even
        // written for the test, as a package from a folder, which has no registry version.
        let outdated = r#"{
  "cowsay": {"current": "1.5.0", "wanted": "1.6.0", "latest": "1.6.0", "dependent": "global",
             "location": "/tmp/np/lib/node_modules/cowsay"},
  "is-even": {"current": "1.0.0", "wanted": "linked", "latest": "linked", "dependent": "global"}
}"#;
        let runner = FakeRunner::new()
            .respond_with(
                &format!("{} outdated --global --json --prefix {}", real(&format!("{v22}/bin/npm")), real(&v22)),
                housekeeper_core::Output {
                    code: Some(1),
                    stdout: outdated.into(),
                    stderr: String::new(),
                },
            )
            .respond_with(
                &format!("npm outdated --global --json --prefix {}", real(&v24)),
                housekeeper_core::Output {
                    code: Some(1),
                    stdout: r#"{"error": {"code": "EAI_AGAIN", "summary": "request to https://registry.npmjs.org/cowsay failed"}}"#.into(),
                    stderr: String::new(),
                },
            );
        let host = fixture.host(runner);
        let installed = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let checked = Updater::check(&NpmSource, &host, &installed).unwrap();

        let found: Vec<(&str, Option<&str>, &str)> = checked
            .updates
            .iter()
            .map(|update| (update.id.as_str(), update.installed.as_deref(), update.version.as_str()))
            .collect();
        assert_eq!(found, [("nvm-v22.18.0/cowsay", Some("1.5.0"), "1.6.0")]);
        assert_eq!(checked.warnings.len(), 1);
        assert!(checked.warnings[0].contains("v24.4.1"), "{:?}", checked.warnings);
        assert!(checked.warnings[0].contains("request to https://registry.npmjs.org/cowsay failed"));

        let plan = Updater::plan(&NpmSource, &host, &installed, &checked.updates).unwrap();
        assert_eq!(
            plan.steps,
            [Step::run(
                Actor::User,
                [
                    format!("{v22}/bin/npm"),
                    "install".into(),
                    "--global".into(),
                    "--prefix".into(),
                    v22.clone(),
                    "cowsay@1.6.0".into()
                ]
            )]
        );
        assert!(plan.blockers.is_empty());
    }

    #[test]
    fn a_package_installed_for_every_user_cannot_be_updated_as_the_user() {
        let fixture = Fixture::new();
        fixture.file(
            "/usr/lib/node_modules/yarn/package.json",
            manifest("yarn", "1.22.19", r#"{"yarn": "bin/yarn.js"}"#),
        );
        let host = fixture.host(FakeRunner::new());
        let installed = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let update = Update::of(&installed[0], "1.22.22");
        let plan = Updater::plan(&NpmSource, &host, &installed, &[update]).unwrap();
        assert_eq!(plan.blockers.len(), 1, "{:?}", plan.blockers);
        assert!(plan.blockers[0].contains("/usr"));
    }

    fn nvm_fixture() -> Fixture {
        let fixture = Fixture::new();
        let v22 = format!("{NVM}/v22.18.0/lib/node_modules");
        let v24 = format!("{NVM}/v24.4.1/lib/node_modules");
        fixture
            .file(
                &format!("{v22}/typescript/package.json"),
                manifest(
                    "typescript",
                    "5.9.2",
                    r#"{"tsc": "./bin/tsc", "tsserver": "./bin/tsserver"}"#,
                ),
            )
            .file(
                &format!("{v22}/@anthropic-ai/claude-code/package.json"),
                manifest(
                    "@anthropic-ai/claude-code",
                    "2.1.266",
                    r#"{"claude": "bin/claude.exe"}"#,
                ),
            )
            .file(
                &format!("{v22}/@ionic/cli/package.json"),
                manifest("@ionic/cli", "7.2.1", r#""./bin/ionic""#),
            )
            .file(
                &format!("{v22}/npm/package.json"),
                manifest("npm", "10.9.3", r#"{"npm": "bin/npm-cli.js"}"#),
            )
            .file(
                &format!("{v22}/corepack/package.json"),
                manifest("corepack", "0.33.0", r#"{"corepack": "dist/corepack.js"}"#),
            )
            .file(&format!("{v22}/.package-lock.json"), "{}")
            .dir(&format!("{v22}/.bin"))
            .dir(&format!("{v22}/@openai"))
            .file(
                &format!("{v24}/typescript/package.json"),
                manifest("typescript", "5.8.3", r#"{"tsc": "./bin/tsc"}"#),
            )
            .file(
                &format!("{v24}/lodash/package.json"),
                r#"{"name": "lodash", "version": "4.17.21"}"#,
            );
        fixture
    }

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("no package {id}"))
    }

    #[test]
    fn lists_packages_per_node_version_with_unique_ids() {
        let packages = NpmSource
            .inventory(&nvm_fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "nvm-v22.18.0/@anthropic-ai/claude-code",
                "nvm-v22.18.0/@ionic/cli",
                "nvm-v22.18.0/typescript",
                "nvm-v24.4.1/lodash",
                "nvm-v24.4.1/typescript",
            ]
        );
        let ts = find(&packages, "nvm-v22.18.0/typescript");
        assert_eq!(ts.name, "typescript");
        assert_eq!(ts.version.as_deref(), Some("5.9.2"));
        assert_eq!(ts.summary.as_deref(), Some("About typescript"));
        assert_eq!(ts.origin.as_deref(), Some("Node v22.18.0 (nvm)"));
        assert_eq!(ts.scope, Scope::User);
        assert_eq!(ts.reason, InstallReason::Explicit);
        assert_eq!(
            ts.location.as_deref(),
            Some(Path::new(
                "/home/user/.nvm/versions/node/v22.18.0/lib/node_modules/typescript"
            ))
        );
        assert_eq!(
            find(&packages, "nvm-v24.4.1/typescript").version.as_deref(),
            Some("5.8.3")
        );
    }

    #[test]
    fn bin_field_becomes_commands_and_decides_kind() {
        let packages = NpmSource
            .inventory(&nvm_fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ts = find(&packages, "nvm-v22.18.0/typescript");
        assert_eq!(ts.commands, ["tsc", "tsserver"]);
        assert_eq!(ts.kind, PackageKind::App);
        let ionic = find(&packages, "nvm-v22.18.0/@ionic/cli");
        assert_eq!(ionic.name, "@ionic/cli");
        assert_eq!(ionic.commands, ["cli"]);
        let lodash = find(&packages, "nvm-v24.4.1/lodash");
        assert!(lodash.commands.is_empty());
        assert_eq!(lodash.kind, PackageKind::Library);
    }

    #[test]
    fn system_prefix_fnm_and_custom_nvm_dir() {
        let fixture = Fixture::new();
        fixture
            .file(
                "/usr/lib/node_modules/yarn/package.json",
                manifest("yarn", "1.22.22", r#"{"yarn": "bin/yarn.js"}"#),
            )
            .file(
                "/opt/npm/lib/node_modules/pnpm/package.json",
                manifest("pnpm", "10.15.0", r#"{"pnpm": "bin/pnpm.cjs"}"#),
            )
            .file(
                "/home/user/.local/share/fnm/node-versions/v20.19.4/installation/lib/node_modules/eslint/package.json",
                manifest("eslint", "9.34.0", r#"{"eslint": "./bin/eslint.js"}"#),
            )
            .file(
                "/srv/nvm/versions/node/v18.20.8/lib/node_modules/serve/package.json",
                manifest("serve", "14.2.4", r#"{"serve": "build/main.js"}"#),
            );
        let host = fixture.host_with_vars(
            FakeRunner::new(),
            &[("NPM_CONFIG_PREFIX", "/opt/npm"), ("NVM_DIR", "/srv/nvm")],
        );
        let packages = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let yarn = find(&packages, "system/yarn");
        assert_eq!(yarn.scope, Scope::System);
        assert_eq!(yarn.origin.as_deref(), Some("system Node"));
        let pnpm = find(&packages, "prefix/pnpm");
        assert_eq!(pnpm.scope, Scope::System);
        assert_eq!(pnpm.origin.as_deref(), Some("npm prefix /opt/npm"));
        let eslint = find(&packages, "fnm-v20.19.4/eslint");
        assert_eq!(eslint.origin.as_deref(), Some("Node v20.19.4 (fnm)"));
        assert_eq!(eslint.scope, Scope::User);
        assert_eq!(find(&packages, "nvm-v18.20.8/serve").version.as_deref(), Some("14.2.4"));
        assert_eq!(packages.len(), 4);
    }

    #[test]
    fn prefix_pointing_at_a_known_root_is_scanned_once() {
        let fixture = Fixture::new();
        fixture.file(
            "/home/user/.npm-global/lib/node_modules/nodemon/package.json",
            manifest("nodemon", "3.1.10", r#"{"nodemon": "bin/nodemon.js"}"#),
        );
        let prefix = format!("{HOME}/.npm-global");
        let host = fixture.host_with_vars(FakeRunner::new(), &[("NPM_CONFIG_PREFIX", &prefix)]);
        let packages = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["prefix/nodemon"]);
    }

    #[test]
    fn broken_manifest_is_listed_by_directory_name() {
        let fixture = Fixture::new();
        fixture
            .file("/usr/local/lib/node_modules/@acme/tool/package.json", "{ not json")
            .dir("/usr/local/lib/node_modules/half-installed");
        let packages = NpmSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["usr-local/@acme/tool", "usr-local/half-installed"]);
        assert_eq!(packages[0].name, "@acme/tool");
        assert_eq!(packages[0].version, None);
    }

    #[test]
    fn probe_needs_a_global_directory() {
        let empty = Fixture::new();
        assert!(matches!(
            NpmSource.probe(&empty.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        assert_eq!(
            NpmSource.probe(&nvm_fixture().host(FakeRunner::new())),
            Availability::Available { version: None }
        );
    }

    #[test]
    fn removal_uses_the_npm_of_the_packages_own_node() {
        let fixture = nvm_fixture();
        fixture.executable(&format!("{NVM}/v22.18.0/bin/npm"), "");
        let host = fixture.host(FakeRunner::new());
        let packages = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(
            &NpmSource,
            &host,
            find(&packages, "nvm-v22.18.0/@anthropic-ai/claude-code"),
        )
        .unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert!(plan.blockers.is_empty());
        assert_eq!(
            plan.steps,
            [Step::run(
                Actor::User,
                [
                    "/home/user/.nvm/versions/node/v22.18.0/bin/npm",
                    "uninstall",
                    "--global",
                    "--prefix",
                    "/home/user/.nvm/versions/node/v22.18.0",
                    "@anthropic-ai/claude-code",
                ]
            )]
        );
        let lodash = Remover::plan(&NpmSource, &host, find(&packages, "nvm-v24.4.1/lodash")).unwrap();
        assert_eq!(
            lodash.steps,
            [Step::run(
                Actor::User,
                [
                    "npm",
                    "uninstall",
                    "--global",
                    "--prefix",
                    "/home/user/.nvm/versions/node/v24.4.1",
                    "lodash"
                ]
            )]
        );
    }

    #[test]
    fn removing_a_system_package_is_blocked() {
        let fixture = Fixture::new();
        fixture
            .file(
                "/usr/lib/node_modules/yarn/package.json",
                manifest("yarn", "1.22.22", r#"{"yarn": "bin/yarn.js"}"#),
            )
            .executable("/usr/bin/npm", "");
        let host = fixture.host(FakeRunner::new());
        let packages = NpmSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(&NpmSource, &host, find(&packages, "system/yarn")).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert!(plan.steps.is_empty());
        assert_eq!(plan.blockers.len(), 1);
        assert!(plan.blockers[0].contains("under /usr"));
        assert!(NpmSource.remover().is_some());
    }
}
