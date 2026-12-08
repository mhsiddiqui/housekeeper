//! Caches: what package managers and programs keep downloaded and rebuild when they need it (plan 10.3, decision D69).
//!
//! Two kinds are found. A package manager's own cache (apt's archives, npm's `_cacache`, cargo's downloaded crates) is
//! known by the tool that fills it; the system's tool empties its own with its own command through the root helper,
//! the user's tools' go to the Trash. And a folder in the user's cache folder that no installed item is named after and
//! that is not shared, one nothing installed uses: listed, and ticked only once nothing in it has been written for
//! [`STALE_AFTER_SECS`]. Found here; chosen caches are cleaned after being checked again
//! ([`Housekeeper::clean_caches`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::history::{Change, ChangeOutcome, HistoryEntry, unix_now};
use crate::host::{FileType, Host};
use crate::inventory::{Housekeeper, Scan, Selection};
use crate::leftovers::{self, FileIdentity, Leftover, LeftoverKind};
use crate::queue::{Cancel, Event};
use crate::remove::Step;
use crate::removed::own_folders;
use crate::storage::measure_with;

/// How long nothing in a folder of the user's cache folder has been written before a cache nothing installed names is
/// ticked: 90 days.
pub const STALE_AFTER_SECS: i64 = 90 * 86_400;

/// Caches a source's own tool keeps in the user's home folder (a [`Source`](crate::Source) offers them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCache {
    /// What the front ends call it (`npm`).
    pub id: String,
    /// What it is, in words (`npm's download cache`).
    pub label: String,
    /// The folders it fills (logical, absolute); one that is not there is left out.
    pub folders: Vec<PathBuf>,
}

/// Where a cache comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheKind {
    /// A package manager's own.
    PackageManager,
    /// A folder in the user's cache folder that nothing installed is named after.
    Unnamed,
}

/// How a cache is cleaned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "kebab-case")]
pub enum Clean {
    /// Its folders go to the Trash (D43), as the user.
    Trash,
    /// The system's package tool empties it with its own command, which `argv` shows, through the root helper (D40).
    Tool { tool: String, argv: Vec<String> },
}

/// One cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    /// Names it for the user: `apt`, `npm`, `folder:ms-playwright`.
    pub id: String,
    pub kind: CacheKind,
    /// What it is, in words.
    pub label: String,
    /// The folders it fills; measured once the caches are.
    pub folders: Vec<Leftover>,
    pub clean: Clean,
    /// When anything in it was last written, in seconds since the Unix epoch; known once measured, and not for a
    /// cache that is not folders in the user's home (the tool knows what it keeps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_written: Option<i64>,
    /// What cleaning does not take, when it is not everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps: Option<String>,
    /// Whether cleaning takes it unless the user says otherwise: a package manager's cache always; a folder nothing
    /// installed names only when it is measured, all of it, and nothing in it was written for [`STALE_AFTER_SECS`].
    pub selected: bool,
}

impl Cache {
    /// What its folders take; only meaningful once they are measured.
    pub fn bytes(&self) -> u64 {
        self.folders.iter().filter_map(|folder| folder.size_bytes).sum()
    }

    /// Every folder was measured to the end.
    pub fn complete(&self) -> bool {
        self.folders.iter().all(|folder| folder.size_complete)
    }
}

