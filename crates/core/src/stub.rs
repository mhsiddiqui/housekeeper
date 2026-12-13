//! Stub sources and a stub platform for core's own tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::caches::SourceCache;
use crate::defaults::{DefaultHow, DefaultPlan, RawDefault};
use crate::environment::{Keyring, OwnFiles, Reader, StartupFile, StartupFiles, Syntax, ToolFolder};
use crate::helper::{HelperReply, HelperRequest, PackageCache, PackageRemoval, RootHelper};
use crate::hold::{HoldPlan, Holds};
use crate::host::Host;
use crate::inspect::{FilePackage, FormatInfo, Recognised};
use crate::install::{FileInstaller, InstallFile, InstallPlan};
use crate::inventory::Housekeeper;
use crate::leftovers::LeftoverKind;
use crate::model::{Availability, Launcher, Metainfo, Package, Scope, SourceId, SourceInfo, SourceKind, SystemInfo};
use crate::orphans::{OrphanFinder, OrphansFound};
use crate::platform::Platform;
use crate::remove::{Action, Actor, RemovalPlan, Remover, Simulation, Simulator, Step, Tier, UpgradeTo};
use crate::source::{Dependants, FileList, OwnerLookup, ScanContext, Source, SourceError};
use crate::startup::{Origin, RawStartup, StartupKind};
use crate::testing::{FakeRunner, FakeWeb, Fixture, HOME};
use crate::update::{Checked, OWN_ORIGIN, Update, Updater};
use crate::update_plan::{InstallAfter, UpdatePlan, UpdateSimulation};

