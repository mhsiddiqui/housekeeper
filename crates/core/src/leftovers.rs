//! Leftovers: what an installed item leaves behind outside its own files: settings, caches and data in the folders the
//! platform and the item's source keep per-user state in, and lines in shell startup files that load it (decisions
//! D7, D36, D66). Found here; a folder the user chose goes to the Trash only after it is checked again (D37, D43), and
//! a line comes out only while it still reads as it was found.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::environment::{LineUse, StartupText, Syntax};
use crate::history::unix_now;
use crate::host::{FileType, Host};
use crate::inventory::Housekeeper;
use crate::model::{Package, SourceId, SourceKind};
use crate::platform::Platform;
use crate::trash::{TrashError, Trashed, trash};

/// How many files and folders [`Housekeeper::measure_leftovers`] looks at in each leftover folder before it stops
/// counting: enough for settings and most caches, while a package manager's cache (uv's held 167,000 entries) or a
/// game library stops there instead of taking seconds.
pub const MEASURE_BUDGET: usize = 50_000;

/// What an item leaves behind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftovers {
    /// Folders named after the item in the per-user state folders: by path, largest first once measured.
    pub folders: Vec<Leftover>,
    /// Lines in shell startup files that mention the item's install folder.
    pub shell_lines: Vec<ShellLine>,
}

/// A folder named after the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftover {
    pub path: PathBuf,
    pub kind: LeftoverKind,
    /// Size of the files in it (symlinks are not followed); `None` until measured.
    pub size_bytes: Option<u64>,
    /// `size_bytes` counts every file in it; false when measuring stopped at its budget, so the folder holds more.
    #[serde(default)]
    pub size_complete: bool,
    /// Other installed items (`source:id`) that use the same folder and whose names match it too: it may still be
    /// theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_used_by: Vec<String>,
    /// The item's source also installs copies Housekeeper does not read (a language package inside a project or a
    /// virtual environment), which may use the folder too.
    #[serde(default)]
    pub unseen_copies: bool,
    /// What the folder was when it was found, to tell it is still the same one before it goes to the Trash (D37);
    /// `None` where the system does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<FileIdentity>,
}

impl Leftover {
    /// Whether a removal takes it unless the user says otherwise (D38): a cache that no other install and no unscanned
    /// copy may use. Everything else waits for the user to choose it.
    pub fn preselected(&self) -> bool {
        self.kind == LeftoverKind::Cache && self.also_used_by.is_empty() && !self.unseen_copies
    }
}

/// Which file a path named, as the file system tells: the same device, inode and owner mean the same file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: u64,
    pub owner: u32,
}

