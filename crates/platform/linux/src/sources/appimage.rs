//! AppImages: single-file apps found in the places people usually keep them, and installed by keeping them in
//! `~/Applications` with a menu entry and their icon (decision D48). Their updates are looked up where their own update
//! information (`.upd_info`) or the user says their releases are (D61).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use housekeeper_core::text::wildcard_match;
use housekeeper_core::update_source::update_sources;
use housekeeper_core::{
    Action, Actor, Availability, Checked, DigestAlgorithm, FileDigest, FileInstaller, FilePackage, FileType, Host,
    InstallAfter, InstallFile, InstallPlan, InstallReason, Package, PackageKind, RemovalPlan, Remover, ScanContext,
    Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier, Update, UpdatePlan, UpdateSource, Updater,
};

use crate::desktop::{appimage_entry, icon_of};
use crate::files::{is_appimage, is_appimage_head, looks_like_version, resolve_symlinks, scope_of};
use crate::formats::{elf_machine, path_arg};
use crate::provider::{Context, FileFormat, LinuxSource, register};
use crate::published::{
    Lookups, compare_versions, free_path, github_digest, github_release, published_checksum, release_version,
};
use crate::{elf, squashfs, zsync};

pub const ID: SourceId = SourceId::new("appimage");

/// Directories scanned for AppImages, relative to the home directory. Their files only, not subdirectories.
const HOME_DIRS: &[&str] = &["Applications", "AppImages", ".local/bin", "bin", "Downloads", "Desktop"];

/// Where an installed AppImage is kept, relative to the home directory.
const APPLICATIONS: &str = "Applications";

/// Below `$XDG_DATA_HOME`: the icons taken out of the AppImages Housekeeper installs, one folder each.
const ICONS: &str = "icons/appimage";

/// Where an AppImage's own icon may be, at the root of its image, after the name its entry's `Icon` gives.
const ICON_EXTENSIONS: [&str; 4] = ["png", "svg", "svgz", "xpm"];

/// Home directories that are on the PATH, so an AppImage in (or linked from) them is a command.
const PATH_DIRS: &[&str] = &[".local/bin", "bin"];

/// Architecture and OS words release names carry around the version.
const PLATFORM_WORDS: &[&str] = &[
    "x86_64", "x86-64", "x86", "amd64", "x64", "aarch64", "arm64", "armhf", "armv7l", "i386", "i686", "linux",
    "linux64", "glibc", "anylinux",
];

/// The icon of a menu entry Housekeeper has no picture for: the desktop's own icon for a program.
const GENERIC_ICON: &str = "application-x-executable";

/// How a DwarFS image starts, which AppImages built with uruntime carry instead of SquashFS.
const DWARFS: &[u8] = b"DWARFS";

pub struct AppImageSource;

impl LinuxSource for AppImageSource {
    const FILES: &'static [FileFormat] = &[FileFormat {
        id: "appimage",
        title: "AppImage",
        suffixes: &[],
        matches: is_appimage_head,
        evidence: "an ELF program marked `AI` in its header, whatever its name",
        read: read_appimage_file,
    }];

    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(AppImageSource);

/// The name and version its file name gives (as the source lists it once kept), and the processor its ELF header
/// names. Nothing inside is run or unpacked.
fn read_appimage_file(_: &Host, path: &Path, head: &[u8]) -> Result<Option<FilePackage>, SourceError> {
    let file_name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    let (name, version) = name_and_version(&file_name);
    Ok(Some(FilePackage {
        name: Some(name),
        version,
        arch: elf_machine(head),
        ..FilePackage::default()
    }))
}

impl Source for AppImageSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::new("appimage", "AppImage", SourceKind::Portable)
            .evidence("an AppImage file (told by its ELF header) in a folder where AppImages are kept")
    }

    fn probe(&self, _host: &Host) -> Availability {
        Availability::Available { version: None }
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let home = host.home();
        let mut dirs: Vec<PathBuf> = HOME_DIRS.iter().map(|dir| home.join(dir)).collect();
        for entry in host.read_dir(home.join("Applications"))? {
            if entry.file_type == Some(FileType::Dir) {
                dirs.push(entry.path);
            }
        }
        dirs.push(PathBuf::from("/opt"));
        let path_dirs: Vec<PathBuf> = PATH_DIRS.iter().map(|dir| home.join(dir)).collect();

        let mut packages: Vec<Package> = Vec::new();
        let mut by_target: HashMap<PathBuf, usize> = HashMap::new();
        for dir in &dirs {
            for entry in host.read_dir(dir)? {
                if !matches!(entry.file_type, Some(FileType::File { .. })) || !is_appimage(host, &entry.path) {
                    continue;
                }
                let target = resolve_symlinks(host, &entry.path);
                let index = match by_target.get(&target) {
                    Some(&index) => index,
                    None => {
                        packages.push(package(host, &target));
                        by_target.insert(target, packages.len() - 1);
                        packages.len() - 1
                    }
                };
                if path_dirs.contains(dir) && !packages[index].commands.contains(&entry.name) {
                    packages[index].commands.push(entry.name);
                }
            }
        }
        Ok(packages)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn file_installer(&self) -> Option<&dyn FileInstaller> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// Each AppImage is looked up where the user said its releases are (`housekeeper update-source`), else where its
/// own update information (`.upd_info`) says. A build found through a `.zsync` file is new when its SHA-1 differs from
/// the installed file's; one the user's GitHub repository names, when its release's version is newer than the one in
/// the file's name (or, without one, when its file name differs). AppImages that say nowhere are named in one warning.
impl Updater for AppImageSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let chosen = update_sources(host)?;
        let mut lookups = Lookups::default();
        let mut nowhere = Vec::new();
        for package in installed {
            let Some(path) = &package.location else {
                continue;
            };
            let lookup = match chosen.get(&format!("{ID}:{}", package.name)) {
                Some(source) => Lookup::GitHub(source.clone()),
                None => match update_information(host, path) {
                    Ok(Some(info)) => match lookup_of(&info) {
                        Ok(lookup) => lookup,
                        Err(why) => {
                            lookups.warn(format!("{}: {why}", package.name));
                            continue;
                        }
                    },
                    Ok(None) => {
                        nowhere.push(package.name.as_str());
                        continue;
                    }
                    Err(error) => {
                        lookups.failed(package, error);
                        continue;
                    }
                },
            };
            let found = newer(host, package, path, &lookup).map(|found| found.map(|found| found.update));
            lookups.answered(package, found);
        }
        if !nowhere.is_empty() {
            let (say, they) = if nowhere.len() == 1 {
                ("says", "it is")
            } else {
                ("say", "they are")
            };
            lookups.warn(format!(
                "{} {say} nowhere where newer releases are, so {they} not checked; `housekeeper update-source` can \
                 name the GitHub repository that publishes one",
                nowhere.join(", ")
            ));
        }
        lookups.finish()
    }

    /// Each new build is downloaded into Housekeeper's folder for downloads, checked against the checksum its publisher gives, and
    /// then installed as `housekeeper install` installs a file, in place of the copy it updates (D61). That install has
    /// its own plan, shown when the download is there.
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let chosen = update_sources(host)?;
        let downloads = host.update_downloads();
        let mut plan = UpdatePlan::new(updates, Vec::new());
        let mut taken: Vec<PathBuf> = Vec::new();
        for update in updates {
            let Some((package, path)) = installed
                .iter()
                .find(|package| package.id == update.id)
                .and_then(|package| Some((package, package.location.as_ref()?)))
            else {
                continue;
            };
            let lookup = match chosen.get(&format!("{ID}:{}", package.name)) {
                Some(source) => Some(Lookup::GitHub(source.clone())),
                None => update_information(host, path)?.and_then(|info| lookup_of(&info).ok()),
            };
            let found = match lookup.map(|lookup| newer(host, package, path, &lookup)) {
                Some(Ok(Some(found))) => found,
                Some(Err(error)) => {
                    plan.blockers.push(format!("{}: {}", update.name, error.reason()));
                    continue;
                }
                _ => {
                    plan.blockers
                        .push(format!("{} has no newer build any more", update.name));
                    continue;
                }
            };
            let to = free_path(host, &downloads, &file_name_of(&found.url), &taken);
            if found.digest.is_none() {
                plan.cautions.push(format!(
                    "{}'s release publishes no checksum, so only the HTTPS connection vouches for the download",
                    update.name
                ));
            }
            plan.steps.push(Step::download(found.url, &to, found.digest));
            plan.installs.push(InstallAfter {
                file: to.clone(),
                replacing: package.id.clone(),
            });
            taken.push(to);
        }
        if !plan.installs.is_empty() {
            plan.cautions.push(
                "each download is then installed as `housekeeper install` installs a file, after its plan is shown: \
                 it replaces the copy it updates, which goes to the Trash with its menu entry and icon"
                    .to_string(),
            );
        }
        Ok(plan)
    }

    fn takes_update_source(&self) -> bool {
        true
    }
}

