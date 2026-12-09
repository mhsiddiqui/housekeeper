//! Storage: where the disk goes. What each installed item takes, in its own files and in the per-user folders named
//! after it (the folders leftover discovery finds, D36), by item and by source (plan 10.1, decision D67).
//!
//! The result is measured, then kept in the user's cache folder (`$XDG_CACHE_HOME/housekeeper/storage.json`) so a front
//! end can show it at once and measure again in the background, as it does the last scan (D39). A stored result is
//! only ever shown. Nothing here changes anything.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use serde::{Deserialize, Serialize};

use crate::history::unix_now;
use crate::host::Host;
use crate::inventory::{Housekeeper, Scan};
use crate::leftovers::{self, LeftoverKind};
use crate::model::{Package, SourceId};
use crate::source::SourceError;
use crate::usage::{FolderWrite, LastSign, last_sign};

/// Version of the JSON document produced from a [`Storage`]; also the version a stored one must have to be read.
pub const STORAGE_SCHEMA: u32 = 2;

/// How many files and folders [`Housekeeper::storage`] looks at in each folder before it stops counting. Far above
/// [`MEASURE_BUDGET`](crate::MEASURE_BUDGET), which keeps `show` quick: a storage view is where a big cache is the
/// answer, and a folder that still does not fit is said to hold "at least" what was counted.
pub const STORAGE_BUDGET: usize = 500_000;

/// What the installed items take on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Storage {
    pub schema: u32,
    /// When it was measured, in seconds since the Unix epoch.
    pub measured_at: i64,
    /// Every item with a known size, largest first (its files and its folders together).
    pub items: Vec<StorageItem>,
    /// Sources that have an item, in scan order.
    pub sources: Vec<SourceStorage>,
    /// What the items' own files take, where the source knows it.
    pub installed_bytes: u64,
    /// What the per-user folders take, each folder counted once however many items use it.
    pub folders_bytes: u64,
    /// Items whose size no source knew and that have no folder: they are in no total.
    pub unmeasured: usize,
    /// Problems outside any one item; the totals may be low.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// One item and what it takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageItem {
    pub source: SourceId,
    /// The item's ID within its source (`source:id` is how the other commands name it).
    pub id: String,
    /// Its display name.
    pub name: String,
    /// It is an app or tool someone installed on purpose, which a list of installed apps shows by default
    /// ([`Package::is_users_choice`]), not a library, runtime or component.
    pub listed: bool,
    /// What its own files take, when its source knows (`None`: unknown, not zero).
    pub installed_bytes: Option<u64>,
    /// The latest sign that it was used (D74): something in its own folders written, or a document it opened. `None`
    /// when there is no sign, which says nothing about whether it is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sign: Option<LastSign>,
    /// Its per-user folders, largest first.
    pub folders: Vec<StorageFolder>,
    /// `installed_bytes` and the folders together. A folder shared with another item counts here for each of them.
    pub total_bytes: u64,
}

/// A per-user folder named after an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageFolder {
    pub path: PathBuf,
    pub kind: LeftoverKind,
    /// The size of the files in it (symlinks are not followed).
    pub bytes: u64,
    /// `bytes` counts every file in it; false when counting stopped at the budget, so the folder holds more.
    pub complete: bool,
    /// When anything in it was last written, in seconds since the Unix epoch; only when it was looked at to the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_written: Option<i64>,
    /// Other items (`source:id`) whose names match the folder too: it may be theirs as well.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_with: Vec<String>,
}

/// What one source's items take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStorage {
    pub id: SourceId,
    pub label: String,
    /// Items of the source, with a size or not.
    pub items: usize,
    /// What its items' own files take; `None` when the source reports no size for any of them (npm, cargo).
    pub installed_bytes: Option<u64>,
    /// The folders counted once overall and given to the first item (by `source:id`) that has them, so the sources'
    /// folders add up to [`Storage::folders_bytes`].
    pub folders_bytes: u64,
}

impl Storage {
    /// Everything the items take: their own files and their folders.
    pub fn total_bytes(&self) -> u64 {
        self.installed_bytes + self.folders_bytes
    }

    /// What the own files of the listed apps and tools take (`StorageItem::listed`): the part of
    /// `installed_bytes` that a list of installed apps adds up, the rest being libraries, runtimes and components.
    pub fn listed_installed_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|item| item.listed)
            .filter_map(|item| item.installed_bytes)
            .sum()
    }
}

fn file(host: &Host) -> PathBuf {
    host.cache_home().join("housekeeper").join("storage.json")
}