/// A source with fixed packages, install folders and package-database files.
#[derive(Default)]
pub struct Stub {
    pub id: &'static str,
    pub packages: Vec<Package>,
    pub roots: Vec<&'static str>,
    /// Folders only its items keep their state in (their data), one subfolder per item.
    pub state_roots: Vec<&'static str>,
    /// A language package manager rather than a system one.
    pub language: bool,
    /// `(path, package)` pairs its package database lists.
    pub files: Vec<(&'static str, &'static str)>,
    pub broken: bool,
    /// Its package database cannot be asked who owns files.
    pub lookup_fails: bool,
    /// `(dependant, package)` pairs: the first needs the second (both package names).
    pub needs: Vec<(&'static str, &'static str)>,
    /// What its remover plans for every package; `None` with `plan_fails` false means it has no remover.
    pub plan: Option<RemovalPlan>,
    /// Its remover cannot make a plan.
    pub plan_fails: bool,
    /// What its remover's simulation answers for every package; `None` with `simulation_fails` false means it cannot
    /// simulate.
    pub simulation: Option<Simulation>,
    /// Its simulation fails.
    pub simulation_fails: bool,
    /// What its file installer plans for every file; `None` means it installs no files.
    pub install: Option<InstallPlan>,
    /// What its updater finds; `None` with `updates_fail` false means it has no updater.
    pub updates: Option<Checked>,
    /// Its update check fails.
    pub updates_fail: bool,
    /// "Update all" takes its updates.
    pub in_update_all: bool,
    /// What its update plans' simulation answers; `None` means it cannot simulate.
    pub update_simulation: Option<UpdateSimulation>,
    /// Its updater keeps holds: `(id, how)` of the packages held.
    pub held: Option<Vec<(&'static str, &'static str)>>,
    /// Its updater takes an update source the user sets.
    pub takes_update_source: bool,
    /// `(folder, title, id)` of the tools it knows by name.
    pub tools: Vec<(String, &'static str, &'static str)>,
    /// `(id, label, path)` of the caches its tool keeps; the path is under the home folder.
    pub caches: Vec<(&'static str, &'static str, &'static str)>,
    /// The package IDs its tool calls orphans; `None` means it cannot say.
    pub orphans: Option<Vec<&'static str>>,
    /// Packages removing the orphans would also take, by its tool's simulation.
    pub orphans_also_take: Vec<&'static str>,
}

impl Source for Stub {
    fn info(&self) -> SourceInfo {
        let kind = if self.language {
            SourceKind::Language
        } else {
            SourceKind::System
        };
        SourceInfo::new(self.id, self.id, kind)
    }
    fn probe(&self, _: &Host) -> Availability {
        Availability::Available { version: None }
    }
    fn inventory(&self, _: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        if self.broken {
            return Err(SourceError::parse("database", "garbage"));
        }
        Ok(self.packages.clone())
    }
    fn orphan_finder(&self) -> Option<&dyn OrphanFinder> {
        self.orphans.is_some().then_some(self as &dyn OrphanFinder)
    }
    fn owner_lookup(&self) -> Option<&dyn OwnerLookup> {
        (!self.files.is_empty() || self.lookup_fails).then_some(self as &dyn OwnerLookup)
    }
    fn file_list(&self) -> Option<&dyn FileList> {
        (!self.files.is_empty()).then_some(self as &dyn FileList)
    }
    fn dependant_lookup(&self) -> Option<&dyn Dependants> {
        (!self.needs.is_empty()).then_some(self as &dyn Dependants)
    }
    fn remover(&self) -> Option<&dyn Remover> {
        (self.plan.is_some() || self.plan_fails).then_some(self as &dyn Remover)
    }
    fn file_installer(&self) -> Option<&dyn FileInstaller> {
        self.install.is_some().then_some(self as &dyn FileInstaller)
    }
    fn updater(&self) -> Option<&dyn Updater> {
        (self.updates.is_some() || self.updates_fail).then_some(self as &dyn Updater)
    }
    fn install_roots(&self, _: &Host) -> Vec<PathBuf> {
        self.roots.iter().map(PathBuf::from).collect()
    }
    fn leftover_roots(&self, _: &Host) -> Vec<(PathBuf, LeftoverKind)> {
        self.state_roots
            .iter()
            .map(|dir| (PathBuf::from(dir), LeftoverKind::Data))
            .collect()
    }
    fn caches(&self, _: &Host) -> Vec<SourceCache> {
        self.caches
            .iter()
            .map(|(id, label, path)| SourceCache {
                id: (*id).into(),
                label: (*label).into(),
                folders: vec![Path::new(HOME).join(path)],
            })
            .collect()
    }
    fn tool_folders(&self, _: &Host) -> Vec<ToolFolder> {
        self.tools
            .iter()
            .map(|(folder, title, id)| ToolFolder {
                folder: PathBuf::from(folder),
                title: (*title).into(),
                id: (*id).into(),
            })
            .collect()
    }
}

impl OrphanFinder for Stub {
    fn orphans(&self, _: &Host, _: &[Package]) -> Result<OrphansFound, SourceError> {
        Ok(OrphansFound {
            by: "the stub's autoremove".into(),
            ids: self.orphans.iter().flatten().map(|id| (*id).to_string()).collect(),
        })
    }
    fn plan(&self, _: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let ids: Vec<String> = packages.iter().map(|package| package.id.clone()).collect();
        let mut argv = vec!["stub".to_string(), "remove".to_string()];
        argv.extend(ids.iter().cloned());
        let mut plan = RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::remove_packages("stub", ids.clone(), argv)],
        );
        plan.simulation = Some(Simulation {
            by: "the stub's simulation".into(),
            removes: ids
                .into_iter()
                .chain(self.orphans_also_take.iter().map(|id| (*id).to_string()))
                .collect(),
            refused: Vec::new(),
        });
        Ok(plan)
    }
}

impl OwnerLookup for Stub {
    fn owners(&self, _: &Host, paths: &[PathBuf]) -> Result<HashMap<PathBuf, Vec<String>>, SourceError> {
        let mut owners: HashMap<PathBuf, Vec<String>> = HashMap::new();
        if self.lookup_fails {
            return Err(SourceError::parse("ownership query", "garbage"));
        }
        for (path, package) in &self.files {
            if paths.iter().any(|asked| asked == Path::new(path)) {
                owners.entry(PathBuf::from(path)).or_default().push(package.to_string());
            }
        }
        Ok(owners)
    }
}

impl FileList for Stub {
    fn files(&self, _: &Host, package: &Package) -> Result<Vec<PathBuf>, SourceError> {
        Ok(self
            .files
            .iter()
            .filter(|(_, owner)| *owner == package.name)
            .map(|(path, _)| PathBuf::from(path))
            .collect())
    }
}