impl FileIdentity {
    /// What is at `path` itself (a symlink counts as the link).
    #[cfg(unix)]
    pub(crate) fn of(host: &Host, path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        host.symlink_metadata(path).map(|meta| Self {
            device: meta.dev(),
            inode: meta.ino(),
            owner: meta.uid(),
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn of(_: &Host, _: &Path) -> Option<Self> {
        None
    }
}

/// What a leftover folder holds. Only caches can go without asking; the rest is the user's (D7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LeftoverKind {
    /// Settings (`~/.config/<name>`).
    Config,
    /// Rebuilt when needed (`~/.cache/<name>`).
    Cache,
    /// What the item stored for the user (`~/.local/share/<name>`, a Flatpak's `~/.var/app/<id>`).
    Data,
    /// History and logs (`~/.local/state/<name>`).
    State,
}

impl LeftoverKind {
    /// Whether the folder holds the user's own things, which are only removed when the user asks.
    pub fn is_user_data(self) -> bool {
        self != Self::Cache
    }
}

/// A line in a shell startup file that names the item's own folder, or that its installer added (D36, D66).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellLine {
    pub file: PathBuf,
    /// 1-based.
    pub line: usize,
    pub text: String,
    /// What it does with the item, when that is all it does or its installer added it; `None` when it does more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<LineUse>,
    /// Why it cannot be taken out on its own, so it stays; `None` when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
}

impl ShellLine {
    /// Whether a removal takes it out unless the user says otherwise (D66): it only points at the item, or its
    /// installer added it, and it can come out on its own. A line that does more is the user's to choose.
    pub fn preselected(&self) -> bool {
        self.only.is_some() && self.stays.is_none()
    }
}

/// A folder leftovers are looked for in.
struct Root {
    dir: PathBuf,
    kind: LeftoverKind,
    /// The source whose items alone keep their state here; `None` for the platform's folders, which every item outside
    /// a sandbox uses.
    source: Option<SourceId>,
}

impl Root {
    fn used_by(&self, package: &Package) -> bool {
        match &self.source {
            None => !package.sandboxed,
            Some(source) => package.source == *source,
        }
    }
}

/// Every folder leftovers are looked for in: the platform's, then each source's own.
fn roots(platform: &dyn Platform, host: &Host) -> Vec<Root> {
    platform
        .leftover_roots(host)
        .into_iter()
        .map(|(dir, kind)| Root {
            dir,
            kind,
            source: None,
        })
        .chain(platform.sources().iter().flat_map(|source| {
            let id = source.info().id;
            source.leftover_roots(host).into_iter().map(move |(dir, kind)| Root {
                dir,
                kind,
                source: Some(id.clone()),
            })
        }))
        .collect()
}

/// What `package` (one of `installed`) leaves behind on `platform`. `installer_lines` are the lines its installer
/// added to the user's startup files, as its removal plan names them (D66).
pub(crate) fn find(
    platform: &dyn Platform,
    host: &Host,
    package: &Package,
    installed: &[Package],
    installer_lines: &[String],
) -> Leftovers {
    let install_roots = install_roots(platform, host);
    Leftovers {
        folders: folders(platform, host, package, installed, &install_roots),
        shell_lines: shell_lines(platform, host, package, installed, &install_roots, installer_lines),
    }
}

/// Every folder a source installs into, which are installs and not leftovers.
pub(crate) fn install_roots(platform: &dyn Platform, host: &Host) -> Vec<PathBuf> {
    platform
        .sources()
        .iter()
        .flat_map(|source| source.install_roots(host))
        .collect()
}

/// The folders `package` (one of `installed`) keeps per-user state in, by path, not measured. `install_roots` are
/// [`install_roots`]; taking them lets a caller that asks about many items work them out once.
pub(crate) fn folders(
    platform: &dyn Platform,
    host: &Host,
    package: &Package,
    installed: &[Package],
    install_roots: &[PathBuf],
) -> Vec<Leftover> {
    let own = names(package);
    let shared_folders = platform.shared_state_folders();
    // Folders that hold installs (a package's location, a source's install root) are installs, not leftovers.
    let install_dirs: Vec<&Path> = installed
        .iter()
        .filter_map(|p| p.location.as_deref())
        .chain(install_roots.iter().map(PathBuf::as_path))
        .collect();
    let unseen_copies = platform.sources().iter().any(|source| {
        let info = source.info();
        info.id == package.source && info.kind == SourceKind::Language
    });
    let mut folders = Vec::new();
    for root in roots(platform, host).iter().filter(|root| root.used_by(package)) {
        let Ok(entries) = host.read_dir(&root.dir) else {
            continue;
        };
        for entry in entries {
            let name = entry.name.to_lowercase();
            if entry.file_type != Some(FileType::Dir)
                || entry.is_symlink
                || !own.contains(&name)
                || shared_folders.contains(&name.as_str())
                || install_dirs.iter().any(|dir| dir.starts_with(&entry.path))
                || package.location.as_ref().is_some_and(|own| entry.path.starts_with(own))
            {
                continue;
            }
            let also_used_by = installed
                .iter()
                .filter(|other| other.key() != package.key() && root.used_by(other) && names(other).contains(&name))
                .map(Package::key)
                .collect();
            folders.push(Leftover {
                identity: FileIdentity::of(host, &entry.path),
                size_bytes: None,
                size_complete: false,
                path: entry.path,
                kind: root.kind,
                also_used_by,
                unseen_copies,
            });
        }
    }
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    folders
}

/// The names a folder of the item may carry, lowercase: its name, its AppStream IDs and its launchers' IDs.
pub(crate) fn names(package: &Package) -> HashSet<String> {
    std::iter::once(package.name.as_str())
        .chain(package.app_ids.iter().map(String::as_str))
        .chain(
            package
                .launchers
                .iter()
                .map(|launcher| launcher.id.strip_suffix(".desktop").unwrap_or(&launcher.id)),
        )
        .filter(|name| name.len() > 1)
        .map(str::to_lowercase)
        .collect()
}

/// Lines of the user's startup files that mention the item's own install folder ([`own_folder`]) or that its
/// installer added (`installer_lines`, compared without the spaces around and between words), each with what it does
/// with the item and whether it can come out on its own. Lines in Housekeeper's own environment files are listed but
/// stay: they change with `housekeeper env unset` and `path remove` (D63).
fn shell_lines(
    platform: &dyn Platform,
    host: &Host,
    package: &Package,
    installed: &[Package],
    roots: &[PathBuf],
    installer_lines: &[String],
) -> Vec<ShellLine> {
    let home = host.home();
    let folder = own_folder(home, package, installed, roots);
    if folder.is_none() && installer_lines.is_empty() {
        return Vec::new();
    }
    let forms = folder.map(|folder| written_forms(folder, home)).unwrap_or_default();
    let installer: Vec<String> = installer_lines.iter().map(|line| squeezed(line)).collect();
    let own: Vec<(PathBuf, Syntax)> = platform
        .own_environment(host)
        .map(|own| {
            std::iter::once((own.shells, Syntax::Sh))
                .chain(own.fish.map(|fish| (fish, Syntax::Fish)))
                .chain(own.menu.map(|menu| (menu, Syntax::ExpandedAssignments)))
                .collect()
        })
        .unwrap_or_default();
    let own_real: Vec<PathBuf> = own.iter().map(|(path, _)| host.canonical(path)).collect();
    let mut files: Vec<(PathBuf, Syntax)> = Vec::new();
    for (path, syntax) in platform
        .environment_files(host)
        .into_iter()
        .flat_map(|reader| reader.files)
        .map(|file| (file.path, file.syntax))
        .chain(own)
        .filter(|(path, _)| path.starts_with(home))
    {
        if files.iter().all(|(known, _)| *known != path) {
            files.push((path, syntax));
        }
    }
    let mut lines = Vec::new();
    for (file, syntax) in files {
        let Ok(Some(text)) = host.read_optional(&file) else {
            continue;
        };
        let is_own = own_real.contains(&host.canonical(&file));
        // Read only when a line names the item.
        let mut startup = None;
        for (n, line) in text.lines().enumerate() {
            let added = installer.contains(&squeezed(line));
            if !added && !forms.iter().any(|form| mentions(line, form)) {
                continue;
            }
            let number = n + 1;
            let (only, stays) = if is_own {
                (None, Some(OWN_LINE.to_string()))
            } else {
                let startup = startup.get_or_insert_with(|| StartupText::new(&text, syntax));
                let only = if added {
                    Some(LineUse::Installer)
                } else {
                    folder.and_then(|folder| startup.use_of(number, folder, home))
                };
                (only, startup.tied(number).map(str::to_string))
            };
            lines.push(ShellLine {
                file: file.clone(),
                line: number,
                text: line.trim().to_string(),
                only,
                stays,
            });
        }
    }
    lines
}

/// `line` without the spaces around it, and with one space for each run of spaces inside it.
fn squeezed(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why a line in Housekeeper's own environment files stays when an item goes.
const OWN_LINE: &str = "Housekeeper wrote it from what you set with it: `housekeeper env unset`, `alias unset` or `path \
                        remove` takes it out";

/// The item's own install folder, for an item installed in a folder of its own in the home folder (a script-installed
/// tool, a hand install): startup-file lines that name it are the item's (D36). A folder inside a source's install
/// root (an npm package under nvm, a cargo binary in `~/.cargo/bin`) or shared with another item belongs to the
/// source, so its lines are not the item's.
pub(crate) fn own_folder<'a>(
    home: &Path,
    package: &'a Package,
    installed: &[Package],
    install_roots: &[PathBuf],
) -> Option<&'a Path> {
    let location = package.location.as_deref()?;
    let relative = location.strip_prefix(home).ok()?;
    let shared = install_roots
        .iter()
        .any(|root| root != location && location.starts_with(root))
        || installed.iter().any(|other| {
            other.location.as_deref() == Some(location) && (other.source != package.source || other.id != package.id)
        });
    (!relative.as_os_str().is_empty() && !shared).then_some(location)
}