impl Housekeeper {
    /// What the items of `scan` take: their sizes as their sources know them, and the folders [leftover
    /// discovery](crate::leftovers) finds for them, measured up to `budget` files and folders each (the folders in
    /// parallel). The result is stored as the last one ([`last_storage`](Self::last_storage)); one that cannot be
    /// stored is a warning.
    pub fn storage(&self, scan: &Scan, budget: usize) -> Storage {
        let install_roots = leftovers::install_roots(self.platform.as_ref(), &self.host);
        let found: Vec<(&Package, Vec<leftovers::Leftover>)> = scan
            .packages
            .iter()
            .map(|package| {
                let folders = leftovers::folders(
                    self.platform.as_ref(),
                    &self.host,
                    package,
                    &scan.packages,
                    &install_roots,
                );
                (package, folders)
            })
            .collect();

        // A folder several items name is measured once.
        let mut paths: Vec<PathBuf> = found
            .iter()
            .flat_map(|(_, folders)| folders.iter().map(|folder| folder.path.clone()))
            .collect();
        paths.sort();
        paths.dedup();
        let walked = measure_with(&paths, |path| leftovers::walk(&self.host, path, budget));
        let sizes: HashMap<PathBuf, (u64, bool)> = walked
            .iter()
            .map(|(path, found)| (path.clone(), (found.bytes, found.complete)))
            .collect();
        let recent = self.recent_apps();

        let mut items: Vec<StorageItem> = Vec::new();
        let mut unmeasured = 0;
        for (package, folders) in &found {
            let writes: Vec<FolderWrite> = folders
                .iter()
                .map(|folder| {
                    let found = walked.get(&folder.path);
                    FolderWrite {
                        newest: found.and_then(|found| found.newest),
                        complete: found.is_none_or(|found| found.complete),
                        shared: !folder.also_used_by.is_empty(),
                    }
                })
                .collect();
            let last_sign = last_sign(package, &writes, &recent);
            let mut folders: Vec<StorageFolder> = folders
                .iter()
                .map(|folder| {
                    let (bytes, complete) = sizes.get(&folder.path).copied().unwrap_or((0, true));
                    StorageFolder {
                        path: folder.path.clone(),
                        kind: folder.kind,
                        bytes,
                        complete,
                        last_written: walked
                            .get(&folder.path)
                            .filter(|found| found.complete)
                            .and_then(|found| found.newest),
                        shared_with: folder.also_used_by.clone(),
                    }
                })
                .collect();
            folders.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
            if package.size_bytes.is_none() && folders.is_empty() {
                unmeasured += 1;
                continue;
            }
            let total_bytes = package.size_bytes.unwrap_or(0) + folders.iter().map(|folder| folder.bytes).sum::<u64>();
            items.push(StorageItem {
                source: package.source.clone(),
                id: package.id.clone(),
                name: package.display_name().to_string(),
                listed: package.is_users_choice(),
                installed_bytes: package.size_bytes,
                last_sign,
                folders,
                total_bytes,
            });
        }

        let sources = by_source(scan, &items, &found, &sizes);
        let installed_bytes = items.iter().filter_map(|item| item.installed_bytes).sum();
        let folders_bytes = paths
            .iter()
            .filter_map(|path| sizes.get(path))
            .map(|(bytes, _)| bytes)
            .sum();
        items.sort_by(|a, b| {
            b.total_bytes
                .cmp(&a.total_bytes)
                .then_with(|| (&a.source, &a.id).cmp(&(&b.source, &b.id)))
        });

        let mut storage = Storage {
            schema: STORAGE_SCHEMA,
            measured_at: unix_now(),
            items,
            sources,
            installed_bytes,
            folders_bytes,
            unmeasured,
            warnings: Vec::new(),
        };
        if let Err(error) = self.store_storage(&storage) {
            storage
                .warnings
                .push(format!("could not store this result for next time: {error}"));
        }
        storage
    }

    fn store_storage(&self, storage: &Storage) -> Result<(), SourceError> {
        // Serializing cannot fail: every field is plain data with string keys.
        let bytes = serde_json::to_vec(storage).unwrap_or_default();
        self.host.write_atomic(file(&self.host), &bytes)
    }

    /// The last storage result, if one was stored and this version can read it. A missing, damaged or differently shaped
    /// file (another `schema`) is no result.
    pub fn last_storage(&self) -> Option<Storage> {
        let text = self.host.read_optional(file(&self.host)).ok()??;
        serde_json::from_str::<Storage>(&text)
            .ok()
            .filter(|storage| storage.schema == STORAGE_SCHEMA)
    }
}