impl Dependants for Stub {
    fn dependants(&self, _: &Host, package: &Package) -> Result<Vec<String>, SourceError> {
        Ok(self
            .needs
            .iter()
            .filter(|(_, needed)| *needed == package.name)
            .filter_map(|(dependant, _)| self.packages.iter().find(|p| p.name == *dependant))
            .map(|p| p.id.clone())
            .collect())
    }
}

impl Remover for Stub {
    fn plan(&self, _: &Host, _: &Package) -> Result<RemovalPlan, SourceError> {
        match (&self.plan, self.plan_fails) {
            (Some(plan), false) => Ok(plan.clone()),
            _ => Err(SourceError::parse("removal plan", "garbage")),
        }
    }
    fn simulator(&self) -> Option<&dyn Simulator> {
        (self.simulation.is_some() || self.simulation_fails).then_some(self as &dyn Simulator)
    }
}

impl Simulator for Stub {
    fn simulate(&self, _: &Host, _: &Package) -> Result<Simulation, SourceError> {
        match (&self.simulation, self.simulation_fails) {
            (Some(simulation), false) => Ok(simulation.clone()),
            _ => Err(SourceError::parse("simulation", "garbage")),
        }
    }
}

impl FileInstaller for Stub {
    fn plan(&self, _: &Host, _: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        self.install
            .clone()
            .ok_or_else(|| SourceError::parse("install plan", "none"))
    }
}

impl Updater for Stub {
    fn check(&self, _: &Host, _: &[Package]) -> Result<Checked, SourceError> {
        match (&self.updates, self.updates_fail) {
            (Some(checked), false) => Ok(checked.clone()),
            _ => Err(SourceError::parse("update check", "garbage")),
        }
    }

    /// One `stub` step upgrading every update to its version, simulated as `update_simulation` says.
    fn plan(&self, _: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let packages = updates
            .iter()
            .map(|update| UpgradeTo {
                package: update.name.clone(),
                version: update.version.clone(),
            })
            .collect();
        let argv = std::iter::once("upgrade".to_string())
            .chain(updates.iter().map(|update| update.name.clone()))
            .collect();
        let mut plan = UpdatePlan::new(updates, vec![Step::upgrade_packages("stub", packages, argv)]);
        plan.simulation = self.update_simulation.clone();
        Ok(plan)
    }

    fn in_update_all(&self) -> bool {
        self.in_update_all
    }

    fn holds(&self) -> Option<&dyn Holds> {
        self.held.is_some().then_some(self as &dyn Holds)
    }

    fn takes_update_source(&self) -> bool {
        self.takes_update_source
    }
}

/// Holds as `held` says; a hold is one `stub` step for the helper.
impl Holds for Stub {
    fn held(&self, _: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        Ok(self
            .held
            .iter()
            .flatten()
            .filter(|(id, _)| installed.iter().any(|package| package.id == *id))
            .map(|(id, how)| (id.to_string(), how.to_string()))
            .collect())
    }

    fn plan(&self, _: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        let verb = if hold { "hold" } else { "unhold" };
        let argv = vec![verb.to_string(), package.id.clone()];
        Ok(HoldPlan::new(vec![Step::hold_package("stub", &package.id, hold, argv)]))
    }
}

/// A root helper that gives one reply to everything and remembers what it was asked.
pub struct FakeHelper {
    reply: HelperReply,
    pub asked: Mutex<Vec<HelperRequest>>,
}

impl RootHelper for FakeHelper {
    fn ask(&self, _: &Host, request: &HelperRequest) -> Result<HelperReply, String> {
        self.asked.lock().unwrap().push(request.clone());
        Ok(self.reply.clone())
    }
}

/// The system's package tool: `stub clean` empties `/var/cache/stub`, which keeps what is installed.
struct TestPackageTool;

impl PackageRemoval for TestPackageTool {
    fn tool(&self) -> &'static str {
        "stub"
    }
    fn is_installed(&self, _: &Host, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn command(&self, _: &[String]) -> Vec<String> {
        vec!["stub".into(), "remove".into()]
    }
}

