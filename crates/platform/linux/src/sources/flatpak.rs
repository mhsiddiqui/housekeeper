//! Flatpak apps and runtimes from every installation (system, user and custom), read through `flatpak list`.

use std::path::{Path, PathBuf};

use housekeeper_core::history::unix_now;
use housekeeper_core::text::{parse_human_size, wildcard_match};
use housekeeper_core::{
    Actor, Availability, CHECK_TIMEOUT, Checked, Cmd, Dependants, FileInstaller, FilePackage, HoldPlan, Holds, Host,
    InstallFile, InstallPlan, InstallReason, LeftoverKind, Package, PackageKind, ReleaseNotes, RemovalPlan, Remover,
    ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, Updater,
};
use housekeeper_core::{OrphanFinder, OrphansFound, SourceCache};

use super::version_line;
use crate::appstream;
use crate::files::mtime_token;
use crate::formats::{field, nothing_inside, path_arg};
use crate::provider::{Context, FileFormat, LinuxSource, register};

pub const ID: SourceId = SourceId::new("flatpak");

/// One line per installed ref, tab-separated, in this column order.
const COLUMNS: &str = "--columns=application,name,description,version,branch,arch,origin,installation,size,options";

/// One line per installed app, tab-separated: enough to rebuild its id, plus the runtime it runs on.
const APP_RUNTIME_COLUMNS: &str = "--columns=application,arch,branch,installation,runtime";

/// Where the default system installation keeps its refs.
const SYSTEM_DIR: &str = "/var/lib/flatpak";

/// The file Flatpak touches in an installation on every change.
const CHANGED: &str = ".changed";

pub struct FlatpakSource;

impl LinuxSource for FlatpakSource {
    const FILES: &'static [FileFormat] = &[
        FileFormat {
            id: "flatpakref",
            title: "Flatpak reference",
            suffixes: &[".flatpakref"],
            matches: is_flatpakref,
            evidence: "a `[Flatpak Ref]` group near its start",
            read: read_flatpakref,
        },
        FileFormat {
            id: "flatpak-bundle",
            title: "Flatpak bundle",
            suffixes: &[".flatpak"],
            matches: is_bundle,
            evidence: "Flatpak's bundle header (`flatpak` and its version bytes)",
            read: nothing_inside,
        },
    ];

    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(FlatpakSource);

/// How much of a `.flatpakref` is read: its keys and an embedded signing key fit in a few kilobytes.
const FLATPAKREF_LEN: usize = 64 * 1024;

/// A `.flatpakref` is a key file whose `[Flatpak Ref]` group starts in its first 256 bytes.
fn is_flatpakref(head: &[u8]) -> bool {
    head[..head.len().min(256)]
        .windows(b"[Flatpak Ref]".len())
        .any(|window| window == b"[Flatpak Ref]")
}

/// A single-file bundle (`flatpak build-bundle`) starts with `flatpak` (`xdg-app` before 0.6.10) and fixed bytes.
fn is_bundle(head: &[u8]) -> bool {
    [&b"flatpak\x00\x01\x00\x89\xe5"[..], b"xdg-app\x00\x01\x00\x89\xe5"]
        .iter()
        .any(|magic| head.starts_with(magic))
}

/// The app (or runtime) a `.flatpakref` points to, its title and the repository it would come from.
fn read_flatpakref(host: &Host, path: &Path, _: &[u8]) -> Result<Option<FilePackage>, SourceError> {
    let bytes = host.read_head(path, FLATPAKREF_LEN)?;
    let text = String::from_utf8_lossy(&bytes);
    let value = |key: &str| field(&text, key, '=').map(str::to_string);
    Ok(Some(FilePackage {
        name: value("Name"),
        title: value("Title"),
        origin: value("Url"),
        ..FilePackage::default()
    }))
}

impl Source for FlatpakSource {
    /// `~/.cache/flatpak`: what Flatpak keeps for the user's installation, which it makes again.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        vec![SourceCache {
            id: "flatpak".into(),
            label: "Flatpak's cache".into(),
            folders: vec![host.cache_home().join("flatpak")],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("flatpak", "Flatpak", SourceKind::Universal).evidence("`flatpak list`")
    }

    fn probe(&self, host: &Host) -> Availability {
        if !host.has_program("flatpak") {
            return Availability::unavailable("flatpak is not installed");
        }
        let version = host
            .run_ok(&Cmd::new("flatpak").arg("--version"))
            .ok()
            .and_then(|out| version_line(&out))
            .and_then(|line| line.split_whitespace().nth(1).map(str::to_string));
        Availability::Available { version }
    }

    /// Where the system and user installations export their launchers.
    fn install_roots(&self, host: &Host) -> Vec<PathBuf> {
        vec![
            PathBuf::from("/var/lib/flatpak/exports"),
            host.data_home().join("flatpak/exports"),
        ]
    }

    /// Each app's settings, caches and data in `~/.var/app/<id>`, which `flatpak uninstall` keeps. Flatpak points an
    /// app's XDG folders there, so the shared `~/.config` and friends are not its (packages are sandboxed).
    fn leftover_roots(&self, host: &Host) -> Vec<(PathBuf, LeftoverKind)> {
        vec![(host.home().join(".var/app"), LeftoverKind::Data)]
    }

    /// Each installation's `.changed` file, which Flatpak touches on every change, or the installation folder itself
    /// when it has none.
    fn fingerprint(&self, host: &Host) -> Option<String> {
        let paths: Vec<PathBuf> = [PathBuf::from(SYSTEM_DIR), host.data_home().join("flatpak")]
            .into_iter()
            .map(|dir| {
                let changed = dir.join(CHANGED);
                if host.exists(&changed) { changed } else { dir }
            })
            .collect();
        mtime_token(host, &paths)
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let listing = host.run_ok(&Cmd::new("flatpak").args(["list", COLUMNS]))?;
        let user_dir = host.data_home().join("flatpak");
        parse_listing(&listing, &user_dir)
    }

    fn dependant_lookup(&self) -> Option<&dyn Dependants> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn orphan_finder(&self) -> Option<&dyn OrphanFinder> {
        Some(self)
    }

    fn file_installer(&self) -> Option<&dyn FileInstaller> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// One line per ref with an update, tab-separated: the ref, its new version (empty when the app's catalog data names
