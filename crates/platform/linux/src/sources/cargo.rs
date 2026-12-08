//! Rust programs installed with `cargo install`, read from cargo's install tracking files; updates of crates from
//! crates.io are looked up in its index (D61) and installed with `cargo install`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use housekeeper_core::SourceCache;
use housekeeper_core::{
    Actor, Availability, Checked, FileList, Host, InstallReason, Package, PackageKind, RemovalPlan, Remover,
    ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, Updater,
};
use serde::Deserialize;

use crate::provider::{Context, LinuxSource, register};
use crate::published::{Lookups, crates_io};

pub const ID: SourceId = SourceId::new("cargo");

const CRATES_IO: [&str; 2] = [
    "registry+https://github.com/rust-lang/crates.io-index",
    "sparse+https://index.crates.io/",
];

pub struct CargoSource;

impl LinuxSource for CargoSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(CargoSource);

impl Source for CargoSource {
    /// The crates cargo downloaded (`registry/cache`), unpacked (`registry/src`) and fetched from git (`git`).
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        let home = cargo_home(host);
        vec![SourceCache {
            id: "cargo".into(),
            label: "cargo's downloaded crates".into(),
            folders: ["registry/cache", "registry/src", "git/db", "git/checkouts"]
                .into_iter()
                .map(|folder| home.join(folder))
                .collect(),
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("cargo", "cargo install", SourceKind::Language)
            .evidence("cargo's install tracking file (`.crates2.json`, or `.crates.toml`)")
    }

    fn probe(&self, host: &Host) -> Availability {
        if host.is_dir(cargo_home(host)) {
            Availability::Available { version: None }
        } else {
            Availability::unavailable("no cargo home directory found")
        }
    }

    fn install_roots(&self, host: &Host) -> Vec<PathBuf> {
        vec![cargo_home(host)]
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let home = cargo_home(host);
        let installs = if let Some(json) = host.read_optional(home.join(".crates2.json"))? {
            parse_crates2(&json)?
        } else if let Some(toml) = host.read_optional(home.join(".crates.toml"))? {
            parse_crates_v1(&toml)?
        } else {
            return Ok(Vec::new());
        };
        let bin = home.join("bin");
        let scope = if bin.starts_with(host.home()) {
            Scope::User
        } else {
            Scope::System
        };
        installs
            .into_iter()
            .map(|(key, bins)| {
                let (name, version, source) = split_key(&key)?;
                let mut package = Package::new(ID, name, name, scope);
                package.version = Some(version.to_string());
                package.origin = Some(origin(source));
                package.location = Some(bin.clone());
                package.commands = bins;
                package.kind = PackageKind::App;
                package.reason = InstallReason::Explicit;
                Ok(package)
            })
            .collect()
    }

    fn file_list(&self) -> Option<&dyn FileList> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// Every cargo package shares `<cargo home>/bin`, so its files are exactly its own binaries there.
impl FileList for CargoSource {
    fn files(&self, host: &Host, package: &Package) -> Result<Vec<PathBuf>, SourceError> {
        let bin = cargo_home(host).join("bin");
        Ok(package.commands.iter().map(|command| bin.join(command)).collect())
    }
}

/// `cargo uninstall --root <cargo home>`, run by the cargo in that home when it has one (rustup puts it there).
impl Remover for CargoSource {
    fn plan(&self, host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let home = cargo_home(host);
        if package.scope == Scope::System {
            return Ok(RemovalPlan::new(Tier::PackageManager, Vec::new()).blocked(format!(
                "installed under {}, outside your home folder; removing it needs root, which Housekeeper's helper \
                 only uses for the system's package tool (D25)",
                home.display()
            )));
        }
        let argv = [
            cargo(host),
            "uninstall".to_string(),
            "--root".to_string(),
            home.display().to_string(),
            package.name.clone(),
        ];
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, argv)],
        ))
    }
}

