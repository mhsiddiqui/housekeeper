//! Python apps installed with pipx, read from each venv's `pipx_metadata.json`; their updates are looked up on PyPI
//! (D61) and installed with `pipx upgrade`.

use std::path::{Path, PathBuf};

use housekeeper_core::SourceCache;
use housekeeper_core::{
    Actor, Availability, Checked, FileType, Host, InstallReason, Package, PackageKind, RemovalPlan, Remover,
    ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, Updater,
};
use serde::Deserialize;

use crate::provider::{Context, LinuxSource, register};
use crate::published::{Lookups, pypi};

pub const ID: SourceId = SourceId::new("pipx");

pub struct PipxSource;

impl LinuxSource for PipxSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(PipxSource);

impl Source for PipxSource {
    /// `~/.cache/pipx`: the virtual environments pipx makes to run a package without installing it.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        vec![SourceCache {
            id: "pipx".into(),
            label: "pipx's cache".into(),
            folders: vec![host.cache_home().join("pipx")],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("pipx", "pipx", SourceKind::Language).evidence("its venv's `pipx_metadata.json`")
    }

    fn probe(&self, host: &Host) -> Availability {
        if host.is_dir(venvs_dir(host)) {
            Availability::Available { version: None }
        } else {
            Availability::unavailable("no pipx venvs directory found")
        }
    }

    fn install_roots(&self, host: &Host) -> Vec<PathBuf> {
        vec![venvs_dir(host)]
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let mut packages = Vec::new();
        for entry in host.read_dir(venvs_dir(host))? {
            if entry.file_type != Some(FileType::Dir) || entry.name.starts_with('.') {
                continue;
            }
            let metadata = metadata(host, &entry.path)?;
            packages.push(to_package(&entry.name, &entry.path, metadata));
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

/// Each app's package looked up on PyPI (D61). Apps installed from elsewhere (a Git repository, a URL, a folder, or
/// another index given to pip) are left out with a warning, as are apps `pipx pin` keeps at their version. An app
/// installed as `name==version` is not pinned: `pipx upgrade` takes it to the newest release.
impl Updater for PipxSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut lookups = Lookups::default();
        for package in installed {
            let (Some(version), Some(dir)) = (&package.version, &package.location) else {
                continue;
            };
            if let Some(main) = metadata(host, dir)?.map(|metadata| metadata.main_package) {
                let spec = main.package_or_url.as_deref().unwrap_or_default();
                let elsewhere = ["://", "git+", "file:"].iter().any(|mark| spec.contains(mark))
                    || spec.starts_with(['/', '.', '~'])
                    || main.pip_args.iter().any(|arg| arg == "--editable" || arg == "-e");
                let other_index = main
                    .pip_args
                    .iter()
                    .any(|arg| arg == "-i" || arg.starts_with("--index-url") || arg.starts_with("--extra-index-url"));
                if elsewhere || other_index {
                    let from = if elsewhere { spec } else { "another index" };
                    // The venv's name, which tells `black@24` from `black`.
                    lookups.warn(format!(
                        "{} comes from {from}, not PyPI, so it is not checked",
                        package.id
                    ));
                    continue;
                }
                if main.pinned {
                    lookups.warn(format!(
                        "{} is pinned, which `pipx upgrade` keeps, so it is not checked",
                        package.id
                    ));
                    continue;
                }
            }
            lookups.found(package, version, pypi(host, &package.name));
        }
        lookups.finish()
    }

    /// `pipx upgrade <venv>` for each chosen app, as the user.
    fn plan(&self, _: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let steps = updates
            .iter()
            .map(|update| Step::run(Actor::User, ["pipx", "upgrade", update.id.as_str()]))
            .collect();
        Ok(UpdatePlan::new(updates, steps))
    }
}

/// `pipx uninstall` with the venv name, which is the package's id.
impl Remover for PipxSource {
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, ["pipx", "uninstall", package.id.as_str()])],
        ))
    }
}

/// `$PIPX_HOME`, else the XDG location pipx 1.3+ uses, else the legacy `~/.local/pipx`.
fn venvs_dir(host: &Host) -> PathBuf {
    let home = match host.var("PIPX_HOME").filter(|dir| dir.starts_with('/')) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let xdg = host.data_home().join("pipx");
            if host.is_dir(&xdg) {
                xdg
            } else {
                host.home().join(".local/pipx")
            }
        }
    };
    home.join("venvs")
}