/// none), the remote, and the new commit.
const UPDATE_COLUMNS: &str = "--columns=ref,version,origin,commit";

/// `flatpak remote-ls --updates` for each installation that holds something, as the user: it fetches each remote's
/// summary into the user's cache, also for the system installation (D57). When a remote cannot be reached, flatpak
/// fails for the whole installation; its cached summaries then answer, with a warning.
impl Updater for FlatpakSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let mut installations: Vec<&str> = Vec::new();
        for package in installed {
            if let Some((installation, _)) = package.id.split_once('/') {
                if !installations.contains(&installation) {
                    installations.push(installation);
                }
            }
        }
        let mut checked = Checked::default();
        let mut all_fetched = true;
        let mut failed = Vec::new();
        for installation in &installations {
            let listing = match remote_updates(host, installation, false) {
                Ok(listing) => listing,
                Err(fresh) => match remote_updates(host, installation, true) {
                    Ok(listing) => {
                        all_fetched = false;
                        checked.warnings.push(format!(
                            "could not fetch the remotes of the {installation} installation ({fresh}); compared \
                             against flatpak's cached copy"
                        ));
                        listing
                    }
                    Err(_) => {
                        failed.push((installation, fresh));
                        continue;
                    }
                },
            };
            for line in listing.lines() {
                let mut fields = line.split('\t').map(str::trim);
                let (Some(flatpak_ref), version, origin, commit) =
                    (fields.next(), fields.next(), fields.next(), fields.next())
                else {
                    continue;
                };
                let id = format!("{installation}/{flatpak_ref}");
                let Some(package) = installed.iter().find(|package| package.id == id) else {
                    continue;
                };
                let version = match (version.filter(|v| !v.is_empty()), commit.filter(|c| !c.is_empty())) {
                    (Some(version), _) => version.to_string(),
                    (None, Some(commit)) => format!("commit {commit}"),
                    (None, None) => continue,
                };
                checked
                    .updates
                    .push(Update::of(package, version).origin(origin.unwrap_or_default()));
            }
        }
        if !failed.is_empty() && failed.len() == installations.len() {
            let (installation, reason) = failed.remove(0);
            return Err(SourceError::CommandFailed {
                command: format!("flatpak remote-ls {} --updates", installation_flag(installation)),
                code: None,
                stderr: reason,
            });
        }
        for (installation, reason) in failed {
            checked
                .warnings
                .push(format!("could not check the {installation} installation: {reason}"));
        }
        // Cached summaries do not say how old they are.
        checked.data_from = all_fetched.then(unix_now);
        Ok(checked)
    }

    /// `flatpak update` of the chosen refs, one step per installation, as the user: flatpak's system helper asks for
    /// authorisation itself for the system installation (D25).
    fn plan(&self, _: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let mut steps: Vec<(&str, Vec<String>)> = Vec::new();
        for update in updates {
            let Some((installation, flatpak_ref)) = update.id.split_once('/') else {
                return Err(SourceError::parse(
                    "flatpak package id",
                    format!("no installation: {:?}", update.id),
                ));
            };
            match steps.iter_mut().find(|(name, _)| *name == installation) {
                Some((_, refs)) => refs.push(flatpak_ref.to_string()),
                None => steps.push((installation, vec![flatpak_ref.to_string()])),
            }
        }
        let steps = steps
            .into_iter()
            .map(|(installation, refs)| {
                let argv = ["flatpak", "update", "--noninteractive"]
                    .into_iter()
                    .map(str::to_string)
                    .chain([installation_flag(installation)])
                    .chain(refs);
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

    /// The release notes in the AppStream catalog data flatpak keeps for the app's remote, in the app's installation
    /// (`<installation>/appstream/<remote>/<arch>/active/appstream.xml`, D61): the releases newer than the installed
    /// version.
    fn notes(&self, host: &Host, package: &Package, update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        let (Some((installation, flatpak_ref)), Some(remote)) = (package.id.split_once('/'), &package.origin) else {
            return Ok(None);
        };
        let base = match installation {
            "system" => PathBuf::from(SYSTEM_DIR),
            "user" => host.data_home().join("flatpak"),
            // Custom installations keep their catalogs wherever their configuration says.
            _ => return Ok(None),
        };
        let Some(arch) = flatpak_ref.split('/').nth(2) else {
            return Ok(None);
        };
        let catalog = base
            .join("appstream")
            .join(remote)
            .join(arch)
            .join("active/appstream.xml");
        let Some(catalog) = host.read_optional(&catalog)? else {
            return Ok(None);
        };
        let app = appstream::Component::Id(&package.name);
        let notes = appstream::release_notes(&catalog, app, package.version.as_deref(), &update.version);
        Ok(notes.map(|text| ReleaseNotes {
            from: format!("{remote}'s catalog data"),
            text,
        }))
    }
}

/// Flatpak's holds are masks: patterns of each installation that `flatpak update` leaves alone (`flatpak mask`, D60).
/// They are changed as the user; flatpak's system helper asks for authorisation for the system installation (D25).
impl Holds for FlatpakSource {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let mut held = Vec::new();
        let mut masks: Vec<(&str, Vec<String>)> = Vec::new();
        for package in installed {
            let Some((installation, flatpak_ref)) = package.id.split_once('/') else {
                continue;
            };
            if !masks.iter().any(|(name, _)| *name == installation) {
                masks.push((installation, masks_of(host, installation)?));
            }
            let patterns = masks.iter().find(|(name, _)| *name == installation).map(|(_, p)| p);
            if patterns.is_some_and(|patterns| matching(patterns, &package.name, flatpak_ref).next().is_some()) {
                held.push((package.id.clone(), "masked with flatpak mask".to_string()));
            }
        }
        Ok(held)
    }

    /// Holding masks the app's (or runtime's) ID in its installation; releasing removes every mask that covers it,
    /// with a caution for a pattern that covers others too.
    fn plan(&self, host: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        let Some((installation, flatpak_ref)) = package.id.split_once('/') else {
            return Err(SourceError::parse(
                "flatpak package id",
                format!("no installation: {:?}", package.id),
            ));
        };
        let mask = |pattern: &str, remove: bool| {
            let mut argv = vec![
                "flatpak".to_string(),
                "mask".to_string(),
                installation_flag(installation),
            ];
            if remove {
                argv.push("--remove".to_string());
            }
            argv.push(pattern.to_string());
            Step::run(Actor::User, argv)
        };
        if hold {
            return Ok(HoldPlan::new(vec![mask(&package.name, false)]));
        }
        let patterns = masks_of(host, installation)?;
        let covering: Vec<&String> = matching(&patterns, &package.name, flatpak_ref).collect();
        let mut plan = HoldPlan::new(covering.iter().map(|pattern| mask(pattern, true)).collect());
        for pattern in covering.iter().filter(|pattern| ***pattern != package.name) {
            plan = plan.caution(format!(
                "the mask {pattern} may cover other apps and runtimes too; removing it releases them as well"
            ));
        }
        Ok(plan)
    }
}

/// The masks of `installation`: `flatpak mask` lists one pattern per line.
fn masks_of(host: &Host, installation: &str) -> Result<Vec<String>, SourceError> {
    let listing = host.run_ok(&Cmd::new("flatpak").args(["mask".to_string(), installation_flag(installation)]))?;
    Ok(listing
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// The masks among `patterns` that cover the app or runtime `name`, whose ref is `flatpak_ref`
/// (`app/org.gimp.GIMP/x86_64/stable`): a pattern for its ID, or one for its whole ref.
fn matching<'p>(patterns: &'p [String], name: &'p str, flatpak_ref: &'p str) -> impl Iterator<Item = &'p String> {
    patterns
        .iter()
        .filter(move |pattern| wildcard_match(pattern, name) || wildcard_match(pattern, flatpak_ref))
}

/// The `flatpak remote-ls --updates` lines of `installation`, from its remotes or, when `cached`, from the summaries
/// flatpak fetched earlier; or flatpak's reason, without its `error: ` prefix.
fn remote_updates(host: &Host, installation: &str, cached: bool) -> Result<String, String> {
    let mut cmd = Cmd::new("flatpak")
        .args(["remote-ls", installation_flag(installation).as_str(), "--updates"])
        .timeout(CHECK_TIMEOUT);
    if cached {
        cmd = cmd.arg("--cached");
    }
    let output = host.run(&cmd.arg(UPDATE_COLUMNS)).map_err(|e| e.to_string())?;
    if output.success() {
        return Ok(output.stdout);
    }
    let stderr = output.stderr.trim();
    Err(stderr.strip_prefix("error: ").unwrap_or(stderr).to_string())
}

/// The option that picks an installation by the name `flatpak list` gives it.
fn installation_flag(installation: &str) -> String {
    match installation {
        "user" => "--user".to_string(),
        "system" => "--system".to_string(),
        name => format!("--installation={name}"),
    }
}

impl FileInstaller for FlatpakSource {
    /// For the user, as the user: no root, and it goes in the user's installation like the product's default (the
    /// spec's `flatpak install --user`).
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        let (flag, caution) = match file.format {
            "flatpakref" => {
                let origin = file
                    .package
                    .and_then(|package| package.origin.as_deref())
                    .unwrap_or("the repository it names");
                (
                    "--from",
                    format!("it is downloaded from {origin}, with the runtime it needs"),
                )
            }
            "flatpak-bundle" => (
                "--bundle",
                "the runtime it needs must be installed already, or come from a remote that is set up".to_string(),
            ),
            other => {
                return Err(SourceError::parse(
                    "Flatpak file format",
                    format!("not Flatpak's: {other}"),
                ));
            }
        };
        let argv = [
            "flatpak".to_string(),
            "install".into(),
            "--user".into(),
            "--noninteractive".into(),
            flag.into(),
            path_arg(host, file.path),
        ];
        Ok(InstallPlan::new(vec![Step::run(Actor::User, argv)]).caution(caution))
    }
}