/// Crates from crates.io looked up in its index (D61); crates from a Git repository, a folder or another registry are
/// left out with a warning.
impl Updater for CargoSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut lookups = Lookups::default();
        for package in installed {
            let Some(version) = &package.version else {
                continue;
            };
            match package.origin.as_deref() {
                Some("crates.io") => lookups.found(package, version, crates_io(host, &package.name)),
                from => lookups.warn(format!(
                    "{} comes from {}, not crates.io, so it is not checked",
                    package.name,
                    from.unwrap_or("an unknown place")
                )),
            }
        }
        lookups.finish()
    }

    /// `cargo install --root <cargo home> <crate>` for each chosen crate, as the user, with the features and profile
    /// cargo recorded it was built with, so the new build matches the old. Cargo builds from source, which takes a
    /// while; a crate installed outside the home folder needs root, which the helper does not lend to cargo (D25).
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let home = cargo_home(host);
        let builds = match host.read_optional(home.join(".crates2.json"))? {
            Some(json) => parse_crates2_builds(&json)?,
            None => BTreeMap::new(),
        };
        let mut steps = Vec::new();
        let mut blockers = Vec::new();
        for update in updates {
            let system = installed
                .iter()
                .any(|package| package.id == update.id && package.scope == Scope::System);
            if system {
                blockers.push(format!(
                    "{} is installed under {}, outside your home folder; updating it needs root, which Housekeeper's \
                     helper only uses for the system's package tool (D25)",
                    update.name,
                    home.display()
                ));
                continue;
            }
            let mut argv = vec![
                cargo(host),
                "install".to_string(),
                "--root".to_string(),
                home.display().to_string(),
                update.name.clone(),
            ];
            if let Some(build) = builds.get(&update.name) {
                argv.extend(build.flags());
            }
            steps.push(Step::run(Actor::User, argv));
        }
        let mut plan = UpdatePlan::new(updates, steps);
        plan.blockers = blockers;
        plan.cautions
            .push("cargo builds each crate from source, which can take minutes".to_string());
        Ok(plan)
    }
}

/// The cargo in the cargo home when it has one (rustup puts it there), else the one on the `PATH`.
fn cargo(host: &Host) -> String {
    let own_cargo = cargo_home(host).join("bin/cargo");
    if host.exists(&own_cargo) {
        own_cargo.display().to_string()
    } else {
        "cargo".to_string()
    }
}

/// `$CARGO_HOME`, defaulting to `~/.cargo`.
fn cargo_home(host: &Host) -> PathBuf {
    host.dir_from_var("CARGO_HOME", ".cargo")
}

#[derive(Deserialize)]
struct Crates2 {
    #[serde(default)]
    installs: BTreeMap<String, Install>,
}

#[derive(Deserialize)]
struct Install {
    #[serde(default)]
    bins: Vec<String>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    all_features: bool,
    #[serde(default)]
    no_default_features: bool,
    #[serde(default)]
    profile: Option<String>,
}

impl Install {
    /// The `cargo install` flags that build it again the way it was built.
    fn flags(&self) -> Vec<String> {
        let mut flags = Vec::new();
        if !self.features.is_empty() {
            flags.extend(["--features".to_string(), self.features.join(",")]);
        }
        if self.all_features {
            flags.push("--all-features".to_string());
        }
        if self.no_default_features {
            flags.push("--no-default-features".to_string());
        }
        if let Some(profile) = self.profile.as_deref().filter(|profile| *profile != "release") {
            flags.extend(["--profile".to_string(), profile.to_string()]);
        }
        flags
    }
}

#[derive(Deserialize)]
struct CratesV1 {
    #[serde(default)]
    v1: BTreeMap<String, Vec<String>>,
}

/// Package key → binaries, from `.crates2.json` (cargo 1.41+).
fn parse_crates2(json: &str) -> Result<BTreeMap<String, Vec<String>>, SourceError> {
    let crates: Crates2 = serde_json::from_str(json).map_err(|e| SourceError::parse(".crates2.json", e.to_string()))?;
    Ok(crates
        .installs
        .into_iter()
        .map(|(key, install)| (key, install.bins))
        .collect())
}

/// Crate name → how it was built, from `.crates2.json`.
fn parse_crates2_builds(json: &str) -> Result<BTreeMap<String, Install>, SourceError> {
    let crates: Crates2 = serde_json::from_str(json).map_err(|e| SourceError::parse(".crates2.json", e.to_string()))?;
    crates
        .installs
        .into_iter()
        .map(|(key, install)| Ok((split_key(&key)?.0.to_string(), install)))
        .collect()
}

/// Package key → binaries, from the older `.crates.toml`.
fn parse_crates_v1(text: &str) -> Result<BTreeMap<String, Vec<String>>, SourceError> {
    let crates: CratesV1 = toml::from_str(text).map_err(|e| SourceError::parse(".crates.toml", e.to_string()))?;
    Ok(crates.v1)
}

/// `(name, version, source)` from a package key such as `rmux 0.8.0 (registry+https://…)`.
fn split_key(key: &str) -> Result<(&str, &str, &str), SourceError> {
    let parsed = key.split_once(' ').and_then(|(name, rest)| {
        let (version, source) = rest.split_once(' ')?;
        let source = source.strip_prefix('(')?.strip_suffix(')')?;
        Some((name, version, source))
    });
    parsed.ok_or_else(|| SourceError::parse("cargo install record", format!("unexpected package key {key:?}")))
}