/// Where an AppImage's newer build is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lookup {
    /// A `.zsync` file (update information `zsync|<url>`).
    Zsync(String),
    /// The `.zsync` file of a GitHub release (`gh-releases-zsync|<owner>|<repo>|<tag or latest>|<file name pattern>`).
    GitHubZsync {
        repo: String,
        tag: Option<String>,
        pattern: String,
    },
    /// The latest GitHub release's file the user named.
    GitHub(UpdateSource),
}

/// The AppImage's update information: its `.upd_info` section up to the first NUL, when not empty.
fn update_information(host: &Host, path: &Path) -> Result<Option<String>, SourceError> {
    let Some(section) = elf::section(host, path, ".upd_info")? else {
        return Ok(None);
    };
    let end = section.iter().position(|byte| *byte == 0).unwrap_or(section.len());
    let info = String::from_utf8_lossy(&section[..end]).trim().to_string();
    Ok(Some(info).filter(|info| !info.is_empty()))
}

/// What update information says, by the AppImage specification; or why Housekeeper does not look it up.
fn lookup_of(info: &str) -> Result<Lookup, String> {
    let parts: Vec<&str> = info.split('|').collect();
    match parts.as_slice() {
        ["zsync", url] if url.starts_with("https://") => Ok(Lookup::Zsync(url.to_string())),
        ["zsync", url] => Err(format!(
            "its update information names {url}, which is not an https:// address, so it is not checked"
        )),
        ["gh-releases-zsync", owner, repo, tag, pattern] => Ok(Lookup::GitHubZsync {
            repo: format!("{owner}/{repo}"),
            tag: Some(tag.to_string()).filter(|tag| tag != "latest"),
            pattern: pattern.to_string(),
        }),
        _ => Err(format!(
            "its update information ({}) is of a kind Housekeeper does not read, so it is not checked",
            parts.first().unwrap_or(&"")
        )),
    }
}

/// A newer build: the update, where its file is, and the checksum its publisher gives.
struct Found {
    update: Update,
    url: String,
    digest: Option<FileDigest>,
}

/// The update `lookup` finds for the AppImage at `path`; `None` when the installed file is the newest.
fn newer(host: &Host, package: &Package, path: &Path, lookup: &Lookup) -> Result<Option<Found>, SourceError> {
    let missing = |what: String| SourceError::parse(package.name.as_str(), what);
    match lookup {
        Lookup::Zsync(url) => by_zsync(host, package, path, url, None, None),
        Lookup::GitHubZsync { repo, tag, pattern } => {
            let Some(release) = github_release(host, repo, tag.as_deref())? else {
                return Ok(None);
            };
            let zsync = release
                .assets
                .iter()
                .find(|asset| wildcard_match(pattern, &asset.name))
                .ok_or_else(|| {
                    missing(format!(
                        "no file of {repo}'s release {} is named like {pattern}",
                        release.tag
                    ))
                })?;
            // The build itself sits beside its `.zsync` file; GitHub gives its SHA-256.
            let build = zsync.name.strip_suffix(".zsync").unwrap_or(&zsync.name);
            let digest = release
                .assets
                .iter()
                .find(|asset| asset.name == build)
                .and_then(github_digest);
            let version = Some(release_version(&release.tag));
            by_zsync(host, package, path, &zsync.url, version, digest)
        }
        Lookup::GitHub(source) => {
            let Some(release) = github_release(host, &source.github, None)? else {
                return Ok(None);
            };
            let mut matching: Vec<_> = release
                .assets
                .iter()
                .filter(|asset| wildcard_match(&source.pattern, &asset.name))
                .collect();
            // `Obsidian-*.AppImage` also matches `Obsidian-1.7.4-arm64.AppImage`: keep the files for this processor.
            if matching.len() > 1 {
                if let Some(machine) = elf_machine(&host.read_head(path, 64)?) {
                    matching.retain(|asset| !for_other_machine(&asset.name, &machine));
                }
            }
            let asset = match matching.as_slice() {
                [asset] => *asset,
                [] => {
                    return Err(missing(format!(
                        "no file of {}'s release {} is named like {}",
                        source.github, release.tag, source.pattern
                    )));
                }
                _ => {
                    return Err(missing(format!(
                        "several files of {}'s release {} are named like {}; name one with a narrower pattern",
                        source.github, release.tag, source.pattern
                    )));
                }
            };
            let version = release_version(&release.tag);
            let file_name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
            let is_newer = match package.version.as_deref() {
                Some(installed) => compare_versions(&version, installed) == Ordering::Greater,
                None => asset.name != file_name,
            };
            if !is_newer {
                return Ok(None);
            }
            let digest = match github_digest(asset) {
                Some(digest) => Some(digest),
                None => published_checksum(host, &release.assets, &asset.name)?,
            };
            let mut update = Update::of(package, version);
            update.origin = Some(format!("github.com/{}", source.github));
            Ok(Some(Found {
                update,
                url: asset.url.clone(),
                digest,
            }))
        }
    }
}

/// The update a `.zsync` file at `url` describes, when its build is not the installed file; `version` is the release's,
/// else the one its file name gives, else its file name. The download is checked against `digest`, else against the
/// SHA-1 the `.zsync` file gives.
fn by_zsync(
    host: &Host,
    package: &Package,
    path: &Path,
    url: &str,
    version: Option<String>,
    digest: Option<FileDigest>,
) -> Result<Option<Found>, SourceError> {
    let Some(header) = zsync::fetch(host, url)? else {
        return Err(SourceError::parse(url, "there is no such .zsync file"));
    };
    if header.sha1.eq_ignore_ascii_case(&host.sha1(path)?) {
        return Ok(None);
    }
    let version = version
        .or_else(|| header.filename.as_deref().and_then(|name| name_and_version(name).1))
        .or_else(|| header.filename.clone())
        .unwrap_or_else(|| "a newer build".to_string());
    let mut update = Update::of(package, version);
    update.origin = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .map(str::to_string);
    let digest = digest.or_else(|| {
        Some(FileDigest {
            algorithm: DigestAlgorithm::Sha1,
            hex: header.sha1.to_ascii_lowercase(),
            from: "its .zsync file".to_string(),
        })
    });
    Ok(Some(Found {
        update,
        url: zsync::file_url(url, &header),
        digest,
    }))
}

/// The file name at the end of `url`, with `%XX` escapes undone.
fn file_name_of(url: &str) -> String {
    let last = url.rsplit('/').next().unwrap_or(url);
    let last = last.split(['?', '#']).next().unwrap_or(last);
    let bytes = last.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%')
            .then(|| last.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                decoded.push(byte);
                index += 3;
            }
            None => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }
    let name = String::from_utf8_lossy(&decoded).replace('/', "_");
    if name.is_empty() {
        "download.AppImage".to_string()
    } else {
        name
    }
}

/// Whether a release file's name names a processor other than `machine` (as [`elf_machine`] names them).
fn for_other_machine(name: &str, machine: &str) -> bool {
    const MACHINES: [(&str, &[&str]); 5] = [
        ("x86_64", &["amd64", "x64"]),
        ("aarch64", &["aarch64", "arm64"]),
        ("arm", &["armhf", "armv7l", "armv7"]),
        ("x86", &["i386", "i686"]),
        ("riscv64", &["riscv64"]),
    ];
    let lower = name
        .to_ascii_lowercase()
        .replace("x86_64", "amd64")
        .replace("x86-64", "amd64");
    let words: Vec<&str> = lower.split(['-', '_', '.']).collect();
    MACHINES
        .iter()
        .filter(|(other, _)| *other != machine)
        .any(|(_, names)| names.iter().any(|name| words.contains(name)))
}