/// How a line may write `folder`: as it is, and inside the home folder also from `$HOME`, `${HOME}` and `~`.
pub(crate) fn written_forms(folder: &Path, home: &Path) -> Vec<String> {
    let mut forms = vec![folder.to_string_lossy().into_owned()];
    if let Ok(relative) = folder.strip_prefix(home) {
        let relative = relative.to_string_lossy();
        forms.extend([
            format!("$HOME/{relative}"),
            format!("${{HOME}}/{relative}"),
            format!("~/{relative}"),
        ]);
    }
    forms
}

/// `line` names `path` itself or something inside it, not a longer name that starts or ends the same (`~/.nvmrc`,
/// `/mnt/backup/home/u/.nvm`).
pub(crate) fn mentions(line: &str, path: &str) -> bool {
    let part_of_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    line.match_indices(path).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + path.len()..].chars().next();
        !before.is_some_and(|c| part_of_name(c) || matches!(c, '/' | '~' | '$')) && !after.is_some_and(part_of_name)
    })
}

impl Housekeeper {
    /// Measures each of `leftovers`' folders, looking at no more than `budget` files and folders in each, and sorts
    /// them largest first. `show` leaves leftovers unmeasured: a large folder takes seconds to walk.
    pub fn measure_leftovers(&self, leftovers: &mut Leftovers, budget: usize) {
        for folder in &mut leftovers.folders {
            let (bytes, complete) = size(&self.host, &folder.path, budget);
            folder.size_bytes = Some(bytes);
            folder.size_complete = complete;
        }
        leftovers
            .folders
            .sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
    }