/// The sources with an item, in scan order, each with what its items take. A folder is given to one source only: the
/// first (by `source:id`) of the items that name it.
fn by_source(
    scan: &Scan,
    items: &[StorageItem],
    found: &[(&Package, Vec<leftovers::Leftover>)],
    sizes: &HashMap<PathBuf, (u64, bool)>,
) -> Vec<SourceStorage> {
    let mut owner: BTreeMap<&PathBuf, (String, &SourceId)> = BTreeMap::new();
    for (package, folders) in found {
        for folder in folders {
            let key = package.key();
            match owner.get(&folder.path) {
                Some((first, _)) if *first <= key => {}
                _ => {
                    owner.insert(&folder.path, (key, &package.source));
                }
            }
        }
    }
    scan.sources
        .iter()
        .filter_map(|report| {
            let id = &report.info.id;
            let mine: Vec<&StorageItem> = items.iter().filter(|item| item.source == *id).collect();
            let items_of_source = found.iter().filter(|(package, _)| package.source == *id).count();
            if items_of_source == 0 {
                return None;
            }
            Some(SourceStorage {
                id: id.clone(),
                label: report.info.label.to_string(),
                items: items_of_source,
                installed_bytes: mine
                    .iter()
                    .filter_map(|item| item.installed_bytes)
                    .reduce(|total, bytes| total + bytes),
                folders_bytes: owner
                    .iter()
                    .filter(|(_, (_, source))| *source == id)
                    .filter_map(|(path, _)| sizes.get(*path))
                    .map(|(bytes, _)| bytes)
                    .sum(),
            })
        })
        .collect()
}

/// The size of each of `paths` ([`leftovers::size`]), measured by several threads at once: it is time spent waiting
/// for the disk.
pub(crate) fn measure(host: &Host, paths: &[PathBuf], budget: usize) -> HashMap<PathBuf, (u64, bool)> {
    measure_with(paths, |path| leftovers::size(host, path, budget))
}

