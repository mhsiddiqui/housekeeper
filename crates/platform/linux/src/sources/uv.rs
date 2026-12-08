//! Python tools installed with `uv tool install`, read from each tool's `uv-receipt.toml` and venv; their updates are
//! looked up on PyPI (D61) and installed with `uv tool upgrade`.

use std::path::{Path, PathBuf};

use housekeeper_core::SourceCache;
use housekeeper_core::text::key_values;
use housekeeper_core::{
    Actor, Availability, Checked, FileType, Host, InstallReason, Package, PackageKind, RemovalPlan, Remover,
    ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, Updater,
};
use serde::Deserialize;

use crate::provider::{Context, LinuxSource, register};
use crate::published::{Lookups, pypi};
use crate::python::{normalize_name, site_packages, split_dist_info};

pub const ID: SourceId = SourceId::new("uv");

pub struct UvToolSource;

impl LinuxSource for UvToolSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(UvToolSource);

impl Source for UvToolSource {
    /// `~/.cache/uv`, or where `UV_CACHE_DIR` puts uv's cache: the wheels and sources it downloaded and built.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        let cache = host
            .var("UV_CACHE_DIR")
            .filter(|dir| dir.starts_with('/'))
            .map_or_else(|| host.cache_home().join("uv"), PathBuf::from);
        vec![SourceCache {
            id: "uv".into(),
            label: "uv's cache".into(),
            folders: vec![cache],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("uv", "uv tools", SourceKind::Language).evidence("its `uv-receipt.toml`")
    }

    fn probe(&self, host: &Host) -> Availability {
        if host.is_dir(tools_dir(host)) {
            Availability::Available { version: None }
        } else {
            Availability::unavailable("no uv tools directory found")
        }
    }

    fn install_roots(&self, host: &Host) -> Vec<PathBuf> {
        vec![tools_dir(host)]
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let mut packages = Vec::new();
        for entry in host.read_dir(tools_dir(host))? {
            if entry.file_type == Some(FileType::Dir) && !entry.name.starts_with('.') {
                packages.push(read_tool(host, &entry.name, &entry.path)?);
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

/// Each tool's package looked up on PyPI, the index uv installs from unless told otherwise (D61). Tools from
/// elsewhere (a Git repository, a URL, a folder) are left out with a warning, as are tools pinned to one version, which
/// `uv tool upgrade` keeps where they are.
impl Updater for UvToolSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut lookups = Lookups::default();
        for package in installed {
            let (Some(version), Some(dir)) = (&package.version, &package.location) else {
                continue;
            };
            let receipt = receipt(host, dir)?;
            let requirement = receipt.as_ref().and_then(|r| main_requirement(r, &package.id));
            if let Some(from) = requirement.and_then(Requirement::elsewhere) {
                lookups.warn(format!(
                    "{} comes from {from}, not PyPI, so it is not checked",
                    package.name
                ));
                continue;
            }
            if let Some(pin) = requirement
                .and_then(Requirement::specifier)
                .filter(|s| s.starts_with("=="))
            {
                lookups.warn(format!(
                    "{} is pinned ({pin}), which `uv tool upgrade` keeps, so it is not checked",
                    package.name
                ));
                continue;
            }
            lookups.found(package, version, pypi(host, &package.name));
        }
        lookups.finish()
    }

    /// `uv tool upgrade` with the chosen tools, as the user. uv keeps each tool within the requirement it was
    /// installed with, which the plan says.
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let ids: Vec<String> = updates.iter().map(|update| update.id.clone()).collect();
        let argv = ["uv", "tool", "upgrade"].map(String::from).into_iter().chain(ids);
        let mut plan = UpdatePlan::new(updates, vec![Step::run(Actor::User, argv)]);
        for update in updates {
            let Some(dir) = installed
                .iter()
                .find(|package| package.id == update.id)
                .and_then(|package| package.location.as_ref())
            else {
                continue;
            };
            let receipt = receipt(host, dir)?;
            if let Some(spec) = receipt
                .as_ref()
                .and_then(|r| main_requirement(r, &update.id))
                .and_then(Requirement::specifier)
            {
                plan.cautions.push(format!(
                    "uv keeps {} within `{spec}`, the requirement it was installed with",
                    update.name
                ));
            }
        }
        Ok(plan)
    }
}

/// `uv tool uninstall` with the tool's name, which is the name of its directory and the package's id.
impl Remover for UvToolSource {
    fn plan(&self, _: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, ["uv", "tool", "uninstall", package.id.as_str()])],
        ))
    }
}