impl Remover for FlatpakSource {
    /// `flatpak uninstall` of the exact installed ref in its installation, as the user: flatpak's system helper asks
    /// for authorisation itself. Runtimes are planned the same way.
    fn plan(&self, _host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let Some((installation, flatpak_ref)) = package.id.split_once('/') else {
            return Err(SourceError::parse(
                "flatpak package id",
                format!("no installation: {:?}", package.id),
            ));
        };
        let installation_flag = installation_flag(installation);
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(
                Actor::User,
                [
                    "flatpak".to_string(),
                    "uninstall".to_string(),
                    "--noninteractive".to_string(),
                    installation_flag,
                    flatpak_ref.to_string(),
                ],
            )],
        ))
    }
}

/// The runtimes and extensions no installed app uses, as `flatpak uninstall --unused` lists them for each installation:
/// it is answered `n` to its question, so it only lists. They are removed by exact ref, one `flatpak uninstall` for each
/// installation, as the user (flatpak's system helper asks for authorisation itself).
impl OrphanFinder for FlatpakSource {
    fn orphans(&self, host: &Host, installed: &[Package]) -> Result<OrphansFound, SourceError> {
        let mut installations: Vec<&str> = installed
            .iter()
            .filter_map(|package| package.id.split_once('/').map(|(installation, _)| installation))
            .collect();
        installations.sort_unstable();
        installations.dedup();
        let mut ids = Vec::new();
        for installation in installations {
            let cmd = Cmd::new("flatpak")
                .args(["uninstall", "--unused", installation_flag(installation).as_str()])
                .stdin("n\n")
                .timeout(CHECK_TIMEOUT);
            let output = host.run(&cmd)?;
            let listing = format!("{}\n{}", output.stdout, output.stderr);
            for (name, branch) in unused_refs(&listing) {
                let found = installed.iter().find(|package| {
                    let parts: Vec<&str> = package.id.split('/').collect();
                    matches!(parts[..], [place, _, id, _, tag] if place == installation && id == name && tag == branch)
                });
                if let Some(package) = found {
                    if !ids.contains(&package.id) {
                        ids.push(package.id.clone());
                    }
                }
            }
        }
        Ok(OrphansFound {
            by: "`flatpak uninstall --unused`".to_string(),
            ids,
        })
    }