/// An AppImage is removed by its convention: the file itself, then the launchers made for it (those that start it,
/// directly or through a symlink) and the icon folders Housekeeper made for those. Launcher files they hide are left
/// alone: they were not made for this file and may belong to a package.
impl Remover for AppImageSource {
    fn plan(&self, host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let file = package.location.clone().unwrap_or_else(|| PathBuf::from(&package.id));
        let by = |path: &Path| {
            if path.starts_with(host.home()) {
                Actor::User
            } else {
                Actor::Helper
            }
        };
        let mut steps = vec![Step::trash(by(&file), &file)];
        let launchers = package.launchers.iter().filter(|launcher| {
            launcher
                .program
                .as_deref()
                .is_some_and(|program| program == file || resolve_symlinks(host, program) == file)
        });
        let icons = host.data_home().join(ICONS);
        let mut folders: Vec<PathBuf> = Vec::new();
        for launcher in launchers {
            steps.push(Step::trash(by(&launcher.path), &launcher.path));
            let folder = launcher
                .icon
                .as_deref()
                .and_then(|icon| Path::new(icon).strip_prefix(&icons).ok())
                .and_then(|inside| inside.components().next())
                .map(|first| icons.join(first));
            if let Some(folder) = folder.filter(|folder| !folders.contains(folder) && host.exists(folder)) {
                folders.push(folder);
            }
        }
        // The folder named after the app is the one install makes, whatever its entry's icon is now: a changed icon
        // (D56) points elsewhere, and the extracted one would stay behind and block installing the app again.
        let own = icons.join(slug(&package.name));
        if !folders.contains(&own) && host.exists(&own) {
            folders.push(own);
        }
        steps.extend(folders.iter().map(|folder| Step::trash(Actor::User, folder)));
        Ok(RemovalPlan::new(Tier::FormatConvention, steps))
    }
}

/// An AppImage is installed by its convention, as the user (D48): moved into `~/Applications` (unless it is there
/// already), made executable, its icon taken out of its image into a folder of its own, and a menu entry written that
/// starts it, made from the entry it carries. An image Housekeeper cannot read because it is DwarFS gives up its icon
/// to the AppImage's own `--appimage-extract`, run once after the plan is confirmed (D55); without any icon the entry
/// shows the desktop's generic one. Installing it does not touch other copies of the same app, except the one a new
/// build replaces (D61): that copy is removed first, as `housekeeper remove` would, so its place is free.
impl FileInstaller for AppImageSource {
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        let applications = host.home().join(APPLICATIONS);
        let file_name = file
            .path
            .file_name()
            .ok_or_else(|| SourceError::parse("AppImage path", file.path.display().to_string()))?;
        let target = if file.path.starts_with(&applications) {
            file.path.to_path_buf()
        } else {
            applications.join(file_name)
        };
        let name = file
            .package
            .and_then(|package| package.name.clone())
            .unwrap_or_else(|| file_name.to_string_lossy().into_owned());
        let slug = slug(&name);
        let entry_path = host
            .data_home()
            .join("applications")
            .join(format!("appimage-{slug}.desktop"));
        let icon_dir = host.data_home().join(ICONS).join(&slug);
        let mut steps = match file.replacing {
            Some(old) => Remover::plan(self, host, old)?.steps,
            None => Vec::new(),
        };
        let freed: Vec<PathBuf> = steps
            .iter()
            .filter_map(|step| match &step.action {
                Action::Trash { path } => Some(path.clone()),
                _ => None,
            })
            .collect();
        let mut blockers = Vec::new();
        let mut cautions = Vec::new();
        if let Some(old) = file.replacing {
            cautions.push(format!(
                "it replaces {}{}, which goes to the Trash first with its menu entry and icon",
                old.location.as_deref().unwrap_or(Path::new(&old.id)).display(),
                old.version.as_deref().map(|v| format!(" ({v})")).unwrap_or_default()
            ));
        }
        let is_taken = |path: &Path| host.symlink_metadata(path).is_some() && !freed.iter().any(|free| free == path);
        let taken = |path: &Path| format!("{} is there already; remove what is there first", path.display());
        if target != file.path {
            if is_taken(&target) {
                blockers.push(taken(&target));
            } else if !same_file_system(host, file.path, &applications) {
                blockers.push(format!(
                    "it is on another file system than {}, where it would be kept; move it into your home folder first",
                    applications.display()
                ));
            }
            steps.push(Step::move_file(Actor::User, file.path, &target));
        }
        steps.push(Step::run(
            Actor::User,
            ["chmod".to_string(), "u+x".into(), path_arg(host, &target)],
        ));
        let (inside, extract) = match inside(host, file.path) {
            Ok(inside) => (inside, None),
            Err(Unreadable::Format(why)) => (Inside::default(), Some(why)),
            Err(Unreadable::Other(why)) => {
                cautions.push(format!(
                    "its menu entry is named after its file and has a generic icon: {why}"
                ));
                (Inside::default(), None)
            }
        };
        // Steps after the menu entry: a failing extractor then leaves a working app, only without its icon.
        let mut after_entry = Vec::new();
        let icon = if let Some((offset, member)) = inside.icon {
            match icon_folder(host, &entry_path, is_taken(&icon_dir)) {
                IconFolder::Free => {}
                IconFolder::Stale => {
                    steps.push(Step::trash(Actor::User, &icon_dir));
                    cautions.push(stale_icon_caution(&icon_dir));
                }
                IconFolder::InUse => blockers.push(taken(&icon_dir)),
            }
            // unsquashfs makes its destination folder, but not the folders above it.
            let icons = host.data_home().join(ICONS);
            steps.push(Step::run(
                Actor::User,
                ["mkdir".to_string(), "-p".into(), path_arg(host, &icons)],
            ));
            steps.push(Step::run(
                Actor::User,
                [
                    "unsquashfs".to_string(),
                    "-o".into(),
                    offset.to_string(),
                    "-q".into(),
                    "-n".into(),
                    "-no-xattrs".into(),
                    "-d".into(),
                    path_arg(host, &icon_dir),
                    path_arg(host, &target),
                    member.clone(),
                ],
            ));
            icon_dir.join(member).to_string_lossy().into_owned()
        } else if let Some(why) = extract {
            match icon_folder(host, &entry_path, is_taken(&icon_dir)) {
                IconFolder::Free => {}
                IconFolder::Stale => {
                    steps.push(Step::trash(Actor::User, &icon_dir));
                    cautions.push(stale_icon_caution(&icon_dir));
                }
                IconFolder::InUse => blockers.push(taken(&icon_dir)),
            }
            steps.push(Step::run(
                Actor::User,
                ["mkdir".to_string(), "-p".into(), path_arg(host, &icon_dir)],
            ));
            // Both runtimes extract into `squashfs-root` in the folder they run in (uruntime's is a link to `AppDir`).
            // `.DirIcon` is the AppImage's icon, a PNG by the AppImage specification.
            let kept = icon_dir.join(format!("{slug}.png"));
            after_entry.push(Step::run(
                Actor::User,
                [
                    "env".to_string(),
                    "-C".into(),
                    path_arg(host, &icon_dir),
                    path_arg(host, &target),
                    "--appimage-extract".into(),
                    ".DirIcon".into(),
                ],
            ));
            after_entry.push(Step::move_file(
                Actor::User,
                icon_dir.join("squashfs-root").join(".DirIcon"),
                &kept,
            ));
            cautions.push(format!(
                "Housekeeper cannot read inside it ({why}), so after you confirm it runs the AppImage's own program \
                 once, the one that starts the app, to take out its icon (--appimage-extract .DirIcon); its menu \
                 entry is named after its file"
            ));
            kept.to_string_lossy().into_owned()
        } else {
            GENERIC_ICON.to_string()
        };
        if is_taken(&entry_path) {
            blockers.push(taken(&entry_path));
        }
        let contents = appimage_entry(inside.entry.as_deref(), &target, &name, &icon);
        steps.push(Step::write_file(Actor::User, &entry_path, contents));
        steps.extend(after_entry);
        let mut plan = InstallPlan::new(steps);
        plan.blockers = blockers;
        plan.cautions = cautions;
        Ok(plan)
    }

    fn replaces_installed(&self) -> bool {
        false
    }
}