/// `look` at each of `paths`, by several threads at once.
pub(crate) fn measure_with<T: Send>(paths: &[PathBuf], look: impl Fn(&Path) -> T + Sync) -> HashMap<PathBuf, T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(HashMap::new());
    let workers = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(8)
        .min(paths.len().max(1));
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = look(path);
                    done.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(path.clone(), found);
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Selection;
    use crate::model::{InstallReason, PackageKind};
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::{Fixture, HOME};

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    fn sized(mut package: Package, bytes: u64) -> Package {
        package.size_bytes = Some(bytes);
        package
    }

    #[test]
    fn an_item_takes_its_own_files_and_its_folders_and_the_biggest_comes_first() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/tool/settings"), "0123456789")
            .file(&home(".cache/tool/blob"), "x".repeat(100))
            .file(&home(".config/small/a"), "1");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![
                    sized(package("dpkg", "small", None, &[]), 1_000),
                    sized(package("dpkg", "tool", None, &[]), 500),
                ],
                ..Stub::default()
            }],
        );
        let storage = hk.storage(&hk.scan(&Selection::All), STORAGE_BUDGET);

        let ids: Vec<&str> = storage.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["small", "tool"], "1001 bytes, then 610");
        assert_eq!(
            storage.items[0].total_bytes, 1_001,
            "1000 of its own files and the 1 byte in its folder"
        );

        let tool = &storage.items[1];
        assert_eq!((tool.installed_bytes, tool.total_bytes), (Some(500), 610));
        let folders: Vec<(String, LeftoverKind, u64, bool)> = tool
            .folders
            .iter()
            .map(|f| (f.path.display().to_string(), f.kind, f.bytes, f.complete))
            .collect();
        assert_eq!(
            folders,
            [
                (home(".cache/tool"), LeftoverKind::Cache, 100, true),
                (home(".config/tool"), LeftoverKind::Config, 10, true),
            ]
        );
        assert_eq!((storage.installed_bytes, storage.folders_bytes), (1_500, 111));
        assert_eq!(storage.total_bytes(), 1_611);
    }

    #[test]
    fn the_own_files_of_listed_apps_are_told_from_those_of_libraries_and_runtimes() {
        let fixture = Fixture::new();
        let mut library = sized(package("dpkg", "libfoo", None, &[]), 7_000);
        library.kind = PackageKind::Library;
        let mut dependency = sized(package("dpkg", "helper", None, &[]), 300);
        dependency.reason = InstallReason::Dependency;
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![sized(package("dpkg", "tool", None, &[]), 500), library, dependency],
                ..Stub::default()
            }],
        );
        let storage = hk.storage(&hk.scan(&Selection::All), STORAGE_BUDGET);

        let listed: Vec<(&str, bool)> = storage
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.listed))
            .collect();
        assert_eq!(listed, [("libfoo", false), ("tool", true), ("helper", false)]);
        assert_eq!(storage.listed_installed_bytes(), 500);
        assert_eq!(storage.installed_bytes, 7_800);
    }

    #[test]
    fn a_folder_two_items_name_is_in_each_of_them_but_in_the_totals_once() {
        let fixture = Fixture::new();
        fixture.file(&home(".config/tool/settings"), "0123456789");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![sized(package("dpkg", "tool", None, &[]), 100)],
                    ..Stub::default()
                },
                Stub {
                    id: "snap",
                    packages: vec![sized(package("snap", "tool", None, &[]), 200)],
                    ..Stub::default()
                },
            ],
        );
        let storage = hk.storage(&hk.scan(&Selection::All), STORAGE_BUDGET);

        for item in &storage.items {
            assert_eq!(item.folders.len(), 1, "{} has the folder", item.source);
        }
        let dpkg = storage
            .items
            .iter()
            .find(|item| item.source.as_str() == "dpkg")
            .unwrap();
        assert_eq!(dpkg.folders[0].shared_with, ["snap:tool"]);
        assert_eq!(storage.folders_bytes, 10, "counted once");
        let by_source: Vec<(&str, u64)> = storage
            .sources
            .iter()
            .map(|source| (source.id.as_str(), source.folders_bytes))
            .collect();
        assert_eq!(
            by_source,
            [("dpkg", 10), ("snap", 0)],
            "given to the first, so the sources add up"
        );
    }

    #[test]
    fn an_item_with_no_known_size_and_no_folder_is_counted_apart_and_a_cut_folder_says_so() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/big/a"), "1")
            .file(&home(".cache/big/b"), "22")
            .file(&home(".cache/big/c"), "333");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![package("dpkg", "big", None, &[]), package("dpkg", "nothing", None, &[])],
                ..Stub::default()
            }],
        );
        let storage = hk.storage(&hk.scan(&Selection::All), 2);

        assert_eq!(storage.unmeasured, 1);
        assert_eq!(storage.items.len(), 1);
        let folder = &storage.items[0].folders[0];
        assert_eq!((folder.bytes, folder.complete), (3, false), "a and b counted, c not");
        assert_eq!(storage.items[0].installed_bytes, None, "unknown is not zero");
    }

    #[test]
    fn the_result_is_kept_and_a_damaged_or_newer_one_is_ignored() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![sized(package("dpkg", "tool", None, &[]), 5)],
                ..Stub::default()
            }],
        );
        assert_eq!(hk.last_storage(), None, "nothing stored yet");

        let storage = hk.storage(&hk.scan(&Selection::All), STORAGE_BUDGET);
        assert!(storage.warnings.is_empty());
        assert_eq!(hk.last_storage(), Some(storage.clone()));

        let path = home(".cache/housekeeper/storage.json");
        let mut newer = storage;
        newer.schema = STORAGE_SCHEMA + 1;
        fixture.file(&path, serde_json::to_vec(&newer).unwrap());
        assert_eq!(hk.last_storage(), None);
        fixture.file(&path, "{\"schema\": 1, \"measured_at\": ");
        assert_eq!(hk.last_storage(), None);
    }

    #[test]
    fn an_item_with_its_own_folders_shows_when_they_were_last_written_and_a_shared_folder_says_nothing() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/tool/settings"), "1")
            .aged(&home(".config/tool/settings"), 10)
            .aged(&home(".config/tool"), 10)
            .file(&home(".cache/tool/blob"), "1")
            .aged(&home(".cache/tool/blob"), 40)
            .aged(&home(".cache/tool"), 40)
            .file(&home(".config/twin/settings"), "1")
            .aged(&home(".config/twin/settings"), 5)
            .aged(&home(".config/twin"), 5);
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![
                        sized(package("dpkg", "tool", None, &[]), 10),
                        sized(package("dpkg", "twin", None, &[]), 10),
                    ],
                    ..Stub::default()
                },
                Stub {
                    id: "snap",
                    packages: vec![sized(package("snap", "twin", None, &[]), 10)],
                    ..Stub::default()
                },
            ],
        );
        let storage = hk.storage(&hk.scan(&Selection::All), STORAGE_BUDGET);

        let item = |source: &str, id: &str| {
            storage
                .items
                .iter()
                .find(|item| item.source.as_str() == source && item.id == id)
                .unwrap()
        };
        let sign = item("dpkg", "tool").last_sign.expect("a folder was written");
        let days_ago = (unix_now() - sign.at) / 86_400;
        assert_eq!(
            (sign.from, days_ago),
            (crate::usage::SignFrom::Folders, 10),
            "the newer of its two folders"
        );
        assert_eq!(
            item("dpkg", "twin").last_sign,
            None,
            "the folder may be the other twin's"
        );
        assert!(
            item("dpkg", "tool")
                .folders
                .iter()
                .all(|folder| folder.last_written.is_some())
        );
    }
}