impl PackageCache for TestPackageTool {
    fn cache_folders(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/var/cache/stub")]
    }
    fn clean_command(&self) -> Vec<String> {
        vec!["stub".into(), "clean".into()]
    }
    fn keeps(&self) -> Option<&'static str> {
        Some("what is installed")
    }
}

/// A keyring whose command, `keyring`, the test's runner answers.
struct TestKeyring;

impl Keyring for TestKeyring {
    fn missing(&self, host: &Host) -> Option<String> {
        (!host.has_program("keyring")).then(|| "keyring is not installed".into())
    }
    fn store(&self, name: &str) -> Vec<String> {
        vec!["keyring".into(), "store".into(), name.into()]
    }
    fn lookup(&self, name: &str) -> Vec<String> {
        vec!["keyring".into(), "lookup".into(), name.into()]
    }
}

struct TestPlatform {
    system: SystemInfo,
    sources: Vec<Arc<dyn Source>>,
    launchers: Vec<Launcher>,
    metainfo: Vec<Metainfo>,
    helper: Option<Arc<FakeHelper>>,
    startup: Vec<StartupFiles>,
}

impl Platform for TestPlatform {
    fn system(&self) -> &SystemInfo {
        &self.system
    }
    fn sources(&self) -> &[Arc<dyn Source>] {
        &self.sources
    }
    fn launchers(&self, _: &Host, _: &ScanContext<'_>) -> Vec<Launcher> {
        self.launchers.clone()
    }
    fn own_sources(&self) -> &'static [&'static str] {
        &["stub", "apt"]
    }
    /// A package named `housekeeper` has Housekeeper 9.9 to update to, a file it downloads and installs in its place.
    fn own_update(&self, _: &Host, package: &Package) -> Result<Option<Update>, SourceError> {
        Ok((package.name == "housekeeper").then(|| {
            let mut update = Update::of(package, "9.9");
            update.origin = Some(OWN_ORIGIN.to_string());
            update
        }))
    }
    fn plan_own_update(&self, _: &Host, package: &Package, update: &Update) -> Result<UpdatePlan, SourceError> {
        let file = PathBuf::from(HOME).join("Downloads/housekeeper-9.9.pkg");
        let mut plan = UpdatePlan::new(
            std::slice::from_ref(update),
            vec![Step::download("https://example.org/housekeeper-9.9.pkg", &file, None)],
        );
        plan.installs.push(InstallAfter {
            file,
            replacing: package.id.clone(),
        });
        Ok(plan)
    }
    fn metainfo(&self, _: &Host, _: &ScanContext<'_>) -> Vec<Metainfo> {
        self.metainfo.clone()
    }
    fn leftover_roots(&self, _: &Host) -> Vec<(PathBuf, LeftoverKind)> {
        [
            (".config", LeftoverKind::Config),
            (".cache", LeftoverKind::Cache),
            (".local/share", LeftoverKind::Data),
        ]
        .into_iter()
        .map(|(dir, kind)| (Path::new(HOME).join(dir), kind))
        .collect()
    }
    fn shared_state_folders(&self) -> &'static [&'static str] {
        &["fonts"]
    }
    fn package_cache(&self) -> Option<&dyn PackageCache> {
        Some(&TestPackageTool)
    }
    /// One entry for each file in `/etc/xdg/autostart`; a name starting `off-` does not start.
    fn startup_entries(&self, host: &Host) -> Vec<RawStartup> {
        host.read_dir("/etc/xdg/autostart")
            .unwrap_or_default()
            .into_iter()
            .map(|file| RawStartup {
                id: format!("autostart:{}", file.name),
                kind: StartupKind::Autostart,
                name: file.name.trim_end_matches(".desktop").to_string(),
                command: None,
                from: Origin::System,
                enabled: !file.name.starts_with("off-"),
                off_because: file.name.starts_with("off-").then(|| "it is turned off".to_string()),
                file: file.path,
            })
            .collect()
    }
    /// Writes the user's file `~/.config/autostart/<name>`, saying `hidden` or `visible`.
    fn startup_plan(&self, _: &Host, entry: &RawStartup, enable: bool) -> Result<Vec<Step>, String> {
        let name = entry.id.trim_start_matches("autostart:");
        Ok(vec![Step {
            by: Actor::User,
            action: Action::ReplaceFile {
                path: Path::new(HOME).join(".config/autostart").join(name),
                contents: if enable { "visible\n" } else { "hidden\n" }.into(),
                sha256: None,
            },
        }])
    }
    /// Writes `<type>=<app>;` to the user's `mimeapps.list`.
    fn default_plan(&self, _: &Host, mime: &str, app: &str) -> Result<DefaultPlan, String> {
        Ok(DefaultPlan {
            steps: vec![Step {
                by: Actor::User,
                action: Action::ReplaceFile {
                    path: Path::new(HOME).join(".config/mimeapps.list"),
                    contents: format!("{mime}={app};\n"),
                    sha256: None,
                },
            }],
            cautions: Vec::new(),
        })
    }
    /// `text/html` is opened by `stub.desktop` when `/usr/share/applications/stub.desktop` exists, and then by
    /// `other.desktop` too.
    fn default_apps(&self, host: &Host) -> Vec<RawDefault> {
        host.exists("/usr/share/applications/stub.desktop")
            .then(|| RawDefault {
                mime: "text/html".into(),
                app: Some("stub.desktop".into()),
                how: Some(DefaultHow::First),
                others: vec!["other.desktop".into()],
            })
            .into_iter()
            .collect()
    }
    fn environment_files(&self, _: &Host) -> Vec<StartupFiles> {
        self.startup.clone()
    }
    fn root_helper(&self) -> Option<&dyn RootHelper> {
        self.helper.as_deref().map(|helper| helper as &dyn RootHelper)
    }
    /// Housekeeper's files under `~/.config`, loaded by `~/.bashrc`, and by `~/.zshrc` when zsh's files are read.
    fn own_environment(&self, _: &Host) -> Option<OwnFiles> {
        let config = Path::new(HOME).join(".config");
        let zsh = self
            .startup
            .iter()
            .any(|files| matches!(files.reader, Reader::ZshLogin | Reader::ZshInteractive));
        Some(OwnFiles {
            shells: config.join("housekeeper/env.sh"),
            fish: None,
            menu: Some(config.join("environment.d/60-housekeeper.conf")),
            loaders: std::iter::once(".bashrc")
                .chain(zsh.then_some(".zshrc"))
                .map(|file| Path::new(HOME).join(file))
                .collect(),
        })
    }
    fn keyring(&self) -> Option<&dyn Keyring> {
        Some(&TestKeyring)
    }
    /// A file named `<name>.pkg` holds the package `<name>` 1.0, which the first source lists once installed.
    fn recognise_file(&self, _: &Host, path: &Path) -> Result<Option<Recognised>, SourceError> {
        let Some(name) = path.to_str().and_then(|path| path.strip_suffix(".pkg")) else {
            return Ok(None);
        };
        Ok(Some(Recognised {
            format: FormatInfo {
                id: "pkg".into(),
                title: "Stub package".into(),
            },
            evidence: "its name".into(),
            source: self.sources.first().map(|source| source.info().id),
            made_for: Vec::new(),
            package: Some(FilePackage {
                name: name.rsplit('/').next().map(str::to_string),
                version: Some("1.0".into()),
                ..FilePackage::default()
            }),
            warnings: Vec::new(),
        }))
    }
    fn download_dir(&self, _: &Host) -> Option<PathBuf> {
        Some(Path::new(HOME).join("Downloads"))
    }
    /// `<HOME>/icons/<name>.png`, `.svg` or `.xpm`, whichever exists.
    fn icon_file(&self, host: &Host, name: &str) -> Option<PathBuf> {
        ["png", "svg", "xpm"]
            .iter()
            .map(|ext| Path::new(HOME).join("icons").join(format!("{name}.{ext}")))
            .find(|path| host.exists(path))
    }
}