/// `$UV_TOOL_DIR`, defaulting to `$XDG_DATA_HOME/uv/tools`.
fn tools_dir(host: &Host) -> PathBuf {
    match host.var("UV_TOOL_DIR").filter(|dir| dir.starts_with('/')) {
        Some(dir) => PathBuf::from(dir),
        None => host.data_home().join("uv/tools"),
    }
}

#[derive(Deserialize)]
struct Receipt {
    tool: Tool,
}

#[derive(Deserialize)]
struct Tool {
    /// The tool's own package and any `--with` extras.
    #[serde(default)]
    requirements: Vec<Requirement>,
    #[serde(default)]
    entrypoints: Vec<Entrypoint>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Requirement {
    Table {
        name: String,
        #[serde(default)]
        specifier: Option<String>,
        #[serde(default)]
        git: Option<String>,
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        directory: Option<String>,
        #[serde(default)]
        editable: Option<String>,
    },
    Specifier(String),
}

impl Requirement {
    fn name(&self) -> &str {
        match self {
            Self::Table { name, .. } => name,
            Self::Specifier(spec) => &spec[..name_end(spec)],
        }
    }

    /// The version requirement (`>=0.6`, `==1.2`), if any.
    fn specifier(&self) -> Option<&str> {
        let spec = match self {
            Self::Table { specifier, .. } => specifier.as_deref()?,
            Self::Specifier(spec) => &spec[name_end(spec)..],
        };
        Some(spec.trim()).filter(|spec| !spec.is_empty() && !spec.starts_with('@'))
    }

    /// Where the package comes from when not from an index: a Git repository, a URL, a folder.
    fn elsewhere(&self) -> Option<&str> {
        match self {
            Self::Table {
                git,
                url,
                path,
                directory,
                editable,
                ..
            } => [git, url, path, directory, editable]
                .into_iter()
                .find_map(|place| place.as_deref()),
            // PEP 508's direct reference: `name @ git+https://…`.
            Self::Specifier(spec) => spec.split_once('@').map(|(_, place)| place.trim()),
        }
    }
}

/// Where a requirement's package name ends.
fn name_end(spec: &str) -> usize {
    spec.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(spec.len())
}

#[derive(Deserialize)]
struct Entrypoint {
    name: String,
}

/// The tool's receipt; `None` when it is missing or cannot be read as one.
fn receipt(host: &Host, dir: &Path) -> Result<Option<Receipt>, SourceError> {
    Ok(host
        .read_optional(dir.join("uv-receipt.toml"))?
        .and_then(|text| toml::from_str::<Receipt>(&text).ok()))
}

/// The requirement of the tool's own package: the one named like its directory, else the first.
fn main_requirement<'r>(receipt: &'r Receipt, dir_name: &str) -> Option<&'r Requirement> {
    let normalized = normalize_name(dir_name);
    let requirements = &receipt.tool.requirements;
    requirements
        .iter()
        .find(|req| normalize_name(req.name()) == normalized)
        .or(requirements.first())
}

/// The tool directory is named after its package; a missing or broken receipt leaves only that.
fn read_tool(host: &Host, dir_name: &str, dir: &Path) -> Result<Package, SourceError> {
    let receipt = receipt(host, dir)?;
    let name = receipt
        .as_ref()
        .and_then(|r| main_requirement(r, dir_name))
        .map_or(dir_name, Requirement::name);
    let mut package = Package::new(ID, dir_name, name, Scope::User);
    package.version = installed_version(host, dir, &normalize_name(name))?;
    package.commands = receipt
        .map(|r| r.tool.entrypoints.into_iter().map(|e| e.name).collect())
        .unwrap_or_default();
    package.kind = if package.commands.is_empty() {
        PackageKind::Unknown
    } else {
        PackageKind::App
    };
    package.reason = InstallReason::Explicit;
    package.origin = host
        .read_optional(dir.join("pyvenv.cfg"))?
        .and_then(|cfg| {
            key_values(&cfg)
                .find(|(key, _)| *key == "version_info")
                .map(|(_, value)| value)
        })
        .map(|version| format!("Python {version}"));
    package.location = Some(dir.to_path_buf());
    Ok(package)
}