/// The venv's metadata; `None` when it is missing or cannot be read as pipx's.
fn metadata(host: &Host, venv: &Path) -> Result<Option<Metadata>, SourceError> {
    Ok(host
        .read_optional(venv.join("pipx_metadata.json"))?
        .and_then(|text| serde_json::from_str::<Metadata>(&text).ok()))
}

#[derive(Deserialize)]
struct Metadata {
    main_package: MainPackage,
    python_version: Option<String>,
}

#[derive(Deserialize)]
struct MainPackage {
    package: String,
    package_version: Option<String>,
    #[serde(default)]
    apps: Vec<String>,
    #[serde(default)]
    apps_of_dependencies: Vec<String>,
    #[serde(default)]
    include_dependencies: bool,
    /// Appended to the venv and every exposed command (`pipx install --suffix`).
    #[serde(default)]
    suffix: String,
    /// What was installed: a name with an optional version (`black==24.1.0`), a URL or a folder.
    #[serde(default)]
    package_or_url: Option<String>,
    /// What pip was told besides (`--index-url …`, `--editable`).
    #[serde(default)]
    pip_args: Vec<String>,
    /// `pipx pin` keeps it at this version.
    #[serde(default)]
    pinned: bool,
}

/// The venv name is the handle pipx acts on; without readable metadata it is all we know.
fn to_package(venv: &str, dir: &Path, metadata: Option<Metadata>) -> Package {
    let name = metadata.as_ref().map_or(venv, |m| m.main_package.package.as_str());
    let mut package = Package::new(ID, venv, name, Scope::User);
    if let Some(Metadata {
        main_package: main,
        python_version,
    }) = metadata
    {
        package.version = main.package_version;
        package.origin = python_version;
        let dependency_apps = main.apps_of_dependencies.iter().filter(|_| main.include_dependencies);
        package.commands = main
            .apps
            .iter()
            .chain(dependency_apps)
            .map(|app| format!("{app}{}", main.suffix))
            .collect();
    }
    package.kind = if package.commands.is_empty() {
        PackageKind::Unknown
    } else {
        PackageKind::App
    };
    package.reason = InstallReason::Explicit;
    package.location = Some(dir.to_path_buf());
    package
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, FakeWeb, Fixture};

    const VENVS: &str = "/home/user/.local/share/pipx/venvs";

    /// Trimmed from a real pipx 1.7 venv.
    const ACTIVITY_SIM: &str = r#"{
    "injected_packages": {},
    "main_package": {
        "app_paths": [{"__Path__": "/home/user/.local/share/pipx/venvs/activity-sim/bin/activity-sim", "__type__": "Path"}],
        "apps": ["activity-sim"],
        "apps_of_dependencies": ["typer", "markdown-it", "pygmentize"],
        "include_apps": true,
        "include_dependencies": false,
        "package": "activity-sim",
        "package_or_url": "/home/user/Projects/activity-sim",
        "package_version": "0.1.0",
        "pinned": false,
        "pip_args": ["--editable"],
        "suffix": ""
    },
    "pipx_metadata_version": "0.5",
    "python_version": "Python 3.14.4",
    "source_interpreter": {"__Path__": "/usr/bin/python3.14", "__type__": "Path"},
    "venv_args": []
}"#;

    const BLACK_SUFFIXED: &str = r#"{
    "injected_packages": {"click": {"package": "click"}},
    "main_package": {
        "apps": ["black", "blackd"],
        "apps_of_dependencies": ["dmypy"],
        "include_dependencies": true,
        "package": "black",
        "package_version": "24.8.0",
        "suffix": "@24"
    },
    "pipx_metadata_version": "0.5",
    "python_version": "Python 3.11.5"
}"#;

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn reads_venv_metadata() {
        let fixture = Fixture::new();
        fixture
            .file(&format!("{VENVS}/activity-sim/pipx_metadata.json"), ACTIVITY_SIM)
            .file(&format!("{VENVS}/black@24/pipx_metadata.json"), BLACK_SUFFIXED);
        let packages = PipxSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        assert_eq!(packages.len(), 2);

        let sim = find(&packages, "activity-sim");
        assert_eq!(sim.name, "activity-sim");
        assert_eq!(sim.version.as_deref(), Some("0.1.0"));
        assert_eq!(sim.origin.as_deref(), Some("Python 3.14.4"));
        assert_eq!(sim.commands, ["activity-sim"]);
        assert_eq!(sim.kind, PackageKind::App);
        assert_eq!(sim.reason, InstallReason::Explicit);
        assert_eq!(sim.scope, Scope::User);
        assert_eq!(
            sim.location.as_deref(),
            Some(Path::new(VENVS).join("activity-sim").as_path())
        );

        let black = find(&packages, "black@24");
        assert_eq!(black.name, "black");
        assert_eq!(black.commands, ["black@24", "blackd@24", "dmypy@24"]);
    }

    #[test]
    fn pipx_home_overrides_and_legacy_location() {
        let fixture = Fixture::new();
        fixture
            .file("/opt/pipx/venvs/activity-sim/pipx_metadata.json", ACTIVITY_SIM)
            .file(
                "/home/user/.local/pipx/venvs/black@24/pipx_metadata.json",
                BLACK_SUFFIXED,
            );
        let host = fixture.host_with_vars(FakeRunner::new(), &[("PIPX_HOME", "/opt/pipx")]);
        let ids: Vec<_> = PipxSource
            .inventory(&host, &ScanContext::default())
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, ["activity-sim"]);

        let legacy: Vec<_> = PipxSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(legacy, ["black@24"]);
    }

    #[test]
    fn venv_with_broken_metadata_is_still_listed() {
        let fixture = Fixture::new();
        fixture
            .file(&format!("{VENVS}/httpie/pipx_metadata.json"), "{\"main_package\": ")
            .dir(&format!("{VENVS}/ruff/bin"));
        let packages = PipxSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["httpie", "ruff"]);
        assert_eq!(packages[0].name, "httpie");
        assert_eq!(packages[0].version, None);
        assert_eq!(packages[0].kind, PackageKind::Unknown);
    }

    #[test]
    fn probe_needs_the_venvs_directory() {
        let fixture = Fixture::new();
        assert!(matches!(
            PipxSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        fixture.dir(VENVS);
        assert_eq!(
            PipxSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Available { version: None }
        );
    }

    #[test]
    fn removal_uninstalls_the_venv_by_name() {
        let fixture = Fixture::new();
        fixture.file(&format!("{VENVS}/black@24/pipx_metadata.json"), BLACK_SUFFIXED);
        let host = fixture.host(FakeRunner::new());
        let packages = PipxSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(&PipxSource, &host, find(&packages, "black@24")).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert_eq!(plan.steps, [Step::run(Actor::User, ["pipx", "uninstall", "black@24"])]);
        assert!(PipxSource.remover().is_some());
    }

    #[test]
    fn apps_from_pypi_are_checked_there_and_pinned_or_local_ones_are_not() {
        let fixture = Fixture::new();
        let pinned = BLACK_SUFFIXED.replace("\"suffix\": \"@24\"", "\"suffix\": \"\", \"pinned\": true");
        // Installed as `black==24.8.0`, which `pipx upgrade` does not keep to (seen with Ubuntu 24.04's pipx).
        let exact = BLACK_SUFFIXED.replace(
            "\"package\": \"black\",",
            "\"package\": \"black\", \"package_or_url\": \"black==24.8.0\",",
        );
        fixture
            .file(&format!("{VENVS}/activity-sim/pipx_metadata.json"), ACTIVITY_SIM)
            .file(&format!("{VENVS}/black@24/pipx_metadata.json"), &exact)
            .file(&format!("{VENVS}/black/pipx_metadata.json"), &pinned);
        let web = FakeWeb::new().respond(
            "https://pypi.org/pypi/black/json",
            "{\"info\": {\"version\": \"26.10.1\"}}",
        );
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let installed = PipxSource.inventory(&host, &ScanContext::default()).unwrap();
        let checked = PipxSource.check(&host, &installed).unwrap();
        let found: Vec<_> = checked
            .updates
            .iter()
            .map(|u| (u.id.as_str(), u.version.as_str()))
            .collect();
        assert_eq!(found, [("black@24", "26.10.1")]);
        assert_eq!(
            checked.warnings,
            [
                "activity-sim comes from /home/user/Projects/activity-sim, not PyPI, so it is not checked",
                "black is pinned, which `pipx upgrade` keeps, so it is not checked",
            ]
        );
        let plan = Updater::plan(&PipxSource, &host, &installed, &checked.updates).unwrap();
        assert_eq!(plan.steps, [Step::run(Actor::User, ["pipx", "upgrade", "black@24"])]);
    }
}