/// What an AppImage carries that its menu entry uses: its own desktop entry, and its icon as a file of its image with
/// the image's offset.
#[derive(Debug, Default)]
struct Inside {
    entry: Option<String>,
    icon: Option<(u64, String)>,
}

/// Why Housekeeper could not read inside an AppImage.
enum Unreadable {
    /// Its image is DwarFS, which Housekeeper does not read but the AppImage's own runtime extracts.
    Format(String),
    /// What reading needs is missing or failed (no `unsquashfs`, a type 1 image, a damaged one).
    Other(String),
}

/// Reads, with `unsquashfs`, the desktop entry at the root of a type 2 AppImage's SquashFS image and the icon its
/// `Icon` names there (any of [`ICON_EXTENSIONS`]), or else its `.DirIcon`; links inside the image are followed. A
/// DwarFS AppImage that carries a SquashFS image of these files first (uruntime's metadata sidecar) is read the same
/// way.
fn inside(host: &Host, path: &Path) -> Result<Inside, Unreadable> {
    let other = |e: SourceError| Unreadable::Other(e.to_string());
    let head = host.read_head(path, 64).map_err(other)?;
    if head.get(10) != Some(&2) {
        return Err(Unreadable::Other(
            "it is a type 1 AppImage, whose ISO 9660 image Housekeeper does not read".into(),
        ));
    }
    let offset = elf::end(&head).ok_or_else(|| Unreadable::Other("its ELF header ends early".into()))?;
    if host.read_at(path, offset, DWARFS.len()).map_err(other)? == DWARFS {
        return Err(Unreadable::Format(
            "its files are in a DwarFS image, which Housekeeper does not read".into(),
        ));
    }
    if !host.has_program("unsquashfs") {
        return Err(Unreadable::Other(
            "unsquashfs (from squashfs-tools) is not installed to read inside it".into(),
        ));
    }
    let members = squashfs::list(host, path, offset).map_err(other)?;
    let entry = members
        .iter()
        .find(|member| !member.path.contains('/') && member.path.ends_with(".desktop"))
        .map(|member| squashfs::cat(host, path, offset, &member.path))
        .transpose()
        .map_err(other)?;
    let named = entry
        .as_deref()
        .and_then(icon_of)
        .filter(|icon| !icon.contains('/'))
        .map(|icon| ICON_EXTENSIONS.map(|extension| format!("{icon}.{extension}")))
        .into_iter()
        .flatten();
    let icon = named
        .chain([".DirIcon".to_string()])
        .find_map(|candidate| squashfs::resolve(&members, &candidate))
        .map(|member| (offset, member));
    Ok(Inside { entry, icon })
}

/// Whether `file` is on the file system of `dir`, or of the nearest folder above it that exists; `true` when that
/// cannot be told.
fn same_file_system(host: &Host, file: &Path, dir: &Path) -> bool {
    let device = |path: &Path| host.metadata(path).map(|meta| meta.dev());
    let folder = dir.ancestors().find(|folder| host.is_dir(folder));
    match (device(file), folder.and_then(device)) {
        (Some(file), Some(folder)) => file == folder,
        _ => true,
    }
}

/// What is in the way of the app's icon folder.
enum IconFolder {
    /// Nothing, or it is freed by the plan.
    Free,
    /// Something nothing uses: the menu entry that named it is gone, so it is an earlier install's folder that
    /// removing the app left behind.
    Stale,
    /// Something the app's menu entry is there for: another install's.
    InUse,
}

fn icon_folder(host: &Host, entry_path: &Path, taken: bool) -> IconFolder {
    match (taken, host.symlink_metadata(entry_path).is_some()) {
        (false, _) => IconFolder::Free,
        (true, false) => IconFolder::Stale,
        (true, true) => IconFolder::InUse,
    }
}

/// Why a stale icon folder goes to the Trash first.
fn stale_icon_caution(icon_dir: &Path) -> String {
    format!(
        "{} was left behind by an earlier install and no menu entry uses it: it goes to the Trash first",
        icon_dir.display()
    )
}

/// A name for files made for an app: lowercase letters and digits, other runs of characters as one `-`.
fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() { "app".into() } else { slug }
}

fn package(host: &Host, path: &Path) -> Package {
    let file_name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let (name, version) = name_and_version(&file_name);
    let mut package = Package::new(ID, path.to_string_lossy(), name, scope_of(host, path));
    package.version = version;
    package.kind = PackageKind::App;
    package.reason = InstallReason::Explicit;
    package.location = Some(path.to_path_buf());
    if let Some(meta) = host.metadata(path) {
        package.size_bytes = Some(meta.len());
        package.installed_at = Some(meta.mtime());
    }
    package
}

/// Name and version from a release file name: `Joplin-3.0.15-x86_64.AppImage` → (`Joplin`, `3.0.15`).
///
/// Words are separated by `-` or `_`. The version starts at the first later word that begins with a digit (or `v` and
/// a digit) and runs until an architecture or OS word; those words are dropped from the name.
fn name_and_version(file_name: &str) -> (String, Option<String>) {
    let stem = strip_suffix_ignore_case(file_name, ".appimage").unwrap_or(file_name);
    let words = words(stem);
    let is_platform = |&(start, end): &(usize, usize)| {
        PLATFORM_WORDS
            .iter()
            .any(|word| stem[start..end].eq_ignore_ascii_case(word))
    };
    let version_at = words
        .iter()
        .enumerate()
        .skip(1)
        .find(|&(_, &(start, end))| looks_like_version(&stem[start..end]))
        .map(|(index, _)| index);

    let name_words = &words[..version_at.unwrap_or(words.len())];
    let name = match name_words.iter().rposition(|word| !is_platform(word)) {
        Some(last) => &stem[name_words[0].0..name_words[last].1],
        None => stem,
    };
    let version = version_at.map(|first| {
        let last = words[first..]
            .iter()
            .position(is_platform)
            .map_or(words.len() - 1, |offset| first + offset - 1);
        let text = &stem[words[first].0..words[last].1];
        text.strip_prefix(['v', 'V']).unwrap_or(text).to_string()
    });
    (name.to_string(), version)
}