    fn plan(&self, _: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError> {
        let mut steps = Vec::new();
        let mut installations: Vec<&str> = packages
            .iter()
            .filter_map(|package| package.id.split_once('/').map(|(installation, _)| installation))
            .collect();
        installations.sort_unstable();
        installations.dedup();
        for installation in installations {
            let mut argv = vec![
                "flatpak".to_string(),
                "uninstall".to_string(),
                "--noninteractive".to_string(),
                installation_flag(installation),
            ];
            argv.extend(packages.iter().filter_map(|package| {
                package
                    .id
                    .split_once('/')
                    .filter(|(place, _)| *place == installation)
                    .map(|(_, flatpak_ref)| flatpak_ref.to_string())
            }));
            steps.push(Step::run(Actor::User, argv));
        }
        Ok(RemovalPlan::new(Tier::PackageManager, steps))
    }
}

/// The `(id, branch)` of each row of the table `flatpak uninstall --unused` prints before it asks: a number and a dot,
/// then the ID and the branch (`  1.   org.freedesktop.Platform.GL.default   23.08   r`). Marks such as `[✓]` before
/// the ID are skipped; the header and the question are in the user's language and have no numbered rows.
fn unused_refs(listing: &str) -> Vec<(&str, &str)> {
    listing
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let number = words.next()?.strip_suffix('.')?;
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut words = words.filter(|word| !word.starts_with('['));
            Some((words.next()?, words.next()?))
        })
        .collect()
}

impl Dependants for FlatpakSource {
    /// The apps that run on `package` when it is a runtime, in whichever installation they are (flatpak looks
    /// runtimes up across installations). Limit: runtime extensions (GL drivers, locales, codecs) attach to a runtime
    /// without any app naming them, so they are not followed.
    fn dependants(&self, host: &Host, package: &Package) -> Result<Vec<String>, SourceError> {
        let parts: Vec<&str> = package.id.split('/').collect();
        let [_, "runtime", runtime, arch, branch] = parts[..] else {
            // Nothing runs on an app.
            return Ok(Vec::new());
        };
        let runtime_ref = format!("{runtime}/{arch}/{branch}");
        let listing = host.run_ok(&Cmd::new("flatpak").args(["list", "--app", APP_RUNTIME_COLUMNS]))?;
        apps_on_runtime(&listing, &runtime_ref)
    }
}

/// The ids of the apps in `listing` (`APP_RUNTIME_COLUMNS` output) running on `runtime_ref` (`<id>/<arch>/<branch>`).
fn apps_on_runtime(listing: &str, runtime_ref: &str) -> Result<Vec<String>, SourceError> {
    let mut apps = Vec::new();
    for line in listing.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [application, arch, branch, installation, runtime] = fields[..] else {
            return Err(SourceError::parse(
                "flatpak list --app output",
                format!("expected 5 fields: {line:?}"),
            ));
        };
        if runtime.trim() == runtime_ref {
            apps.push(format!("{installation}/app/{application}/{arch}/{branch}"));
        }
    }
    apps.sort();
    apps.dedup();
    Ok(apps)
}

/// `user_dir` is the logical path of the per-user installation.
fn parse_listing(listing: &str, user_dir: &Path) -> Result<Vec<Package>, SourceError> {
    let mut packages = Vec::new();
    for line in listing.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            application,
            name,
            description,
            version,
            branch,
            arch,
            origin,
            installation,
            size,
            options,
        ] = fields[..]
        else {
            return Err(SourceError::parse(
                "flatpak list output",
                format!("expected 10 fields: {line:?}"),
            ));
        };
        let runtime = options.split(',').any(|option| option == "runtime");
        let ref_kind = if runtime { "runtime" } else { "app" };
        let scope = if installation == "user" {
            Scope::User
        } else {
            Scope::System
        };
        let id = format!("{installation}/{ref_kind}/{application}/{arch}/{branch}");

        let mut package = Package::new(ID, id, application, scope);
        package.title = non_empty(name);
        package.summary = non_empty(description);
        package.version = non_empty(version);
        package.size_bytes = parse_human_size(size);
        package.origin = non_empty(origin);
        package.sandboxed = true;
        (package.kind, package.reason) = if runtime {
            (PackageKind::Runtime, InstallReason::Dependency)
        } else {
            // An app's Flatpak ID is its AppStream ID.
            package.app_ids = vec![application.to_string()];
            (PackageKind::App, InstallReason::Explicit)
        };
        let installation_dir = match installation {
            "system" => Some(Path::new(SYSTEM_DIR)),
            "user" => Some(user_dir),
            // Custom installations live wherever their configuration in /etc/flatpak/installations.d says.
            _ => None,
        };
        package.location = installation_dir.map(|dir| dir.join(ref_kind).join(application));
        packages.push(package);
    }
    Ok(packages)
}