/// `path` is the `PATH`, which is also where commands are looked for.
pub fn housekeeper(fixture: &Fixture, path: &str, sources: Vec<Stub>) -> Housekeeper {
    housekeeper_with(fixture, path, sources, Vec::new(), Vec::new())
}

/// Like [`housekeeper`], with a menu and catalog entries.
pub fn housekeeper_with(
    fixture: &Fixture,
    path: &str,
    sources: Vec<Stub>,
    launchers: Vec<Launcher>,
    metainfo: Vec<Metainfo>,
) -> Housekeeper {
    build(
        fixture.host_with_vars(FakeRunner::new(), &[("PATH", path)]),
        sources,
        launchers,
        metainfo,
        None,
        bashrc(),
    )
}

/// For the environment: each reader's startup files.
pub fn housekeeper_reading(fixture: &Fixture, sources: Vec<Stub>, startup: Vec<StartupFiles>) -> Housekeeper {
    build(
        fixture.host_with_vars(FakeRunner::new(), &[("PATH", "/usr/bin")]),
        sources,
        Vec::new(),
        Vec::new(),
        None,
        startup,
    )
}

/// Like [`housekeeper_reading`], with no sources and the environment Housekeeper runs in set to `vars`.
pub fn housekeeper_reading_with(fixture: &Fixture, startup: Vec<StartupFiles>, vars: &[(&str, &str)]) -> Housekeeper {
    build(
        fixture.host_with_vars(FakeRunner::new(), vars),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        None,
        startup,
    )
}