    /// Moves a leftover folder the user chose to the Trash (D7), after checking it is still the folder that was found
    /// (D37): nothing on its path is a symlink, it is still directly inside one of the leftover folders, and its
    /// device, inode and owner are unchanged. Any difference leaves it where it is.
    pub fn trash_leftover(&self, leftover: &Leftover) -> Result<Trashed, TrashError> {
        let in_a_root = |parent: &Path| {
            roots(self.platform.as_ref(), &self.host)
                .iter()
                .any(|root| root.dir == parent)
        };
        self.trash_found(leftover, in_a_root)
    }

    /// [`trash_leftover`](Self::trash_leftover) for a folder whose place `parent_is_right` vouches for: the folder it
    /// is directly inside must be one it accepts.
    pub(crate) fn trash_found(
        &self,
        leftover: &Leftover,
        parent_is_right: impl Fn(&Path) -> bool,
    ) -> Result<Trashed, TrashError> {
        let changed = |reason: &str| TrashError::Changed {
            path: leftover.path.clone(),
            reason: reason.to_string(),
        };
        let Some(found) = leftover.identity else {
            return Err(changed(
                "this system does not tell whether it is still the folder that was found",
            ));
        };
        if self.host.symlink_metadata(&leftover.path).is_none() {
            return Err(TrashError::Missing(leftover.path.clone()));
        }
        if self.host.canonical(&leftover.path) != leftover.path {
            return Err(changed("a part of its path is now a symbolic link"));
        }
        let parent = leftover.path.parent().unwrap_or(Path::new("/"));
        if !parent_is_right(parent) {
            return Err(changed(
                "it is no longer directly inside a folder programs keep their state in",
            ));
        }
        if FileIdentity::of(&self.host, &leftover.path) != Some(found) {
            return Err(changed("it is not the same folder as when it was found"));
        }
        if self
            .host
            .symlink_metadata(&leftover.path)
            .is_none_or(|meta| !meta.is_dir())
        {
            return Err(changed("it is no longer a folder"));
        }
        trash(&self.host, &leftover.path, unix_now())
    }
}

/// What looking at a folder found: the size of its files, whether that is all of them, and when anything in it was last
/// written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Walked {
    pub bytes: u64,
    /// Every file and folder was looked at; false when the walk stopped at its budget.
    pub complete: bool,
    /// The latest modification time of the folder and of the files in it that were looked at, in seconds since the Unix
    /// epoch; `None` when the system tells no times.
    pub newest: Option<i64>,
}