fn non_empty(field: &str) -> Option<String> {
    Some(field.trim().to_string()).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::set_mtime;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    // Sizes use a no-break space between number and unit, as flatpak prints them.
    const LISTING: &str = "\
org.godotengine.Godot\tGodot Engine\tEasily create 2D and 3D games\t4.7.2\tstable\tx86_64\tflathub\tsystem\t171.8\u{a0}MB\tsystem,current
org.freedesktop.Platform.GL.default\tMesa\tMesa - The 3D Graphics Library\t26.2.7\t25.08\tx86_64\tflathub\tsystem\t462.0\u{a0}MB\tsystem,runtime
org.freedesktop.Platform.GL.default\tMesa (Extra)\tMesa - The 3D Graphics Library\t26.2.7\t25.08-extra\tx86_64\tflathub\tsystem\t462.1\u{a0}MB\tsystem,runtime
org.freedesktop.Platform.GL.nvidia-595-99-02\tnvidia-595-99-02\t\t\t1.4\tx86_64\tflathub\tsystem\t821.7\u{a0}MB\tsystem,runtime
com.github.tchx84.Flatseal\tFlatseal\tManage Flatpak permissions\t2.3.0\tstable\tx86_64\tflathub\tuser\t1.2\u{a0}MB\tuser,current
org.gnome.Platform\tGNOME Application Platform version 48\tShared libraries used by GNOME applications\t\t48\tx86_64\tflathub\tuser\t1.1\u{a0}GB\tuser,runtime
org.mozilla.firefox\tFirefox\tFast, Private & Safe Web Browser\t145.0\tstable\taarch64\tflathub\textra-disk\t270.3\u{a0}MB\textra-disk,current
";

    const UNUSED: &str = "Info: applications using the runtime org.freedesktop.Platform.GL.default branch 25.08-extra:\n\n\
        \x20       ID                                          Branch        Op\n\
        \x201.     org.freedesktop.Platform.GL.default         25.08-extra   r\n\
        \x202.     [\u{2713}] org.freedesktop.Platform.GL.nvidia-595-99-02  1.4   r\n\n\
        Proceed with these changes to the system installation? [Y/n]: \n";

    #[test]
    fn the_rows_of_the_table_flatpak_prints_before_it_asks_are_the_unused_refs() {
        assert_eq!(
            unused_refs(UNUSED),
            [
                ("org.freedesktop.Platform.GL.default", "25.08-extra"),
                ("org.freedesktop.Platform.GL.nvidia-595-99-02", "1.4"),
            ]
        );
        assert!(unused_refs("Nothing unused to uninstall\n").is_empty());
    }

    #[test]
    fn unused_runtimes_are_matched_to_installed_refs_and_removed_by_exact_ref_for_each_installation() {
        let user_dir = Path::new(HOME).join(".local/share/flatpak");
        let mut installed = parse_listing(LISTING, &user_dir).unwrap();
        installed.retain(|package| package.id.starts_with("system/") || package.id.starts_with("user/"));
        let runner = FakeRunner::new()
            .respond("flatpak uninstall --unused --system", UNUSED)
            .respond("flatpak uninstall --unused --user", "Nothing unused to uninstall\n");
        let host = Fixture::new().host(runner);

        let found = OrphanFinder::orphans(&FlatpakSource, &host, &installed).unwrap();

        assert_eq!(
            found.ids,
            [
                "system/runtime/org.freedesktop.Platform.GL.default/x86_64/25.08-extra",
                "system/runtime/org.freedesktop.Platform.GL.nvidia-595-99-02/x86_64/1.4",
            ]
        );
        let orphans: Vec<Package> = installed.into_iter().filter(|p| found.ids.contains(&p.id)).collect();
        let plan = OrphanFinder::plan(&FlatpakSource, &host, &orphans).unwrap();
        let [step] = &plan.steps[..] else {
            panic!("one installation, one step: {plan:?}")
        };
        assert!(
            matches!(&step.action, housekeeper_core::Action::Run { argv } if argv.join(" ")
            == "flatpak uninstall --noninteractive --system runtime/org.freedesktop.Platform.GL.default/x86_64/25.08-extra \
                runtime/org.freedesktop.Platform.GL.nvidia-595-99-02/x86_64/1.4")
        );
    }

    fn remote_ls(flag: &str) -> String {
        format!("flatpak remote-ls {flag} --updates {UPDATE_COLUMNS}")
    }

    fn unreachable(remote: &str) -> housekeeper_core::Output {
        housekeeper_core::Output {
            code: Some(1),
            stdout: String::new(),
            stderr: format!("error: Unable to load summary from remote {remote}: Could not resolve hostname\n"),
        }
    }

    #[test]
    fn each_installation_is_checked_and_an_unreachable_one_falls_back_to_flatpaks_cache() {
        // The line shape is `flatpak remote-ls --updates` output from a local test repository; a ref whose catalog
        // data names no version is told by its new commit.
        let runner = FakeRunner::new()
            .respond(
                &remote_ls("--system"),
                "app/org.godotengine.Godot/x86_64/stable\t4.7.3\tflathub\t1a2b3c4d5e6f\n\
                 runtime/org.freedesktop.Platform.GL.default/x86_64/25.08\t\tflathub\t5aa20f21ab8b\n\
                 app/org.example.NotInstalled/x86_64/stable\t1.0\tflathub\t0f0f0f0f0f0f\n",
            )
            .respond_with(&remote_ls("--user"), unreachable("flathub"))
            .respond(
                &format!("flatpak remote-ls --user --updates --cached {UPDATE_COLUMNS}"),
                "app/com.github.tchx84.Flatseal/x86_64/stable\t2.4.0\tflathub\t9e8d7c6b5a49\n",
            )
            .respond_with(&remote_ls("--installation=extra-disk"), unreachable("flathub"))
            .respond_with(
                &format!("flatpak remote-ls --installation=extra-disk --updates --cached {UPDATE_COLUMNS}"),
                housekeeper_core::Output {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "error: Unable to load summary from remote flathub: No cached summary for remote \
                             'flathub'\n"
                        .into(),
                },
            );
        let installed = parse_listing(LISTING, Path::new("/home/user/.local/share/flatpak")).unwrap();
        let host = Fixture::new().host(runner);
        let checked = Updater::check(&FlatpakSource, &host, &installed).unwrap();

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
                (
                    "system/app/org.godotengine.Godot/x86_64/stable",
                    Some("4.7.2"),
                    "4.7.3",
                    Some("flathub")
                ),
                (
                    "system/runtime/org.freedesktop.Platform.GL.default/x86_64/25.08",
                    Some("26.2.7"),
                    "commit 5aa20f21ab8b",
                    Some("flathub")
                ),
                (
                    "user/app/com.github.tchx84.Flatseal/x86_64/stable",
                    Some("2.3.0"),
                    "2.4.0",
                    Some("flathub")
                ),
            ]
        );
        assert_eq!(checked.data_from, None, "the cached summaries are of unknown age");
        assert_eq!(
            checked.warnings,
            [
                "could not fetch the remotes of the user installation (Unable to load summary from remote flathub: \
                 Could not resolve hostname); compared against flatpak's cached copy",
                "could not check the extra-disk installation: Unable to load summary from remote flathub: Could not \
                 resolve hostname",
            ]
        );

        let plan = Updater::plan(&FlatpakSource, &host, &installed, &checked.updates).unwrap();
        let commands: Vec<String> = plan
            .steps
            .iter()
            .map(|step| match &step.action {
                housekeeper_core::Action::Run { argv } if step.by == Actor::User => argv.join(" "),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            commands,
            [
                "flatpak update --noninteractive --system app/org.godotengine.Godot/x86_64/stable \
                 runtime/org.freedesktop.Platform.GL.default/x86_64/25.08",
                "flatpak update --noninteractive --user app/com.github.tchx84.Flatseal/x86_64/stable",
            ],
            "one step per installation, as the user"
        );
    }

    fn scan_with(vars: &[(&str, &str)]) -> Vec<Package> {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(&format!("flatpak list {COLUMNS}"), LISTING);
        FlatpakSource
            .inventory(&fixture.host_with_vars(runner, vars), &ScanContext::default())
            .unwrap()
    }

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn apps_are_explicit_and_runtimes_are_dependencies() {
        let packages = scan_with(&[]);
        assert_eq!(packages.len(), 7);
        let godot = find(&packages, "system/app/org.godotengine.Godot/x86_64/stable");
        assert_eq!(godot.name, "org.godotengine.Godot");
        assert_eq!(godot.title.as_deref(), Some("Godot Engine"));
        assert_eq!(godot.summary.as_deref(), Some("Easily create 2D and 3D games"));
        assert_eq!(godot.version.as_deref(), Some("4.7.2"));
        assert_eq!(godot.origin.as_deref(), Some("flathub"));
        assert_eq!(godot.size_bytes, Some(171_800_000));
        assert_eq!((godot.kind, godot.reason), (PackageKind::App, InstallReason::Explicit));
        assert_eq!(godot.scope, Scope::System);
        assert_eq!(
            godot.location.as_deref(),
            Some(Path::new("/var/lib/flatpak/app/org.godotengine.Godot"))
        );

        let mesa = find(
            &packages,
            "system/runtime/org.freedesktop.Platform.GL.default/x86_64/25.08",
        );
        assert_eq!(
            (mesa.kind, mesa.reason),
            (PackageKind::Runtime, InstallReason::Dependency)
        );
        assert_eq!(
            mesa.location.as_deref(),
            Some(Path::new(
                "/var/lib/flatpak/runtime/org.freedesktop.Platform.GL.default"
            ))
        );
    }

    #[test]
    fn branches_of_the_same_ref_stay_separate() {
        let packages = scan_with(&[]);
        let extra = find(
            &packages,
            "system/runtime/org.freedesktop.Platform.GL.default/x86_64/25.08-extra",
        );
        assert_eq!(extra.title.as_deref(), Some("Mesa (Extra)"));
        assert_eq!(extra.size_bytes, Some(462_100_000));
    }

    #[test]
    fn empty_columns_are_unknown() {
        let packages = scan_with(&[]);
        let nvidia = find(
            &packages,
            "system/runtime/org.freedesktop.Platform.GL.nvidia-595-99-02/x86_64/1.4",
        );
        assert_eq!(nvidia.version, None);
        assert_eq!(nvidia.summary, None);
        assert_eq!(nvidia.title.as_deref(), Some("nvidia-595-99-02"));
    }

    #[test]
    fn user_installation_lives_in_the_data_home() {
        let packages = scan_with(&[]);
        let flatseal = find(&packages, "user/app/com.github.tchx84.Flatseal/x86_64/stable");
        assert_eq!(flatseal.scope, Scope::User);
        assert_eq!(
            flatseal.location,
            Some(Path::new(HOME).join(".local/share/flatpak/app/com.github.tchx84.Flatseal"))
        );
        let gnome = find(&packages, "user/runtime/org.gnome.Platform/x86_64/48");
        assert_eq!((gnome.kind, gnome.scope), (PackageKind::Runtime, Scope::User));

        let packages = scan_with(&[("XDG_DATA_HOME", "/data/user")]);
        let flatseal = find(&packages, "user/app/com.github.tchx84.Flatseal/x86_64/stable");
        assert_eq!(
            flatseal.location.as_deref(),
            Some(Path::new("/data/user/flatpak/app/com.github.tchx84.Flatseal"))
        );
    }

    #[test]
    fn custom_installations_are_system_wide_without_a_known_location() {
        let packages = scan_with(&[]);
        let firefox = find(&packages, "extra-disk/app/org.mozilla.firefox/aarch64/stable");
        assert_eq!(firefox.scope, Scope::System);
        assert_eq!(firefox.location, None);
        assert_eq!(firefox.kind, PackageKind::App);
    }

    #[test]
    fn no_installed_refs_is_an_empty_inventory() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(&format!("flatpak list {COLUMNS}"), "");
        assert!(
            FlatpakSource
                .inventory(&fixture.host(runner), &ScanContext::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn malformed_output_is_an_error() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(&format!("flatpak list {COLUMNS}"), "org.example.App\tExample\n");
        assert!(matches!(
            FlatpakSource.inventory(&fixture.host(runner), &ScanContext::default()),
            Err(SourceError::Parse { .. })
        ));
    }

    #[test]
    fn a_runtimes_dependants_are_the_apps_on_its_branch() {
        let packages = scan_with(&[]);
        let apps = "\
org.godotengine.Godot\tx86_64\tstable\tsystem\torg.freedesktop.Platform/x86_64/25.08
com.github.tchx84.Flatseal\tx86_64\tstable\tuser\torg.gnome.Platform/x86_64/48
org.gnome.Builder\tx86_64\tstable\tsystem\torg.gnome.Platform/x86_64/47
";
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(&format!("flatpak list --app {APP_RUNTIME_COLUMNS}"), apps);
        let gnome = find(&packages, "user/runtime/org.gnome.Platform/x86_64/48");
        assert_eq!(
            Dependants::dependants(&FlatpakSource, &fixture.host(runner), gnome).unwrap(),
            ["user/app/com.github.tchx84.Flatseal/x86_64/stable"]
        );
    }

    #[test]
    fn apps_have_no_dependants() {
        let packages = scan_with(&[]);
        let fixture = Fixture::new();
        let godot = find(&packages, "system/app/org.godotengine.Godot/x86_64/stable");
        assert!(
            Dependants::dependants(&FlatpakSource, &fixture.host(FakeRunner::new()), godot)
                .unwrap()
                .is_empty()
        );
    }

    fn removal_argv(id: &str) -> Vec<Step> {
        let packages = scan_with(&[]);
        let fixture = Fixture::new();
        let plan = Remover::plan(&FlatpakSource, &fixture.host(FakeRunner::new()), find(&packages, id)).unwrap();
        assert_eq!(plan.tier, Tier::PackageManager);
        assert!(plan.blockers.is_empty());
        plan.steps
    }

    #[test]
    fn removal_uninstalls_the_exact_ref_from_its_installation() {
        assert_eq!(
            removal_argv("user/app/com.github.tchx84.Flatseal/x86_64/stable"),
            [Step::run(
                Actor::User,
                [
                    "flatpak",
                    "uninstall",
                    "--noninteractive",
                    "--user",
                    "app/com.github.tchx84.Flatseal/x86_64/stable"
                ]
            )]
        );
        assert_eq!(
            removal_argv("system/runtime/org.freedesktop.Platform.GL.default/x86_64/25.08-extra"),
            [Step::run(
                Actor::User,
                [
                    "flatpak",
                    "uninstall",
                    "--noninteractive",
                    "--system",
                    "runtime/org.freedesktop.Platform.GL.default/x86_64/25.08-extra"
                ]
            )]
        );
        assert_eq!(
            removal_argv("extra-disk/app/org.mozilla.firefox/aarch64/stable"),
            [Step::run(
                Actor::User,
                [
                    "flatpak",
                    "uninstall",
                    "--noninteractive",
                    "--installation=extra-disk",
                    "app/org.mozilla.firefox/aarch64/stable"
                ]
            )]
        );
    }

    #[test]
    fn probe_reads_the_version() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond("flatpak --version", "Flatpak 1.16.1\n");
        assert_eq!(
            FlatpakSource.probe(&fixture.host(runner)),
            Availability::Available {
                version: Some("1.16.1".into())
            }
        );
        assert!(matches!(
            FlatpakSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
    }

    mod files {
        use super::*;
        use crate::formats::test_support::inspect;
        use housekeeper_core::Fit;

        const REF: &str = "[Flatpak Ref]\nName=org.gnome.Calculator\nBranch=stable\nTitle=Calculator\n\
                           Url=https://dl.flathub.org/repo/\nIsRuntime=false\n";

        #[test]
        fn a_flatpakref_names_the_app_and_its_repository() {
            let found = inspect("ID=fedora\n", "calc.flatpakref", REF.as_bytes(), |_| {
                FakeRunner::new().respond("flatpak --version", "Flatpak 1.16.0\n")
            })
            .unwrap();
            assert_eq!(found.fit, Fit::Fits);
            let package = found.package.unwrap();
            assert_eq!(package.name.as_deref(), Some("org.gnome.Calculator"));
            assert_eq!(package.title.as_deref(), Some("Calculator"));
            assert_eq!(package.origin.as_deref(), Some("https://dl.flathub.org/repo/"));
        }

        #[test]
        fn without_flatpak_a_flatpakref_does_not_fit() {
            let found = inspect("ID=ubuntu\n", "calc.flatpakref", REF.as_bytes(), |_| FakeRunner::new()).unwrap();
            assert!(matches!(found.fit, Fit::SourceMissing { .. }), "{:?}", found.fit);
        }

        #[test]
        fn a_flatpakref_is_installed_for_the_user_and_names_the_copy_it_replaces() {
            let flatseal = "[Flatpak Ref]\nName=com.github.tchx84.Flatseal\nBranch=stable\n\
                            Url=https://dl.flathub.org/repo/\n";
            let found = inspect("ID=fedora\n", "flatseal.flatpakref", flatseal.as_bytes(), |_| {
                FakeRunner::new()
                    .respond("flatpak --version", "Flatpak 1.16.0\n")
                    .respond(&format!("flatpak list {COLUMNS}"), LISTING)
                    .respond("flatpak mask --system", "")
                    .respond("flatpak mask --user", "")
                    .respond("flatpak mask --installation=extra-disk", "")
            })
            .unwrap();
            let plan = found.install.unwrap();
            let [step] = &plan.steps[..] else {
                panic!("{:?}", plan.steps);
            };
            assert_eq!(step.by, Actor::User);
            let housekeeper_core::Action::Run { argv } = &step.action else {
                panic!("{:?}", step.action);
            };
            assert_eq!(
                &argv[..5],
                ["flatpak", "install", "--user", "--noninteractive", "--from"]
            );
            assert!(argv[5].ends_with("/Downloads/flatseal.flatpakref"), "{argv:?}");
            assert_eq!(plan.replaces.as_deref(), Some("2.3.0"));
            assert_eq!(
                plan.cautions,
                ["it is downloaded from https://dl.flathub.org/repo/, with the runtime it needs"]
            );
        }
    }

    #[test]
    fn fingerprint_follows_the_changed_files_and_is_none_without_installations() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new());
        assert_eq!(FlatpakSource.fingerprint(&host), None);
        let changed = "/var/lib/flatpak/.changed";
        fixture.file(changed, "");
        set_mtime(&host, changed, 1_000);
        let before = FlatpakSource.fingerprint(&host);
        assert!(before.is_some());
        set_mtime(&host, changed, 2_000);
        assert_ne!(FlatpakSource.fingerprint(&host), before);
    }

    #[test]
    fn masks_hold_apps_and_releasing_one_removes_every_mask_that_covers_it() {
        let flatpak = |id: &str, name: &str| Package::new(ID, id, name, Scope::User);
        let installed = [
            flatpak("user/app/org.gimp.GIMP/x86_64/stable", "org.gimp.GIMP"),
            flatpak("user/app/org.gnome.Maps/x86_64/stable", "org.gnome.Maps"),
            flatpak("system/runtime/org.gnome.Platform/x86_64/49", "org.gnome.Platform"),
        ];
        // How `flatpak mask` lists patterns (seen with flatpak 1.16).
        let runner = FakeRunner::new()
            .respond("flatpak mask --user", "  org.gnome.*\n  org.gimp.GIMP\n")
            .respond("flatpak mask --system", "");
        let host = Fixture::new().host(runner);
        let held: Vec<String> = Holds::held(&FlatpakSource, &host, &installed)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(held, [installed[0].id.clone(), installed[1].id.clone()]);

        let release = Holds::plan(&FlatpakSource, &host, &installed[1], false).unwrap();
        assert_eq!(
            release.steps,
            [Step::run(
                Actor::User,
                ["flatpak", "mask", "--user", "--remove", "org.gnome.*"]
            )]
        );
        assert_eq!(release.cautions.len(), 1, "the pattern covers more than this app");
        let hold = Holds::plan(&FlatpakSource, &host, &installed[2], true).unwrap();
        assert_eq!(
            hold.steps,
            [Step::run(
                Actor::User,
                ["flatpak", "mask", "--system", "org.gnome.Platform"]
            )]
        );
    }

    #[test]
    fn notes_come_from_the_catalog_data_of_the_apps_remote_in_its_installation() {
        let fixture = Fixture::new();
        fixture.file(
            "/var/lib/flatpak/appstream/flathub/x86_64/active/appstream.xml",
            crate::appstream::tests::CATALOG,
        );
        let host = fixture.host(FakeRunner::new());
        let app = |installation: &str| {
            let id = format!("{installation}/app/app.drey.Elastic/x86_64/stable");
            let mut package = Package::new(ID, id, "app.drey.Elastic", Scope::System);
            package.version = Some("1.0.2".into());
            package.origin = Some("flathub".into());
            package
        };
        let system = app("system");
        let notes = FlatpakSource
            .notes(&host, &system, &Update::of(&system, "1.0.3"))
            .unwrap()
            .unwrap();
        assert_eq!(notes.from, "flathub's catalog data");
        assert!(
            notes.text.starts_with("1.0.3 (2026-04-20)\nMinor fixes"),
            "{}",
            notes.text
        );
        // The per-user installation keeps its own catalogs, and has none here.
        let user = app("user");
        assert_eq!(
            FlatpakSource.notes(&host, &user, &Update::of(&user, "1.0.3")).unwrap(),
            None
        );
    }
}