/// Like [`housekeeper_reading`], with no sources and commands answered by `runner`.
pub fn housekeeper_reading_running(fixture: &Fixture, startup: Vec<StartupFiles>, runner: FakeRunner) -> Housekeeper {
    build(
        fixture.host_with_vars(runner, &[("PATH", "/usr/bin")]),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        None,
        startup,
    )
}

/// An interactive bash reading `~/.bashrc`.
fn bashrc() -> Vec<StartupFiles> {
    vec![StartupFiles {
        reader: Reader::BashInteractive,
        files: vec![StartupFile {
            path: Path::new(HOME).join(".bashrc"),
            syntax: Syntax::Sh,
        }],
    }]
}

/// For removals: commands answered by `runner`, and a root helper that answers every request with `reply`.
pub fn housekeeper_removing(
    fixture: &Fixture,
    sources: Vec<Stub>,
    runner: FakeRunner,
    reply: HelperReply,
) -> (Housekeeper, Arc<FakeHelper>) {
    let helper = Arc::new(FakeHelper {
        reply,
        asked: Mutex::new(Vec::new()),
    });
    let host = fixture.host_with_vars(runner, &[("PATH", "/usr/bin")]);
    let housekeeper = build(
        host,
        sources,
        Vec::new(),
        Vec::new(),
        Some(Arc::clone(&helper)),
        bashrc(),
    );
    (housekeeper, helper)
}

/// For downloads: web lookups answered by `web`.
pub fn housekeeper_downloading(fixture: &Fixture, web: FakeWeb) -> Housekeeper {
    build(
        fixture.host_with_web(FakeRunner::new(), web),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        None,
        bashrc(),
    )
}

fn build(
    host: Host,
    sources: Vec<Stub>,
    launchers: Vec<Launcher>,
    metainfo: Vec<Metainfo>,
    helper: Option<Arc<FakeHelper>>,
    startup: Vec<StartupFiles>,
) -> Housekeeper {
    let system = SystemInfo {
        os: "linux".into(),
        name: "Test".into(),
        id: "test".into(),
        version: None,
        family: "test".into(),
        image_based: false,
        arch: "x86_64".into(),
    };
    let sources = sources.into_iter().map(|s| Arc::new(s) as Arc<dyn Source>).collect();
    Housekeeper::new(
        Box::new(TestPlatform {
            system,
            sources,
            launchers,
            metainfo,
            helper,
            startup,
        }),
        host,
    )
}

pub fn package(source: &'static str, name: &str, location: Option<&str>, commands: &[&str]) -> Package {
    let mut package = Package::new(SourceId::new(source), name, name, Scope::User);
    package.location = location.map(PathBuf::from);
    package.commands = commands.iter().map(|c| c.to_string()).collect();
    package
}