/// Size of the files under `dir`, not following symlinks, from at most `budget` files and folders; folders that cannot
/// be read count as empty. Also whether it looked at everything.
pub(crate) fn size(host: &Host, dir: &Path, budget: usize) -> (u64, bool) {
    let walked = walk(host, dir, budget);
    (walked.bytes, walked.complete)
}

/// [`size`], and when anything in `dir` was last written.
pub(crate) fn walk(host: &Host, dir: &Path, budget: usize) -> Walked {
    let mut walked = Walked {
        bytes: 0,
        complete: true,
        newest: host.metadata(dir).and_then(|meta| modified(&meta)),
    };
    let mut seen = 0;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = host.read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            if seen == budget {
                walked.complete = false;
                return walked;
            }
            seen += 1;
            match entry.file_type {
                _ if entry.is_symlink => {}
                Some(FileType::Dir) => pending.push(entry.path),
                Some(FileType::File { .. }) => {
                    if let Some(meta) = host.metadata(&entry.path) {
                        walked.bytes += meta.len();
                        walked.newest = walked.newest.max(modified(&meta));
                    }
                }
                _ => {}
            }
        }
    }
    walked
}

/// When `meta` was last written, in seconds since the Unix epoch.
fn modified(meta: &std::fs::Metadata) -> Option<i64> {
    let at = meta.modified().ok()?;
    match at.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).ok(),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remove::{Actor, RemovalPlan, Step, Tier};
    use crate::show::Lookup;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::{FakeRunner, Fixture, HOME};

    fn leftovers(hk: &crate::inventory::Housekeeper, query: &str) -> Leftovers {
        match hk.show(query) {
            Lookup::Found(details) => details.leftovers,
            other => panic!("expected one item, got {other:?}"),
        }
    }

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    #[test]
    fn folders_named_after_the_item_are_found_by_kind_largest_first() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/Tool/settings.ini"), "0123456789")
            .file(&home(".cache/tool/blob"), "x".repeat(100))
            .file(&home(".local/share/org.example.Tool/db"), "12345")
            .file(&home(".local/share/fonts/tool.ttf"), "shared")
            .file(&home(".config/toolbox/other"), "not this one");
        let mut tool = package("dpkg", "tool", None, &[]);
        tool.app_ids = vec!["org.example.Tool".into()];
        let snap_tool = package("snap", "tool", None, &[]);
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![tool],
                    ..Stub::default()
                },
                Stub {
                    id: "snap",
                    packages: vec![snap_tool],
                    ..Stub::default()
                },
            ],
        );

        let mut found = leftovers(&hk, "dpkg:tool");
        assert!(
            found.folders.iter().all(|f| f.size_bytes.is_none()),
            "show does not measure"
        );
        hk.measure_leftovers(&mut found, MEASURE_BUDGET);
        let summary: Vec<(String, LeftoverKind, Option<u64>, bool)> = found
            .folders
            .iter()
            .map(|f| (f.path.display().to_string(), f.kind, f.size_bytes, f.size_complete))
            .collect();
        assert_eq!(
            summary,
            [
                (home(".cache/tool"), LeftoverKind::Cache, Some(100), true),
                (home(".config/Tool"), LeftoverKind::Config, Some(10), true),
                (home(".local/share/org.example.Tool"), LeftoverKind::Data, Some(5), true),
            ]
        );
        assert!(!LeftoverKind::Cache.is_user_data() && LeftoverKind::Config.is_user_data());
        assert!(
            !found.folders[0].unseen_copies,
            "a system package has no copies Housekeeper does not read"
        );
        assert_eq!(
            found.folders[0].also_used_by,
            ["snap:tool"],
            "the snap install of the same app may still use it"
        );
    }

    #[test]
    fn measuring_stops_at_the_budget_and_says_so() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/tool/a"), "1")
            .file(&home(".cache/tool/b"), "22")
            .file(&home(".cache/tool/c"), "333");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![package("dpkg", "tool", None, &[])],
                ..Stub::default()
            }],
        );
        let size = |budget| {
            let mut found = leftovers(&hk, "dpkg:tool");
            hk.measure_leftovers(&mut found, budget);
            (found.folders[0].size_bytes, found.folders[0].size_complete)
        };
        assert_eq!(size(2), (Some(3), false), "a and b counted, c not");
        assert_eq!(size(3), (Some(6), true), "exactly the budget is everything");
    }

    #[test]
    fn folders_holding_installs_are_not_leftovers() {
        let fixture = Fixture::new();
        let app = home(".local/share/flatpak/app/org.example.App");
        fixture.file(&format!("{app}/current/files/bin/app"), "");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![package("dpkg", "flatpak", None, &[])],
                    ..Stub::default()
                },
                Stub {
                    id: "flatpak",
                    packages: vec![package("flatpak", "org.example.App", Some(&app), &[])],
                    ..Stub::default()
                },
            ],
        );
        assert!(leftovers(&hk, "dpkg:flatpak").folders.is_empty());
    }

    #[test]
    fn shell_lines_name_the_items_own_folder_or_its_installer_and_say_which_come_out_with_it() {
        let fixture = Fixture::new();
        fixture
            .file(
                &home(".bashrc"),
                "alias ll='ls -l'\n\
                 export NVM_DIR=\"$HOME/.nvm\"\n\
                 [ -s \"$NVM_DIR/nvm.sh\" ] && . \"$NVM_DIR/nvm.sh\"   # This loads nvm\n\
                 source ~/.nvmrc-helper\n\
                 export PATH=/home/user/.nvm/bin:$PATH\n\
                 export PATH=\"$HOME/.cargo/bin:$PATH\"\n\
                 cp -r /mnt/backup/home/user/.nvm /tmp\n\
                 if [ -d ~/.nvm ]; then\n\
                 \x20 alias n=~/.nvm/nvm-exec\n\
                 fi\n",
            )
            .file(
                &home(".config/housekeeper/env.sh"),
                "export PATH=\"$HOME/.nvm/versions/bin:$PATH\"\n",
            );
        let nvm = home(".nvm");
        let cargo_bin = home(".cargo/bin");
        let mut plan = RemovalPlan::new(Tier::Recipe, vec![Step::trash(Actor::User, &nvm)]);
        plan.lines = vec!["[ -s \"$NVM_DIR/nvm.sh\" ] && . \"$NVM_DIR/nvm.sh\" # This loads nvm".into()];
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "manual",
                    packages: vec![package("manual", "nvm", Some(&nvm), &[])],
                    plan: Some(plan),
                    ..Stub::default()
                },
                Stub {
                    id: "cargo",
                    packages: vec![package("cargo", "ripgrep", Some(&cargo_bin), &[])],
                    roots: vec!["/home/user/.cargo"],
                    ..Stub::default()
                },
            ],
        );

        let lines: Vec<(usize, Option<LineUse>, bool, bool)> = leftovers(&hk, "manual:nvm")
            .shell_lines
            .into_iter()
            .map(|line| (line.line, line.only.clone(), line.stays.is_some(), line.preselected()))
            .collect();
        let variable = Some(LineUse::Variable { name: "NVM_DIR".into() });
        assert_eq!(
            lines,
            [
                (2, variable, false, true),
                (3, Some(LineUse::Installer), false, true),
                (5, Some(LineUse::Path), false, true),
                // Inside an `if`: taking either out alone would break the file.
                (8, None, true, false),
                (9, None, true, false),
                // Housekeeper's own file changes only through `housekeeper path remove`.
                (1, None, true, false),
            ]
        );
        assert!(
            leftovers(&hk, "cargo:ripgrep").shell_lines.is_empty(),
            "~/.cargo/bin is cargo's folder, shared by every crate"
        );
    }

    #[test]
    fn folders_several_programs_share_are_never_one_items() {
        // Fedora and Arch have a package named `dconf`; `~/.config/dconf` holds every GNOME app's settings.
        let fixture = Fixture::new();
        fixture.file(&home(".config/fonts/fonts.conf"), "everyone's");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "rpm",
                packages: vec![package("rpm", "Fonts", None, &[])],
                ..Stub::default()
            }],
        );
        assert!(leftovers(&hk, "rpm:Fonts").folders.is_empty());
    }

    #[test]
    fn sandboxed_items_have_leftovers_only_in_their_sources_folders() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/org.example.App/native.ini"), "")
            .file(&home(".var/app/org.example.App/config/app.ini"), "");
        let mut native = package("dpkg", "app", None, &[]);
        native.app_ids = vec!["org.example.App".into()];
        let sandboxed = |id: &str| {
            let mut app = package("flatpak", "org.example.App", None, &[]);
            app.id = id.into();
            app.app_ids = vec!["org.example.App".into()];
            app.sandboxed = true;
            app
        };
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![native],
                    ..Stub::default()
                },
                Stub {
                    id: "flatpak",
                    packages: vec![sandboxed("system/app"), sandboxed("user/app")],
                    state_roots: vec!["/home/user/.var/app"],
                    ..Stub::default()
                },
            ],
        );
        let folders = |query: &str| -> Vec<(String, Vec<String>)> {
            leftovers(&hk, query)
                .folders
                .into_iter()
                .map(|f| (f.path.display().to_string(), f.also_used_by))
                .collect()
        };

        assert_eq!(
            folders("dpkg:app"),
            [(home(".config/org.example.App"), Vec::new())],
            "the Flatpak's own folder is not the native install's, and the Flatpak cannot use ~/.config"
        );
        assert_eq!(
            folders("flatpak:system/app"),
            [(home(".var/app/org.example.App"), vec!["flatpak:user/app".to_string()])],
            "a sandboxed app's state is in its source's folder, shared by its other installation"
        );
    }

    #[test]
    fn language_packages_may_have_copies_housekeeper_does_not_read() {
        let fixture = Fixture::new();
        fixture.file(&home(".config/matplotlib/matplotlibrc"), "");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "pip",
                packages: vec![package("pip", "matplotlib", None, &[])],
                language: true,
                ..Stub::default()
            }],
        );
        let found = leftovers(&hk, "pip:matplotlib");
        assert_eq!(found.folders.len(), 1);
        assert!(
            found.folders[0].unseen_copies,
            "a virtual environment's copy may use it too"
        );
    }

    fn tool_housekeeper(fixture: &Fixture) -> crate::inventory::Housekeeper {
        housekeeper(
            fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![package("dpkg", "tool", None, &[])],
                ..Stub::default()
            }],
        )
    }

    #[test]
    fn a_chosen_leftover_goes_to_the_trash_only_while_it_is_the_folder_that_was_found() {
        let fixture = Fixture::new();
        fixture.file(&home(".cache/tool/blob"), "x");
        let hk = tool_housekeeper(&fixture);
        let found = leftovers(&hk, "dpkg:tool").folders.remove(0);
        assert!(found.preselected(), "a cache nothing else uses");
        assert!(found.identity.is_some());

        let trashed = hk.trash_leftover(&found).unwrap();
        assert_eq!(trashed.to, Path::new(&home(".local/share/Trash/files/tool")));
        assert!(
            matches!(hk.trash_leftover(&found), Err(TrashError::Missing(_))),
            "already gone"
        );
    }

    #[test]
    fn a_leftover_swapped_for_a_symlink_or_another_folder_stays_where_it_is() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/tool/blob"), "x")
            .file(&home("Documents/precious"), "!");
        let hk = tool_housekeeper(&fixture);
        let found = leftovers(&hk, "dpkg:tool").folders.remove(0);
        let host = fixture.host(FakeRunner::new());

        // Between the plan and the removal, the folder becomes a link to the user's documents.
        host.rename(home(".cache/tool"), home(".cache/tool-old")).unwrap();
        fixture.symlink(&home(".cache/tool"), &home("Documents"));
        let refused = hk.trash_leftover(&found).unwrap_err().to_string();
        assert!(refused.contains("symbolic link"), "{refused}");
        assert!(host.exists(home("Documents/precious")));

        // Or another folder of the same name takes its place.
        host.remove_file(home(".cache/tool")).unwrap();
        fixture.dir(&home(".cache/tool"));
        let refused = hk.trash_leftover(&found).unwrap_err().to_string();
        assert!(refused.contains("not the same folder"), "{refused}");
    }
}