/// Version from the package's `.dist-info` directory in the tool's venv.
fn installed_version(host: &Host, venv: &Path, normalized: &str) -> Result<Option<String>, SourceError> {
    for (_, site) in site_packages(host, venv)? {
        for entry in host.read_dir(&site)? {
            if let Some((name, version)) = split_dist_info(&entry.name) {
                if normalize_name(name) == normalized {
                    return Ok(Some(version.to_string()));
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, FakeWeb, Fixture};

    const TOOLS: &str = "/home/user/.local/share/uv/tools";

    const GRAPHIFYY_RECEIPT: &str = r#"[tool]
requirements = [{ name = "graphifyy" }]
entrypoints = [
    { name = "graphify", install-path = "/home/user/.local/bin/graphify", from = "graphifyy" },
    { name = "graphify-mcp", install-path = "/home/user/.local/bin/graphify-mcp", from = "graphifyy" },
]
"#;

    const RUAMEL_RECEIPT: &str = r#"[tool]
requirements = [
    { name = "mypy-extensions" },
    { name = "Ruamel.Yaml.Cmd", specifier = ">=0.6" },
]
python = "3.12"
entrypoints = [
    { name = "yaml", install-path = "/home/user/.local/bin/yaml", from = "ruamel-yaml-cmd" },
]

[tool.options]
exclude-newer-package = {}
"#;

    const PYVENV: &str = "home = /home/user/.local/share/uv/python/cpython-3.13-linux-x86_64-gnu/bin\n\
implementation = CPython\nuv = 0.11.9\nversion_info = 3.13.13\ninclude-system-site-packages = false\n";

    fn fixture() -> Fixture {
        let fixture = Fixture::new();
        fixture
            .file(&format!("{TOOLS}/graphifyy/uv-receipt.toml"), GRAPHIFYY_RECEIPT)
            .file(&format!("{TOOLS}/graphifyy/pyvenv.cfg"), PYVENV)
            .dir(&format!("{TOOLS}/graphifyy/lib/python3.13/site-packages/graphify"))
            .dir(&format!(
                "{TOOLS}/graphifyy/lib/python3.13/site-packages/graphifyy-0.9.100.dist-info"
            ))
            .dir(&format!(
                "{TOOLS}/graphifyy/lib/python3.13/site-packages/networkx-3.5.dist-info"
            ))
            .file(&format!("{TOOLS}/ruamel-yaml-cmd/uv-receipt.toml"), RUAMEL_RECEIPT)
            .dir(&format!(
                "{TOOLS}/ruamel-yaml-cmd/lib/python3.12/site-packages/mypy_extensions-1.1.0.dist-info"
            ))
            .dir(&format!(
                "{TOOLS}/ruamel-yaml-cmd/lib/python3.12/site-packages/ruamel.yaml.cmd-0.6.5.dist-info"
            ))
            .file(&format!("{TOOLS}/.lock"), "");
        fixture
    }

    #[test]
    fn reads_receipts_and_venv_versions() {
        let packages = UvToolSource
            .inventory(&fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["graphifyy", "ruamel-yaml-cmd"]);

        let graphifyy = &packages[0];
        assert_eq!(graphifyy.name, "graphifyy");
        assert_eq!(graphifyy.version.as_deref(), Some("0.9.100"));
        assert_eq!(graphifyy.commands, ["graphify", "graphify-mcp"]);
        assert_eq!(graphifyy.kind, PackageKind::App);
        assert_eq!(graphifyy.reason, InstallReason::Explicit);
        assert_eq!(graphifyy.scope, Scope::User);
        assert_eq!(graphifyy.origin.as_deref(), Some("Python 3.13.13"));
        assert_eq!(
            graphifyy.location.as_deref(),
            Some(Path::new(TOOLS).join("graphifyy").as_path())
        );
    }

    #[test]
    fn main_requirement_is_matched_by_normalized_name() {
        let packages = UvToolSource
            .inventory(&fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ruamel = &packages[1];
        assert_eq!(ruamel.name, "Ruamel.Yaml.Cmd");
        assert_eq!(ruamel.version.as_deref(), Some("0.6.5"));
        assert_eq!(ruamel.commands, ["yaml"]);
        assert_eq!(ruamel.origin, None);
    }

    #[test]
    fn tool_dir_override_and_broken_receipt() {
        let fixture = Fixture::new();
        fixture
            .file("/opt/uv-tools/ruff/uv-receipt.toml", "[tool\nrequirements = ")
            .dir("/opt/uv-tools/ruff/lib/python3.12/site-packages/ruff-0.12.11.dist-info")
            .file(&format!("{TOOLS}/graphifyy/uv-receipt.toml"), GRAPHIFYY_RECEIPT);
        let host = fixture.host_with_vars(FakeRunner::new(), &[("UV_TOOL_DIR", "/opt/uv-tools")]);
        let packages = UvToolSource.inventory(&host, &ScanContext::default()).unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].id, "ruff");
        assert_eq!(packages[0].version.as_deref(), Some("0.12.11"));
        assert!(packages[0].commands.is_empty());
        assert_eq!(packages[0].kind, PackageKind::Unknown);
    }

    #[test]
    fn plain_string_requirements() {
        let receipt: Receipt = toml::from_str("[tool]\nrequirements = [\"black[d]>=24.1\"]\n").unwrap();
        assert_eq!(receipt.tool.requirements[0].name(), "black");
    }

    #[test]
    fn probe_needs_the_tools_directory() {
        assert!(matches!(
            UvToolSource.probe(&Fixture::new().host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        assert_eq!(
            UvToolSource.probe(&fixture().host(FakeRunner::new())),
            Availability::Available { version: None }
        );
    }

    #[test]
    fn removal_uninstalls_the_tool_by_its_directory_name() {
        let fixture = fixture();
        let host = fixture.host(FakeRunner::new());
        let packages = UvToolSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(&UvToolSource, &host, &packages[1]).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert_eq!(
            plan.steps,
            [Step::run(Actor::User, ["uv", "tool", "uninstall", "ruamel-yaml-cmd"])]
        );
        assert!(UvToolSource.remover().is_some());
    }

    #[test]
    fn tools_from_pypi_are_checked_there_and_upgraded_within_their_requirement() {
        let fixture = fixture();
        // A tool from a Git repository, as `uv tool install git+https://…` records it.
        fixture
            .file(
                &format!("{TOOLS}/rmux/uv-receipt.toml"),
                "[tool]\nrequirements = [{ name = \"rmux\", git = \"https://github.com/example/rmux\" }]\n",
            )
            .dir(&format!(
                "{TOOLS}/rmux/lib/python3.13/site-packages/rmux-0.1.0.dist-info"
            ));
        let web = FakeWeb::new()
            .respond(
                "https://pypi.org/pypi/graphifyy/json",
                "{\"info\": {\"version\": \"0.9.100\"}}",
            )
            .respond(
                "https://pypi.org/pypi/ruamel-yaml-cmd/json",
                "{\"info\": {\"version\": \"0.6.7\"}}",
            );
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let installed = UvToolSource.inventory(&host, &ScanContext::default()).unwrap();
        let checked = UvToolSource.check(&host, &installed).unwrap();
        let found: Vec<_> = checked
            .updates
            .iter()
            .map(|u| (u.id.as_str(), u.installed.as_deref(), u.version.as_str()))
            .collect();
        assert_eq!(found, [("ruamel-yaml-cmd", Some("0.6.5"), "0.6.7")]);
        assert_eq!(
            checked.warnings,
            ["rmux comes from https://github.com/example/rmux, not PyPI, so it is not checked"]
        );

        let plan = Updater::plan(&UvToolSource, &host, &installed, &checked.updates).unwrap();
        assert_eq!(
            plan.steps,
            [Step::run(Actor::User, ["uv", "tool", "upgrade", "ruamel-yaml-cmd"])]
        );
        assert_eq!(
            plan.cautions,
            ["uv keeps Ruamel.Yaml.Cmd within `>=0.6`, the requirement it was installed with"]
        );
    }
}