/// Byte ranges of the `-`/`_`-separated words, keeping `x86_64` and `x86-64` whole.
fn words(stem: &str) -> Vec<(usize, usize)> {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for (index, c) in stem.char_indices().chain([(stem.len(), '-')]) {
        if c != '-' && c != '_' {
            continue;
        }
        if index > start {
            match words.last_mut() {
                Some(last) if stem[last.0..last.1].eq_ignore_ascii_case("x86") && &stem[start..index] == "64" => {
                    last.1 = index;
                }
                _ => words.push((start, index)),
            }
        }
        start = index + 1;
    }
    words
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let split = text.len().checked_sub(suffix.len())?;
    let (head, tail) = (text.get(..split)?, text.get(split..)?);
    (tail.eq_ignore_ascii_case(suffix) && !head.is_empty()).then_some(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::Scope;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    /// Start of an ELF header with the AppImage type 2 marker.
    const TYPE2: &[u8] = b"\x7fELF\x02\x01\x01\x00AI\x02\x00\x00\x00\x00\x00";
    const TYPE1: &[u8] = b"\x7fELF\x02\x01\x01\x00AI\x01\x00\x00\x00\x00\x00";
    /// A plain ELF executable: zero padding where AppImages put their marker.
    const PLAIN_ELF: &[u8] = b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00";

    fn scan(fixture: &Fixture) -> Vec<Package> {
        AppImageSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap()
    }

    fn ids(packages: &[Package]) -> Vec<&str> {
        packages.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn file_names_give_name_and_version() {
        let cases = [
            ("Obsidian-1.6.7.AppImage", "Obsidian", Some("1.6.7")),
            ("Joplin-3.0.15-x86_64.AppImage", "Joplin", Some("3.0.15")),
            ("nvim.appimage", "nvim", None),
            ("appimagetool-x86_64.AppImage", "appimagetool", None),
            ("LM-Studio-0.3.5-2-x64.AppImage", "LM-Studio", Some("0.3.5-2")),
            (
                "FreeCAD_1.0.0-conda-Linux-x86_64-py311.AppImage",
                "FreeCAD",
                Some("1.0.0-conda"),
            ),
            ("tool-linux-amd64-v2.4.AppImage", "tool", Some("2.4")),
            (
                "Cursor-0.42.3-build-241016kz7gs-x86_64.AppImage",
                "Cursor",
                Some("0.42.3-build-241016kz7gs"),
            ),
            ("0ad-0.0.26-x86-64.AppImage", "0ad", Some("0.0.26")),
            ("Pinta-3.1.2-anylinux-x86_64.AppImage", "Pinta", Some("3.1.2")),
            ("krita", "krita", None),
            (".AppImage", ".AppImage", None),
        ];
        for (file, name, version) in cases {
            let (got_name, got_version) = name_and_version(file);
            assert_eq!((got_name.as_str(), got_version.as_deref()), (name, version), "{file}");
        }
    }

    #[test]
    fn only_files_with_the_appimage_marker_are_listed() {
        let fixture = Fixture::new();
        fixture.executable(&format!("{HOME}/Applications/Obsidian-1.6.7.AppImage"), TYPE2);
        fixture.executable(&format!("{HOME}/Applications/old/Legacy-1.0.AppImage"), TYPE1);
        fixture.executable(&format!("{HOME}/Applications/old/deeper/Hidden-1.0.AppImage"), TYPE2);
        fixture.executable(&format!("{HOME}/.local/bin/rg"), PLAIN_ELF);
        fixture.file(&format!("{HOME}/Downloads/notes.txt"), "AI\x02");
        fixture.file(&format!("{HOME}/Downloads/tiny"), b"\x7fEL");
        fixture.file(&format!("{HOME}/Downloads/truncated"), b"\x7fELF\x02");
        fixture.file(&format!("{HOME}/Downloads/Joplin-3.0.15-x86_64.AppImage"), TYPE2);
        fixture.executable("/opt/Tool.AppImage", TYPE2);
        fixture.executable("/opt/nested/Inner.AppImage", TYPE2);
        let packages = scan(&fixture);
        assert_eq!(
            ids(&packages),
            [
                "/home/user/Applications/Obsidian-1.6.7.AppImage",
                "/home/user/Downloads/Joplin-3.0.15-x86_64.AppImage",
                "/home/user/Applications/old/Legacy-1.0.AppImage",
                "/opt/Tool.AppImage",
            ]
        );
        let obsidian = &packages[0];
        assert_eq!(obsidian.name, "Obsidian");
        assert_eq!(obsidian.version.as_deref(), Some("1.6.7"));
        assert_eq!(obsidian.size_bytes, Some(TYPE2.len() as u64));
        assert!(obsidian.installed_at.is_some());
        assert_eq!(obsidian.scope, Scope::User);
        assert_eq!(obsidian.reason, InstallReason::Explicit);
        assert_eq!(packages[3].scope, Scope::System);
    }

    #[test]
    fn symlinks_are_followed_and_deduplicated() {
        let fixture = Fixture::new();
        fixture.executable(&format!("{HOME}/Applications/Obsidian-1.6.7.AppImage"), TYPE2);
        fixture.symlink(
            &format!("{HOME}/.local/bin/obsidian"),
            "../../Applications/Obsidian-1.6.7.AppImage",
        );
        fixture.symlink(
            &format!("{HOME}/Desktop/Obsidian"),
            "/home/user/Applications/Obsidian-1.6.7.AppImage",
        );
        fixture.executable(&format!("{HOME}/Tools/Zettlr-3.2.0.AppImage"), TYPE2);
        fixture.symlink(&format!("{HOME}/bin/zettlr"), "/home/user/Tools/Zettlr-3.2.0.AppImage");
        fixture.symlink(&format!("{HOME}/bin/broken"), "/home/user/Tools/missing.AppImage");
        let packages = scan(&fixture);
        assert_eq!(
            ids(&packages),
            [
                "/home/user/Applications/Obsidian-1.6.7.AppImage",
                "/home/user/Tools/Zettlr-3.2.0.AppImage",
            ]
        );
        assert_eq!(packages[0].commands, ["obsidian"]);
        assert_eq!(packages[1].name, "Zettlr");
        assert_eq!(packages[1].commands, ["zettlr"]);
    }

    #[test]
    fn nothing_installed_is_empty() {
        assert!(scan(&Fixture::new()).is_empty());
    }

    fn launcher(path: &str, program: &str) -> housekeeper_core::Launcher {
        housekeeper_core::Launcher {
            id: "app.desktop".into(),
            name: "App".into(),
            icon: None,
            path: path.into(),
            shadows: Vec::new(),
            program: Some(program.into()),
            hidden: false,
        }
    }

    #[test]
    fn home_appimage_trashes_its_file_its_own_launchers_and_the_icons_made_for_them_as_the_user() {
        let fixture = Fixture::new();
        let file = format!("{HOME}/Applications/Obsidian-1.6.7.AppImage");
        let icons = format!("{HOME}/.local/share/icons/appimage");
        fixture.executable(&file, TYPE2);
        fixture.symlink(&format!("{HOME}/.local/bin/obsidian"), &file);
        fixture.file(&format!("{icons}/obsidian/obsidian.png"), "png");
        fixture.file(&format!("{icons}/other/other.png"), "png");
        let host = fixture.host(FakeRunner::new());
        let mut package = package(&host, Path::new(&file));
        let mut own = launcher(&format!("{HOME}/.local/share/applications/obsidian.desktop"), &file);
        own.shadows = vec![PathBuf::from("/usr/share/applications/obsidian.desktop")];
        own.icon = Some(format!("{icons}/obsidian/obsidian.png"));
        let mut other = launcher(
            &format!("{HOME}/.local/share/applications/other.desktop"),
            "/usr/bin/other",
        );
        other.icon = Some(format!("{icons}/other/other.png"));
        package.launchers = vec![
            own,
            launcher(
                &format!("{HOME}/.local/share/applications/cli.desktop"),
                &format!("{HOME}/.local/bin/obsidian"),
            ),
            other,
        ];
        let plan = Remover::plan(&AppImageSource, &host, &package).unwrap();
        assert_eq!(plan.tier, Tier::FormatConvention);
        assert_eq!(
            plan.steps,
            [
                Step::trash(Actor::User, &file),
                Step::trash(
                    Actor::User,
                    format!("{HOME}/.local/share/applications/obsidian.desktop")
                ),
                Step::trash(Actor::User, format!("{HOME}/.local/share/applications/cli.desktop")),
                Step::trash(Actor::User, format!("{icons}/obsidian")),
            ]
        );
    }

    #[test]
    fn an_icon_folder_the_install_made_goes_too_when_the_entry_shows_another_icon_since() {
        let fixture = Fixture::new();
        let file = format!("{HOME}/Applications/Obsidian-1.6.7.AppImage");
        let icons = format!("{HOME}/.local/share/icons/appimage");
        fixture.executable(&file, TYPE2);
        fixture.file(&format!("{icons}/obsidian/obsidian.png"), "png");
        let host = fixture.host(FakeRunner::new());
        let mut package = package(&host, Path::new(&file));
        let entry = format!("{HOME}/.local/share/applications/appimage-obsidian.desktop");
        let mut changed = launcher(&entry, &file);
        // Changing its icon (D56) pointed the entry into a folder of its own.
        changed.icon = Some(format!(
            "{HOME}/.local/share/icons/housekeeper/appimage-obsidian/0123456789ab.png"
        ));
        package.launchers = vec![changed];
        let plan = Remover::plan(&AppImageSource, &host, &package).unwrap();
        assert_eq!(
            plan.steps,
            [
                Step::trash(Actor::User, &file),
                Step::trash(Actor::User, &entry),
                Step::trash(Actor::User, format!("{icons}/obsidian")),
            ]
        );
    }

    #[test]
    fn opt_appimage_is_trashed_by_the_helper() {
        let fixture = Fixture::new();
        fixture.executable("/opt/Tool.AppImage", TYPE2);
        let host = fixture.host(FakeRunner::new());
        let package = package(&host, Path::new("/opt/Tool.AppImage"));
        let plan = Remover::plan(&AppImageSource, &host, &package).unwrap();
        assert_eq!(plan.steps, [Step::trash(Actor::Helper, "/opt/Tool.AppImage")]);
    }

    mod install {
        use std::sync::Arc;

        use housekeeper_core::{Action, CommandRunner, Housekeeper, InstallPlan};

        use super::*;
        use crate::LinuxPlatform;

        const FILE: &str = "Krita-5.2.6-x86_64.AppImage";
        /// Where the image starts in [`appimage`]: section headers at 1000, 10 of 64 bytes.
        const OFFSET: u64 = 1640;

        /// The first bytes of a type 2 AppImage built for this computer's processor.
        fn appimage() -> Vec<u8> {
            let mut head = vec![0u8; 64];
            head[..11].copy_from_slice(b"\x7fELF\x02\x01\x01\x00AI\x02");
            let machine: u16 = if std::env::consts::ARCH == "aarch64" {
                0xb7
            } else {
                0x3e
            };
            head[18..20].copy_from_slice(&machine.to_le_bytes());
            head[0x28..0x30].copy_from_slice(&1000u64.to_le_bytes());
            head[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
            head[0x3c..0x3e].copy_from_slice(&10u16.to_le_bytes());
            head
        }

        /// The plan for `~/Downloads/<FILE>` on Ubuntu, with `prepare` adding files first; `runner` is given the real
        /// path of the fixture's root.
        fn plan(prepare: impl FnOnce(&Fixture), runner: impl FnOnce(&str) -> FakeRunner) -> InstallPlan {
            plan_replacing(prepare, runner, None)
        }

        /// [`plan`] for a newer build of the installed item `replacing` (`source:id`) names.
        fn plan_replacing(
            prepare: impl FnOnce(&Fixture),
            runner: impl FnOnce(&str) -> FakeRunner,
            replacing: Option<&str>,
        ) -> InstallPlan {
            let fixture = Fixture::new();
            fixture.file("/etc/os-release", "ID=ubuntu\nID_LIKE=debian\n");
            let path = format!("{HOME}/Downloads/{FILE}");
            fixture.file(&path, appimage());
            prepare(&fixture);
            let root = fixture.host(FakeRunner::new()).real_path("/");
            let runner: Arc<dyn CommandRunner> = Arc::new(runner(root.to_string_lossy().trim_end_matches('/')));
            let vars = [("HOME".to_string(), HOME.to_string())].into_iter().collect();
            let host = Host::new(root, HOME, vars, runner);
            let platform = LinuxPlatform::detect(&host);
            let housekeeper = Housekeeper::new(Box::new(platform), host);
            let inspection = match replacing {
                Some(query) => {
                    let housekeeper_core::Lookup::Found(old) = housekeeper.show(query) else {
                        panic!("{query} is not installed");
                    };
                    housekeeper.inspect_replacing(Path::new(&path), &old.package)
                }
                None => housekeeper.inspect(Path::new(&path)),
            };
            inspection.unwrap().unwrap().install.unwrap()
        }

        const LISTING: &str = "\
-rw-r--r-- root/root 29032 2026-11-12 15:41 squashfs-root/.DirIcon
lrwxrwxrwx root/root    38 2026-11-12 15:41 squashfs-root/org.kde.krita.desktop -> usr/share/applications/org.kde.krita.desktop
lrwxrwxrwx root/root    48 2026-11-12 15:41 squashfs-root/krita.png -> usr/share/icons/hicolor/256x256/apps/krita.png
-rw-r--r-- root/root  6532 2026-11-12 15:41 squashfs-root/usr/share/icons/hicolor/256x256/apps/krita.png
";

        const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Krita\nExec=krita %F\nTryExec=krita\nIcon=krita\n\
                             Categories=Qt;KDE;Graphics;\n\n[Desktop Action new-window]\nName=New Window\n\
                             Exec=krita --new-window %F\n";

        #[test]
        fn a_downloaded_appimage_is_kept_in_applications_with_its_own_menu_entry_and_icon() {
            let plan = plan(
                |_| {},
                |root| {
                    let real = format!("{root}{HOME}/Downloads/{FILE}");
                    FakeRunner::new()
                        .respond(&format!("unsquashfs -o {OFFSET} -lls {real}"), LISTING)
                        .respond(
                            &format!("unsquashfs -o {OFFSET} -cat {real} org.kde.krita.desktop"),
                            ENTRY,
                        )
                },
            );
            assert!(plan.blockers.is_empty() && plan.cautions.is_empty(), "{plan:?}");
            assert_eq!(
                plan.steps[0],
                Step::move_file(
                    Actor::User,
                    format!("{HOME}/Downloads/{FILE}"),
                    format!("{HOME}/Applications/{FILE}")
                )
            );
            let argv = |n: usize| match &plan.steps[n].action {
                Action::Run { argv } => argv.iter().map(|arg| arg.rsplit(HOME).next().unwrap_or(arg)).collect(),
                other => panic!("{other:?}"),
            };
            let chmod: Vec<&str> = argv(1);
            assert_eq!(chmod, ["chmod", "u+x", &format!("/Applications/{FILE}")]);
            let mkdir: Vec<&str> = argv(2);
            assert_eq!(mkdir, ["mkdir", "-p", "/.local/share/icons/appimage"]);
            let unsquashfs: Vec<&str> = argv(3);
            assert_eq!(
                unsquashfs,
                [
                    "unsquashfs",
                    "-o",
                    "1640",
                    "-q",
                    "-n",
                    "-no-xattrs",
                    "-d",
                    "/.local/share/icons/appimage/krita",
                    &format!("/Applications/{FILE}"),
                    "usr/share/icons/hicolor/256x256/apps/krita.png",
                ],
                "the icon the entry names, followed to the file its link ends at"
            );
            let Action::WriteFile { path, contents } = &plan.steps[4].action else {
                panic!("{:?}", plan.steps[4]);
            };
            assert_eq!(
                path,
                Path::new(&format!("{HOME}/.local/share/applications/appimage-krita.desktop"))
            );
            let lines: Vec<&str> = contents.lines().collect();
            let exec = format!("Exec={HOME}/Applications/{FILE}");
            assert!(lines.contains(&format!("{exec} %F").as_str()), "{contents}");
            assert!(
                lines.contains(&format!("{exec} --new-window %F").as_str()),
                "{contents}"
            );
            assert!(
                lines.contains(
                    &format!(
                        "Icon={HOME}/.local/share/icons/appimage/krita/usr/share/icons/hicolor/256x256/apps/krita.png"
                    )
                    .as_str()
                ),
                "{contents}"
            );
            assert!(!contents.contains("TryExec"), "{contents}");
            assert!(lines.contains(&"Categories=Qt;KDE;Graphics;"), "{contents}");
        }

        #[test]
        fn a_new_build_takes_the_place_of_the_copy_it_updates_after_moving_that_to_the_trash() {
            let old = format!("{HOME}/Applications/{FILE}");
            let entry = format!("{HOME}/.local/share/applications/appimage-krita.desktop");
            let icons = format!("{HOME}/.local/share/icons/appimage/krita");
            let plan = plan_replacing(
                |fixture| {
                    fixture
                        .file(&old, appimage())
                        .file(
                            &entry,
                            format!(
                                "[Desktop Entry]\nType=Application\nName=Krita\nExec={old} %F\n\
                                 Icon={icons}/krita.png\n"
                            ),
                        )
                        .file(&format!("{icons}/krita.png"), "png");
                },
                |root| {
                    let real = format!("{root}{HOME}/Downloads/{FILE}");
                    FakeRunner::new()
                        .respond(&format!("unsquashfs -o {OFFSET} -lls {real}"), LISTING)
                        .respond(
                            &format!("unsquashfs -o {OFFSET} -cat {real} org.kde.krita.desktop"),
                            ENTRY,
                        )
                },
                Some(&format!("appimage:{old}")),
            );
            assert!(
                plan.blockers.is_empty(),
                "what the old copy frees is not taken: {plan:?}"
            );
            assert_eq!(
                plan.steps[..4],
                [
                    Step::trash(Actor::User, &old),
                    Step::trash(Actor::User, &entry),
                    Step::trash(Actor::User, &icons),
                    Step::move_file(Actor::User, format!("{HOME}/Downloads/{FILE}"), &old),
                ]
            );
            assert!(
                plan.cautions
                    .iter()
                    .any(|caution| caution.starts_with(&format!("it replaces {old}"))),
                "{:?}",
                plan.cautions
            );
            assert!(
                plan.cautions.iter().all(|caution| !caution.contains("stays installed")),
                "the copy it replaces is no other copy: {:?}",
                plan.cautions
            );
        }

        /// The plan of [`a_downloaded_appimage_is_kept_in_applications_with_its_own_menu_entry_and_icon`] with `prepare`.
        fn plan_with_listing(prepare: impl FnOnce(&Fixture)) -> InstallPlan {
            plan(prepare, |root| {
                let real = format!("{root}{HOME}/Downloads/{FILE}");
                FakeRunner::new()
                    .respond(&format!("unsquashfs -o {OFFSET} -lls {real}"), LISTING)
                    .respond(
                        &format!("unsquashfs -o {OFFSET} -cat {real} org.kde.krita.desktop"),
                        ENTRY,
                    )
            })
        }

        #[test]
        fn an_icon_folder_left_behind_goes_to_the_trash_first_but_one_a_menu_entry_uses_blocks() {
            let folder = format!("{HOME}/.local/share/icons/appimage/krita");
            // Removing an earlier install left its folder; no menu entry names it.
            let plan = plan_with_listing(|fixture| {
                fixture.file(&format!("{folder}/krita.png"), "old");
            });
            assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
            let trash = plan
                .steps
                .iter()
                .position(|step| {
                    step.action
                        == (Action::Trash {
                            path: folder.clone().into(),
                        })
                })
                .expect("the folder is trashed");
            let extract = plan
                .steps
                .iter()
                .position(|step| matches!(&step.action, Action::Run { argv } if argv[0] == "unsquashfs"))
                .expect("the icon is extracted");
            assert!(trash < extract, "the folder is out of the way before the icon goes in");
            assert!(
                plan.cautions
                    .iter()
                    .any(|caution| caution.contains("left behind by an earlier install")),
                "{:?}",
                plan.cautions
            );

            // Another install of the same app: its menu entry is there.
            let plan = plan_with_listing(|fixture| {
                fixture.file(&format!("{folder}/krita.png"), "old");
                fixture.file(
                    &format!("{HOME}/.local/share/applications/appimage-krita.desktop"),
                    "[Desktop Entry]\n",
                );
            });
            assert!(
                plan.blockers
                    .contains(&format!("{folder} is there already; remove what is there first")),
                "{:?}",
                plan.blockers
            );
        }

        #[test]
        fn without_unsquashfs_the_entry_is_plain_and_what_is_in_the_way_blocks_it() {
            let plan = plan(
                |fixture| {
                    fixture.executable(&format!("{HOME}/Applications/{FILE}"), appimage());
                    fixture.executable(&format!("{HOME}/Applications/Krita-5.1.0-x86_64.AppImage"), appimage());
                },
                |_| FakeRunner::new(),
            );
            assert_eq!(
                plan.blockers,
                [format!(
                    "{HOME}/Applications/{FILE} is there already; remove what is there first"
                )]
            );
            assert!(
                plan.cautions[0].contains("unsquashfs (from squashfs-tools) is not installed"),
                "{:?}",
                plan.cautions
            );
            assert!(
                plan.cautions[1..].iter().any(|caution| caution.starts_with(&format!(
                    "Krita 5.1.0 stays installed at {HOME}/Applications/Krita-5.1.0-x86_64.AppImage"
                ))),
                "other copies stay, and the file being installed is not one: {:?}",
                plan.cautions
            );
            assert_eq!(plan.replaces, None);
            let kinds: Vec<&str> = plan
                .steps
                .iter()
                .map(|step| match &step.action {
                    Action::Move { .. } => "move",
                    Action::Run { .. } => "run",
                    Action::WriteFile { .. } => "write",
                    _ => "other",
                })
                .collect();
            assert_eq!(kinds, ["move", "run", "write"]);
            let Action::WriteFile { contents, .. } = &plan.steps[2].action else {
                unreachable!()
            };
            assert!(contents.contains("\nName=Krita\n"), "{contents}");
            assert!(
                contents.contains("\nIcon=application-x-executable\n"),
                "the desktop's generic icon rather than none: {contents}"
            );
        }

        #[test]
        fn a_dwarfs_appimage_gives_its_icon_to_its_own_extractor_after_the_menu_entry() {
            let plan = plan(
                |fixture| {
                    let mut file = appimage();
                    file.resize(OFFSET as usize, 0);
                    file.extend_from_slice(b"DWARFS\x02\x05");
                    fixture.file(&format!("{HOME}/Downloads/{FILE}"), file);
                },
                // No unsquashfs: a DwarFS image is not read with it.
                |_| FakeRunner::new(),
            );
            assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
            assert!(
                plan.cautions[0].starts_with(
                    "Housekeeper cannot read inside it (its files are in a DwarFS image, which Housekeeper does not \
                     read), so after you confirm it runs the AppImage's own program once"
                ),
                "{:?}",
                plan.cautions
            );
            let icon_dir = format!("{HOME}/.local/share/icons/appimage/krita");
            let runs: Vec<Vec<&str>> = plan
                .steps
                .iter()
                .filter_map(|step| match &step.action {
                    Action::Run { argv } => {
                        Some(argv.iter().map(|arg| arg.rsplit(HOME).next().unwrap_or(arg)).collect())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                runs,
                [
                    vec!["chmod", "u+x", &format!("/Applications/{FILE}")],
                    vec!["mkdir", "-p", "/.local/share/icons/appimage/krita"],
                    vec![
                        "env",
                        "-C",
                        "/.local/share/icons/appimage/krita",
                        &format!("/Applications/{FILE}"),
                        "--appimage-extract",
                        ".DirIcon"
                    ],
                ]
            );
            let Action::WriteFile { contents, .. } = &plan.steps[3].action else {
                panic!(
                    "the menu entry comes before running anything from the file: {:?}",
                    plan.steps
                );
            };
            assert!(
                contents.contains(&format!("\nIcon={icon_dir}/krita.png\n")),
                "{contents}"
            );
            assert_eq!(
                plan.steps[5],
                Step::move_file(
                    Actor::User,
                    format!("{icon_dir}/squashfs-root/.DirIcon"),
                    format!("{icon_dir}/krita.png")
                )
            );
            assert_eq!(plan.steps.len(), 6);
        }
    }

    mod updates {
        use super::*;
        use crate::elf::tests::elf_with;
        use crate::zsync::tests::HEADER;
        use housekeeper_core::testing::FakeWeb;

        const RELEASE: &str = "https://api.github.com/repos/AppImageCommunity/AppImageUpdate/releases/tags/continuous";
        const ZSYNC: &str = "https://github.com/AppImageCommunity/AppImageUpdate/releases/download/continuous/\
            AppImageUpdate-x86_64.AppImage.zsync";

        const OBSIDIAN: &str = "https://example.org/Obsidian%201.7.4.AppImage";

        /// An AppImage whose `.upd_info` holds `info` (none when empty).
        fn appimage(info: &str) -> Vec<u8> {
            let mut padded = info.as_bytes().to_vec();
            padded.resize(1024, 0);
            let sections: Vec<(&str, &[u8])> = if info.is_empty() {
                vec![(".text", b"code")]
            } else {
                vec![(".text", b"code"), (".upd_info", &padded)]
            };
            let mut file = elf_with(&sections);
            file[8..11].copy_from_slice(b"AI\x02");
            // An x86_64 program (`e_machine`).
            file[18] = 0x3e;
            file
        }

        /// GitHub gives the SHA-256 of the build, beside its `.zsync` file.
        const BUILD_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

        fn release() -> String {
            format!(
                "{{\"tag_name\": \"continuous\", \"assets\": [\
                 {{\"name\": \"AppImageUpdate-x86_64.AppImage\", \"browser_download_url\": \"{}\", \
                 \"digest\": \"sha256:{BUILD_SHA256}\"}},\
                 {{\"name\": \"AppImageUpdate-x86_64.AppImage.zsync\", \"browser_download_url\": \"{ZSYNC}\"}}]}}",
                ZSYNC.trim_end_matches(".zsync")
            )
        }

        #[test]
        fn update_information_finds_a_build_whose_sha1_differs_and_a_chosen_repository_a_newer_tag() {
            let fixture = Fixture::new();
            let info =
                "gh-releases-zsync|AppImageCommunity|AppImageUpdate|continuous|AppImageUpdate-*x86_64.AppImage.zsync";
            fixture
                .file(
                    &format!("{HOME}/Applications/AppImageUpdate-x86_64.AppImage"),
                    appimage(info),
                )
                .file(&format!("{HOME}/Applications/Obsidian-1.6.7.AppImage"), appimage(""))
                .file(&format!("{HOME}/Downloads/Tool-2.0.AppImage"), appimage(""))
                // Not an AppImage: a download that broke off, in the way of the new build's name.
                .file(
                    &format!("{HOME}/.cache/housekeeper/downloads/Obsidian 1.7.4.AppImage"),
                    "partial",
                )
                .file(
                    &format!("{HOME}/.local/state/housekeeper/update-sources.json"),
                    "{\"schema\": 1, \"sources\": {\"appimage:Obsidian\": \
                     {\"github\": \"obsidianmd/obsidian-releases\", \"pattern\": \"Obsidian-*.AppImage\"}}}",
                );
            let sums = "https://example.org/SHA256SUMS";
            let web = FakeWeb::new()
                .respond(RELEASE, &release())
                .respond(ZSYNC, HEADER)
                .respond(
                    "https://api.github.com/repos/obsidianmd/obsidian-releases/releases/latest",
                    &format!(
                        "{{\"tag_name\": \"v1.7.4\", \"assets\": [\
                         {{\"name\": \"Obsidian-1.7.4.AppImage\", \"browser_download_url\": \"{OBSIDIAN}\"}},\
                         {{\"name\": \"Obsidian-1.7.4-arm64.AppImage\", \"browser_download_url\": \"https://example.org/arm\"}},\
                         {{\"name\": \"SHA256SUMS\", \"browser_download_url\": \"{sums}\"}}]}}"
                    ),
                )
                .respond(
                    sums,
                    &format!(
                        "{}  Obsidian-1.7.4-arm64.AppImage\n{}  *Obsidian-1.7.4.AppImage\n",
                        "1".repeat(64),
                        "AB".repeat(32)
                    ),
                );
            let host = fixture.host_with_web(FakeRunner::new(), web);
            let installed = AppImageSource.inventory(&host, &ScanContext::default()).unwrap();
            let checked = AppImageSource.check(&host, &installed).unwrap();
            let found: Vec<_> = checked
                .updates
                .iter()
                .map(|u| (u.name.as_str(), u.installed.as_deref(), u.version.as_str()))
                .collect();
            assert_eq!(
                found,
                [
                    ("AppImageUpdate", None, "continuous"),
                    ("Obsidian", Some("1.6.7"), "1.7.4")
                ]
            );
            assert_eq!(checked.warnings.len(), 1, "{:?}", checked.warnings);
            assert!(
                checked.warnings[0].starts_with("Tool says nowhere where newer releases are, so it is not checked"),
                "{:?}",
                checked.warnings
            );

            let plan = Updater::plan(&AppImageSource, &host, &installed, &checked.updates).unwrap();
            assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
            let digest = |algorithm, hex: &str, from: &str| {
                Some(FileDigest {
                    algorithm,
                    hex: hex.to_string(),
                    from: from.to_string(),
                })
            };
            assert_eq!(
                plan.steps,
                [
                    Step::download(
                        ZSYNC.trim_end_matches(".zsync"),
                        format!("{HOME}/.cache/housekeeper/downloads/AppImageUpdate-x86_64.AppImage"),
                        digest(DigestAlgorithm::Sha256, BUILD_SHA256, "the GitHub release")
                    ),
                    Step::download(
                        OBSIDIAN,
                        format!("{HOME}/.cache/housekeeper/downloads/Obsidian 1.7.4 (2).AppImage"),
                        digest(
                            DigestAlgorithm::Sha256,
                            &"ab".repeat(32),
                            "SHA256SUMS in the GitHub release"
                        )
                    ),
                ]
            );
            let installs: Vec<_> = plan
                .installs
                .iter()
                .map(|after| (after.file.clone(), after.replacing.as_str()))
                .collect();
            assert_eq!(
                installs,
                [
                    (
                        PathBuf::from(format!(
                            "{HOME}/.cache/housekeeper/downloads/AppImageUpdate-x86_64.AppImage"
                        )),
                        installed[0].id.as_str()
                    ),
                    (
                        PathBuf::from(format!(
                            "{HOME}/.cache/housekeeper/downloads/Obsidian 1.7.4 (2).AppImage"
                        )),
                        installed[1].id.as_str()
                    ),
                ]
            );
        }

        #[test]
        fn a_build_without_any_other_checksum_is_checked_against_the_sha1_its_zsync_file_gives() {
            let fixture = Fixture::new();
            fixture.file(
                &format!("{HOME}/Applications/App.AppImage"),
                appimage("zsync|https://example.org/App.AppImage.zsync"),
            );
            let web = FakeWeb::new().respond("https://example.org/App.AppImage.zsync", HEADER);
            let host = fixture.host_with_web(FakeRunner::new(), web);
            let installed = AppImageSource.inventory(&host, &ScanContext::default()).unwrap();
            let checked = AppImageSource.check(&host, &installed).unwrap();
            let plan = Updater::plan(&AppImageSource, &host, &installed, &checked.updates).unwrap();
            assert_eq!(
                plan.steps,
                [Step::download(
                    "https://example.org/AppImageUpdate-x86_64.AppImage",
                    format!("{HOME}/.cache/housekeeper/downloads/AppImageUpdate-x86_64.AppImage"),
                    Some(FileDigest {
                        algorithm: DigestAlgorithm::Sha1,
                        hex: "4e1243bd22c66e76c2ba9eddc1f91394e57f9f83".into(),
                        from: "its .zsync file".into(),
                    })
                )]
            );
        }

        #[test]
        fn the_installed_build_is_no_update_and_plain_http_is_not_looked_up() {
            let fixture = Fixture::new();
            let path = format!("{HOME}/Applications/AppImageUpdate-x86_64.AppImage");
            let info =
                "gh-releases-zsync|AppImageCommunity|AppImageUpdate|continuous|AppImageUpdate-*x86_64.AppImage.zsync";
            fixture.file(&path, appimage(info)).file(
                &format!("{HOME}/Applications/Old.AppImage"),
                appimage("zsync|http://example.org/Old.zsync"),
            );
            let sha1 = fixture.host(FakeRunner::new()).sha1(&path).unwrap();
            let same = HEADER.replace("4e1243bd22c66e76c2ba9eddc1f91394e57f9f83", &sha1);
            let web = FakeWeb::new().respond(RELEASE, &release()).respond(ZSYNC, &same);
            let host = fixture.host_with_web(FakeRunner::new(), web);
            let installed = AppImageSource.inventory(&host, &ScanContext::default()).unwrap();
            let checked = AppImageSource.check(&host, &installed).unwrap();
            assert!(checked.updates.is_empty(), "{:?}", checked.updates);
            assert_eq!(
                checked.warnings,
                [
                    "Old: its update information names http://example.org/Old.zsync, which is not an https:// address, \
                  so it is not checked"
                ]
            );
        }
    }
}