/// `crates.io`, the repository URL of a git install, `local path`, or the URL of another registry.
fn origin(source: &str) -> String {
    if CRATES_IO.contains(&source) {
        return "crates.io".to_string();
    }
    if source.starts_with("path+") {
        return "local path".to_string();
    }
    let (_, url) = source.split_once('+').unwrap_or(("", source));
    let end = url.find(['?', '#']).unwrap_or(url.len());
    url[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use housekeeper_core::testing::{FakeRunner, FakeWeb, Fixture};

    const CRATES2: &str = r#"{"installs":{
"cargo-packager 0.11.8 (registry+https://github.com/rust-lang/crates.io-index)":{"version_req":null,"bins":["cargo-packager"],"features":[],"all_features":false,"no_default_features":false,"profile":"release","target":"x86_64-unknown-linux-gnu","rustc":"rustc 1.91.1 (ed61e7d7e 2025-11-07)"},
"rmux 0.8.0 (sparse+https://index.crates.io/)":{"version_req":null,"bins":["rmux","rmux-daemon"],"features":[],"all_features":false,"no_default_features":false,"profile":"release","target":"x86_64-unknown-linux-gnu","rustc":"rustc 1.91.1"},
"zellij 0.44.0 (git+https://github.com/zellij-org/zellij?branch=main#a1b2c3d4e5)":{"bins":["zellij"]},
"mytool 0.1.0 (path+file:///home/user/src/mytool)":{"bins":["mytool"]}
}}"#;

    const CRATES_V1: &str = r#"[v1]