/// The caches found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caches {
    /// Largest first once measured.
    pub entries: Vec<Cache>,
    /// Problems that may hide a cache.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Housekeeper {
    /// The caches on this system, measured: each folder counts at most `budget` files and folders ([`STORAGE_BUDGET`]
    /// is the one a storage view uses). `scan` says which programs are installed.
    ///
    /// [`STORAGE_BUDGET`]: crate::STORAGE_BUDGET
    pub fn caches(&self, scan: &Scan, budget: usize) -> Caches {
        let mut caches = self.find_caches(scan);
        let mut paths: Vec<PathBuf> = caches
            .entries
            .iter()
            .flat_map(|cache| cache.folders.iter().map(|folder| folder.path.clone()))
            .collect();
        paths.sort();
        paths.dedup();
        let walked = measure_with(&paths, |path| leftovers::walk(&self.host, path, budget));
        let now = unix_now();
        for cache in &mut caches.entries {
            let mut newest = None;
            for folder in &mut cache.folders {
                if let Some(found) = walked.get(&folder.path) {
                    folder.size_bytes = Some(found.bytes);
                    folder.size_complete = found.complete;
                    newest = newest.max(found.newest);
                }
            }
            if cache.kind == CacheKind::Unnamed {
                cache.last_written = newest;
                cache.selected = cache.complete() && newest.is_some_and(|at| now - at > STALE_AFTER_SECS);
            }
        }
        // A cache with nothing in it is nothing to clean.
        caches.entries.retain(|cache| !cache.complete() || cache.bytes() > 0);
        caches.entries.sort_by(|a, b| {
            b.bytes()
                .cmp(&a.bytes())
                .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        caches
    }

    /// The caches of `scan`'s system, not measured, and every one not ticked that needs measuring to be.
    fn find_caches(&self, scan: &Scan) -> Caches {
        let host = &self.host;
        let platform = self.platform.as_ref();
        let mut caches = Caches::default();

        if let Some(tool) = platform.package_cache() {
            let folders = existing(host, &tool.cache_folders());
            if !folders.is_empty() {
                caches.entries.push(Cache {
                    id: tool.tool().to_string(),
                    kind: CacheKind::PackageManager,
                    label: format!("{}'s cache of packages", tool.tool()),
                    folders,
                    clean: Clean::Tool {
                        tool: tool.tool().to_string(),
                        argv: tool.clean_command(),
                    },
                    last_written: None,
                    keeps: tool.keeps().map(str::to_string),
                    selected: true,
                });
            }
        }
        for source in platform.sources() {
            for found in source.caches(host) {
                let folders = existing(host, &found.folders);
                if !folders.is_empty() {
                    caches.entries.push(Cache {
                        id: found.id,
                        kind: CacheKind::PackageManager,
                        label: found.label,
                        folders,
                        clean: Clean::Trash,
                        last_written: None,
                        keeps: None,
                        selected: true,
                    });
                }
            }
        }

        let known: Vec<PathBuf> = caches
            .entries
            .iter()
            .flat_map(|cache| cache.folders.iter().map(|folder| folder.path.clone()))
            .collect();
        let removed = self.find_removed(scan);
        caches.warnings.extend(removed.warnings.iter().cloned());
        let left_by_removed: HashSet<&Path> = removed
            .items
            .iter()
            .flat_map(|item| item.folders.iter().map(|folder| folder.path.as_path()))
            .collect();
        let named: HashSet<String> = scan.packages.iter().flat_map(leftovers::names).collect();
        let install_dirs: Vec<PathBuf> = scan
            .packages
            .iter()
            .filter_map(|package| package.location.clone())
            .chain(leftovers::install_roots(platform, host))
            .collect();
        let shared = platform.shared_state_folders();
        let own = own_folders(host);
        for (root, kind) in platform.leftover_roots(host) {
            if kind != LeftoverKind::Cache {
                continue;
            }
            let Ok(entries) = host.read_dir(&root) else {
                continue;
            };
            for entry in entries {
                let lower = entry.name.to_lowercase();
                if entry.file_type != Some(FileType::Dir)
                    || entry.is_symlink
                    || named.contains(&lower)
                    || shared.contains(&lower.as_str())
                    || own.contains(&entry.path)
                    || left_by_removed.contains(entry.path.as_path())
                    || known
                        .iter()
                        .any(|path| path.starts_with(&entry.path) || entry.path.starts_with(path))
                    || install_dirs.iter().any(|dir| dir.starts_with(&entry.path))
                {
                    continue;
                }
                let folders = existing(host, std::slice::from_ref(&entry.path));
                caches.entries.push(Cache {
                    id: format!("folder:{}", entry.name),
                    kind: CacheKind::Unnamed,
                    label: entry.name,
                    folders,
                    clean: Clean::Trash,
                    last_written: None,
                    keeps: None,
                    selected: false,
                });
            }
        }
        caches
    }

    /// Every folder of a cache that goes to the Trash, as a fresh scan finds them now (D37).
    pub(crate) fn cache_folders_now(&self) -> HashSet<PathBuf> {
        let scan = self.read(&Selection::All, true, |_, _| {});
        self.find_caches(&scan)
            .entries
            .into_iter()
            .filter(|cache| cache.clean == Clean::Trash)
            .flat_map(|cache| cache.folders.into_iter().map(|folder| folder.path))
            .collect()
    }

    /// Cleans `chosen` and records how it went in the history: the system's package tool empties its own cache through
    /// the root helper (one change each, waiting for the tool's lock), and the folders of the others go to the Trash as
    /// one change. Each folder is checked again from a fresh scan just before it goes (D37): it must still be a cache
    /// of a package manager or one nothing installed names, and the folder that was found. One that is not stays, with
    /// the reason. `cancel` stops a change before it starts.
    pub fn clean_caches(
        &self,
        chosen: &[Cache],
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Vec<crate::Recorded> {
        let mut recorded = Vec::new();
        for cache in chosen {
            if let Clean::Tool { tool, argv } = &cache.clean {
                let steps = [Step::clean_package_cache(tool, argv.clone())];
                let entry = change(format!("caches:{}", cache.id), cache.label.clone());
                recorded.push(self.carry_caches(entry, &steps, &[], cancel, events));
            }
        }
        let folders: Vec<Leftover> = chosen
            .iter()
            .filter(|cache| cache.clean == Clean::Trash)
            .flat_map(|cache| cache.folders.iter().cloned())
            .collect();
        if !folders.is_empty() {
            let entry = change("caches:folders".into(), "Caches in your home folder".into());
            recorded.push(self.carry_caches(entry, &[], &folders, cancel, events));
        }
        recorded
    }
}

/// A history entry for a cleaning, not yet carried out.
fn change(item: String, title: String) -> HistoryEntry {
    HistoryEntry {
        at: 0,
        change: Change::Caches,
        item,
        title,
        file: None,
        versions: Vec::new(),
        undoes: None,
        steps: Vec::new(),
        outcome: ChangeOutcome::NotDone,
    }
}

/// Of `paths`, the real folders (not links), as leftovers of the cache kind not yet measured.
fn existing(host: &Host, paths: &[PathBuf]) -> Vec<Leftover> {
    paths
        .iter()
        .filter(|path| host.symlink_metadata(path).is_some_and(|meta| meta.is_dir()))
        .map(|path| Leftover {
            path: path.clone(),
            kind: LeftoverKind::Cache,
            size_bytes: None,
            size_complete: false,
            also_used_by: Vec::new(),
            unseen_copies: false,
            identity: FileIdentity::of(host, path),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helper::{HelperOperation, HelperReply};
    use crate::history::{StepOutcome, history, remember};
    use crate::remove::Action;
    use crate::stub::{Stub, housekeeper, housekeeper_removing, package};
    use crate::testing::{FakeRunner, Fixture, HOME};

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    fn dpkg(names: &[&str]) -> Stub {
        Stub {
            id: "dpkg",
            packages: names.iter().map(|name| package("dpkg", name, None, &[])).collect(),
            ..Stub::default()
        }
    }

    fn npm() -> Stub {
        Stub {
            id: "npm",
            language: true,
            caches: vec![("npm", "npm's download cache", ".npm/_cacache")],
            ..Stub::default()
        }
    }

    fn ids(caches: &Caches) -> Vec<&str> {
        caches.entries.iter().map(|cache| cache.id.as_str()).collect()
    }

    #[test]
    fn package_managers_caches_and_stale_folders_nothing_installed_is_named_after_are_found() {
        let fixture = Fixture::new();
        fixture
            .file("/var/cache/stub/archives/a.pkg", "x".repeat(300))
            .file(&home(".npm/_cacache/content"), "x".repeat(200))
            .file(&home(".npm/_logs/log"), "not a cache")
            .file(&home(".cache/ghost-old/blob"), "x".repeat(100))
            .aged(&home(".cache/ghost-old/blob"), 200)
            .aged(&home(".cache/ghost-old"), 200)
            .file(&home(".cache/ghost-new/blob"), "x".repeat(50))
            .file(&home(".cache/tool/blob"), "named after an installed item")
            .file(&home(".cache/fonts/x"), "shared by programs")
            .file(&home(".cache/housekeeper/scan.json"), "Housekeeper's own");
        let hk = housekeeper(&fixture, "/usr/bin", vec![dpkg(&["tool"]), npm()]);
        let caches = hk.caches(&hk.scan(&Selection::All), 1_000);

        assert_eq!(
            ids(&caches),
            ["stub", "npm", "folder:ghost-old", "folder:ghost-new"],
            "largest first; the installed item's, the shared and Housekeeper's own folders are not caches nothing uses"
        );
        let [stub, npm, old, new] = &caches.entries[..] else {
            panic!("four caches")
        };
        assert_eq!(stub.bytes(), 300);
        assert!(matches!(&stub.clean, Clean::Tool { tool, argv } if tool == "stub" && argv == &["stub", "clean"]));
        assert_eq!(stub.keeps.as_deref(), Some("what is installed"));
        assert_eq!((npm.bytes(), &npm.clean), (200, &Clean::Trash));
        assert!(stub.selected && npm.selected, "a package manager's cache is ticked");
        assert!(old.selected, "nothing in it was written for 200 days");
        assert!(!new.selected, "written just now, so it may be in use");
        assert_eq!(old.kind, CacheKind::Unnamed);
    }

    #[test]
    fn a_folder_is_not_ticked_when_it_was_not_counted_to_the_end() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/big/a"), "1")
            .file(&home(".cache/big/b"), "1")
            .aged(&home(".cache/big/a"), 200)
            .aged(&home(".cache/big/b"), 200)
            .aged(&home(".cache/big"), 200);
        let hk = housekeeper(&fixture, "/usr/bin", vec![dpkg(&[])]);
        let scan = hk.scan(&Selection::All);
        assert!(
            hk.caches(&scan, 10)
                .entries
                .iter()
                .any(|c| c.id == "folder:big" && c.selected)
        );
        let cut = hk.caches(&scan, 1);
        let big = cut.entries.iter().find(|c| c.id == "folder:big").unwrap();
        assert!(!big.selected && !big.complete(), "a newer file may be past the budget");
    }

    #[test]
    fn the_caches_of_an_app_that_was_removed_are_left_to_the_list_of_leftovers() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/gone/blob"), "x")
            .file(&home(".cache/other/blob"), "y");
        let first = housekeeper(&fixture, "/usr/bin", vec![dpkg(&["gone"])]);
        remember(
            &first.host,
            &first.scan(&Selection::All),
            crate::history::unix_now() - 3_600,
        )
        .unwrap();
        let hk = housekeeper(&fixture, "/usr/bin", vec![dpkg(&[])]);
        let caches = hk.caches(&hk.scan(&Selection::All), 1_000);
        assert_eq!(ids(&caches), ["folder:other"]);
    }

    #[test]
    fn cleaning_empties_the_tools_cache_through_the_helper_and_trashes_the_others_as_one_recorded_change() {
        let fixture = Fixture::new();
        fixture
            .file("/var/cache/stub/archives/a.pkg", "x".repeat(300))
            .file(&home(".npm/_cacache/content"), "x".repeat(200))
            .file(&home(".cache/ghost/blob"), "x".repeat(100));
        let done = HelperReply::Done {
            command: vec!["stub".into(), "clean".into()],
            stdout: String::new(),
            stderr: String::new(),
        };
        let (hk, helper) = housekeeper_removing(&fixture, vec![dpkg(&[]), npm()], FakeRunner::new(), done);
        let caches = hk.caches(&hk.scan(&Selection::All), 1_000);

        let recorded = hk.clean_caches(&caches.entries, &Cancel::default(), &|_| {});

        let kinds: Vec<(&str, ChangeOutcome)> = recorded
            .iter()
            .map(|r| (r.entry.item.as_str(), r.entry.outcome))
            .collect();
        assert_eq!(
            kinds,
            [
                ("caches:stub", ChangeOutcome::Done),
                ("caches:folders", ChangeOutcome::Done)
            ]
        );
        assert_eq!(
            helper
                .asked
                .lock()
                .unwrap()
                .iter()
                .map(|r| r.operation.clone())
                .collect::<Vec<_>>(),
            [HelperOperation::CleanPackageCache { tool: "stub".into() }]
        );
        assert!(
            matches!(&recorded[0].entry.steps[0].step.action, Action::CleanPackageCache { tool, .. } if tool == "stub")
        );
        let host = fixture.host(FakeRunner::new());
        assert!(
            host.exists(home(".local/share/Trash/files/_cacache/content")),
            "a cache inside ~/.npm"
        );
        assert!(host.exists(home(".local/share/Trash/files/ghost/blob")));
        assert!(!host.exists(home(".cache/ghost")) && !host.exists(home(".npm/_cacache")));
        assert!(host.exists(home(".npm")), "only its cache went");
        assert_eq!(history(&host).unwrap().len(), 2);
    }

    #[test]
    fn a_folder_stays_when_an_installed_item_is_named_after_it_by_the_time_it_would_go() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/ghost/blob"), "x")
            .file(&home(".cache/other/blob"), "y");
        let before = housekeeper(&fixture, "/usr/bin", vec![dpkg(&[])]);
        let caches = before.caches(&before.scan(&Selection::All), 1_000);
        assert_eq!(ids(&caches), ["folder:ghost", "folder:other"]);

        // The user installs `ghost` after the list was made.
        let after = housekeeper(&fixture, "/usr/bin", vec![dpkg(&["ghost"])]);
        let recorded = after.clean_caches(&caches.entries, &Cancel::default(), &|_| {});

        let steps = &recorded[0].entry.steps;
        let outcome = |name: &str| {
            steps
                .iter()
                .find(|record| matches!(&record.step.action, Action::Trash { path } if path.ends_with(name)))
                .map(|record| record.outcome.clone())
        };
        assert!(
            matches!(outcome("ghost"), Some(StepOutcome::Skipped { .. })),
            "{steps:?}"
        );
        assert_eq!(outcome("other"), Some(StepOutcome::Done));
        let host = fixture.host(FakeRunner::new());
        assert!(
            host.exists(home(".cache/ghost/blob")),
            "the installed item's folder stays"
        );
        assert!(!host.exists(home(".cache/other")));
    }
}