"cargo-packager 0.11.8 (registry+https://github.com/rust-lang/crates.io-index)" = ["cargo-packager"]
"rmux 0.8.0 (registry+https://github.com/rust-lang/crates.io-index)" = [
    "rmux",
    "rmux-daemon",
]
"#;

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn reads_crates2_json() {
        let fixture = Fixture::new();
        fixture.file("/home/user/.cargo/.crates2.json", CRATES2).file(
            "/home/user/.cargo/.crates.toml",
            "[v1]\n\"stale 0.1.0 (path+file:///x)\" = [\"stale\"]\n",
        );
        let packages = CargoSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["cargo-packager", "mytool", "rmux", "zellij"]);

        let rmux = find(&packages, "rmux");
        assert_eq!(rmux.version.as_deref(), Some("0.8.0"));
        assert_eq!(rmux.commands, ["rmux", "rmux-daemon"]);
        assert_eq!(rmux.origin.as_deref(), Some("crates.io"));
        assert_eq!(rmux.kind, PackageKind::App);
        assert_eq!(rmux.reason, InstallReason::Explicit);
        assert_eq!(rmux.scope, Scope::User);
        assert_eq!(rmux.location.as_deref(), Some(Path::new("/home/user/.cargo/bin")));
        assert_eq!(find(&packages, "cargo-packager").origin.as_deref(), Some("crates.io"));
        assert_eq!(
            find(&packages, "zellij").origin.as_deref(),
            Some("https://github.com/zellij-org/zellij")
        );
        assert_eq!(find(&packages, "mytool").origin.as_deref(), Some("local path"));
    }

    #[test]
    fn falls_back_to_crates_toml_under_cargo_home() {
        let fixture = Fixture::new();
        fixture.file("/opt/cargo/.crates.toml", CRATES_V1);
        let host = fixture.host_with_vars(FakeRunner::new(), &[("CARGO_HOME", "/opt/cargo")]);
        let packages = CargoSource.inventory(&host, &ScanContext::default()).unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["cargo-packager", "rmux"]);
        assert_eq!(find(&packages, "rmux").commands, ["rmux", "rmux-daemon"]);
        assert_eq!(find(&packages, "rmux").scope, Scope::System);
        assert_eq!(
            find(&packages, "rmux").location.as_deref(),
            Some(Path::new("/opt/cargo/bin"))
        );
    }

    #[test]
    fn nothing_installed_is_empty() {
        let fixture = Fixture::new();
        fixture.dir("/home/user/.cargo/bin");
        assert!(
            CargoSource
                .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn malformed_records_are_errors() {
        let fixture = Fixture::new();
        fixture.file("/home/user/.cargo/.crates2.json", "{\"installs\": [");
        assert!(matches!(
            CargoSource.inventory(&fixture.host(FakeRunner::new()), &ScanContext::default()),
            Err(SourceError::Parse { .. })
        ));
        fixture.file(
            "/home/user/.cargo/.crates2.json",
            r#"{"installs":{"just-a-name":{"bins":[]}}}"#,
        );
        assert!(matches!(
            CargoSource.inventory(&fixture.host(FakeRunner::new()), &ScanContext::default()),
            Err(SourceError::Parse { .. })
        ));
    }

    #[test]
    fn probe_needs_cargo_home() {
        let fixture = Fixture::new();
        assert!(matches!(
            CargoSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        fixture.dir("/home/user/.cargo");
        assert_eq!(
            CargoSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Available { version: None }
        );
    }

    #[test]
    fn files_are_the_binaries_under_cargo_home() {
        let fixture = Fixture::new();
        fixture.file("/opt/cargo/.crates2.json", CRATES2);
        let host = fixture.host_with_vars(FakeRunner::new(), &[("CARGO_HOME", "/opt/cargo")]);
        let packages = CargoSource.inventory(&host, &ScanContext::default()).unwrap();
        let files = CargoSource.files(&host, find(&packages, "rmux")).unwrap();
        assert_eq!(
            files,
            [
                PathBuf::from("/opt/cargo/bin/rmux"),
                PathBuf::from("/opt/cargo/bin/rmux-daemon")
            ]
        );
        assert!(CargoSource.file_list().is_some());
    }

    #[test]
    fn user_install_is_removed_with_cargo_uninstall() {
        let fixture = Fixture::new();
        fixture
            .file("/home/user/.cargo/.crates2.json", CRATES2)
            .executable("/home/user/.cargo/bin/cargo", "");
        let host = fixture.host(FakeRunner::new());
        let packages = CargoSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(&CargoSource, &host, find(&packages, "rmux")).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert!(plan.blockers.is_empty());
        assert_eq!(
            plan.steps,
            [Step::run(
                Actor::User,
                [
                    "/home/user/.cargo/bin/cargo",
                    "uninstall",
                    "--root",
                    "/home/user/.cargo",
                    "rmux"
                ]
            )]
        );
        assert!(CargoSource.remover().is_some());
    }

    #[test]
    fn system_install_is_blocked() {
        let fixture = Fixture::new();
        fixture.file("/opt/cargo/.crates.toml", CRATES_V1);
        let host = fixture.host_with_vars(FakeRunner::new(), &[("CARGO_HOME", "/opt/cargo")]);
        let packages = CargoSource.inventory(&host, &ScanContext::default()).unwrap();
        let plan = Remover::plan(&CargoSource, &host, find(&packages, "rmux")).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert!(plan.steps.is_empty());
        assert_eq!(plan.blockers.len(), 1);
        assert!(plan.blockers[0].contains("under /opt/cargo"));
    }

    #[test]
    fn crates_from_crates_io_are_checked_in_its_index_and_rebuilt_as_they_were_built() {
        let fixture = Fixture::new();
        let built = CRATES2.replace(
            "\"bins\":[\"rmux\",\"rmux-daemon\"],\"features\":[]",
            "\"bins\":[\"rmux\",\"rmux-daemon\"],\"features\":[\"tls\",\"zstd\"]",
        );
        fixture.file("/home/user/.cargo/.crates2.json", &built);
        let web = FakeWeb::new()
            .respond(
                "https://index.crates.io/ca/rg/cargo-packager",
                "{\"vers\":\"0.11.8\"}\n",
            )
            .respond(
                "https://index.crates.io/rm/ux/rmux",
                "{\"vers\":\"0.8.0\"}\n{\"vers\":\"0.9.0\"}\n{\"vers\":\"0.10.0-rc.1\"}\n",
            );
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let installed = CargoSource.inventory(&host, &ScanContext::default()).unwrap();
        let checked = CargoSource.check(&host, &installed).unwrap();
        let found: Vec<_> = checked
            .updates
            .iter()
            .map(|u| (u.id.as_str(), u.version.as_str()))
            .collect();
        assert_eq!(found, [("rmux", "0.9.0")]);
        assert_eq!(
            checked.warnings,
            [
                "mytool comes from local path, not crates.io, so it is not checked",
                "zellij comes from https://github.com/zellij-org/zellij, not crates.io, so it is not checked",
            ]
        );
        let plan = Updater::plan(&CargoSource, &host, &installed, &checked.updates).unwrap();
        assert_eq!(
            plan.steps,
            [Step::run(
                Actor::User,
                [
                    "cargo",
                    "install",
                    "--root",
                    "/home/user/.cargo",
                    "rmux",
                    "--features",
                    "tls,zstd"
                ]
            )]
        );
        assert!(plan.blockers.is_empty());
    }
}
