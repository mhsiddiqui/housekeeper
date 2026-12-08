//! Leftovers of apps that are no longer installed (plan 10.2, decision D68): items an earlier scan saw installed
//! (`seen.jsonl`, D42) that the current scan no longer finds, and the per-user folders still named after them, found
//! with the same rules as the leftovers of an item being removed (D36 to D38). Found here; the folders the user chooses
//! go to the Trash after being checked again ([`Housekeeper::remove_leftovers`](crate::Housekeeper)).

use std::collections::HashSet;
use std::path::PathBuf;

use crate::history::{SeenItem, seen};
use crate::host::Host;
use crate::inventory::{Housekeeper, Scan, SourceStatus};
use crate::leftovers::{self, Leftover};
use crate::model::{Launcher, Package, Scope, SourceId};
use crate::storage::measure;

/// An item that is no longer installed, and the folders it left.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemovedItem {
    /// `source:id`, as the scan named it when it was installed.
    pub key: String,
    pub source: SourceId,
    pub name: String,
    pub title: Option<String>,
    /// The last time a scan found it installed, in seconds since the Unix epoch.
    pub last_seen: i64,
    /// Folders named after it that exist now: largest first once measured, by path before.
    pub folders: Vec<Leftover>,
}

impl RemovedItem {
    /// Title if known, otherwise the name.
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// What the folders take; only meaningful once they are measured.
    pub fn bytes(&self) -> u64 {
        self.folders.iter().filter_map(|folder| folder.size_bytes).sum()
    }
}

/// The items that left folders behind.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Removed {
    /// Largest first once measured, else by name.
    pub items: Vec<RemovedItem>,
    /// Problems that may hide an item (the record could not be read).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Housekeeper {
    /// The items `scan` no longer finds that an earlier scan saw, with the folders they left, not measured. An item of
    /// a source `scan` did not read completely is not taken for removed, as the record itself does not (D42). A folder
    /// another installed item may still use is listed with that item named, as a removal does (D36); Housekeeper's own
    /// folders are never a leftover of anything.
    pub fn find_removed(&self, scan: &Scan) -> Removed {
        let mut removed = Removed::default();
        let seen_items = match seen(&self.host) {
            Ok(items) => items,
            Err(error) => {
                removed
                    .warnings
                    .push(format!("could not read the record of installed items: {error}"));
                return removed;
            }
        };
        let read: HashSet<&SourceId> = scan
            .sources
            .iter()
            .filter(|report| matches!(&report.status, SourceStatus::Ok { warnings, .. } if warnings.is_empty()))
            .map(|report| &report.info.id)
            .collect();
        let installed: HashSet<String> = scan.packages.iter().map(Package::key).collect();
        let install_roots = leftovers::install_roots(self.platform.as_ref(), &self.host);
        let own = own_folders(&self.host);

        for item in seen_items {
            if installed.contains(&item.key) || !read.contains(&item.source) {
                continue;
            }
            let mut folders = leftovers::folders(
                self.platform.as_ref(),
                &self.host,
                &as_package(&item),
                &scan.packages,
                &install_roots,
            );
            folders.retain(|folder| !own.contains(&folder.path));
            if folders.is_empty() {
                continue;
            }
            removed.items.push(RemovedItem {
                key: item.key,
                source: item.source,
                name: item.name,
                title: item.title,
                last_seen: item.last_seen,
                folders,
            });
        }
        removed.items.sort_by(|a, b| {
            a.display_name()
                .to_lowercase()
                .cmp(&b.display_name().to_lowercase())
                .then_with(|| a.key.cmp(&b.key))
        });
        removed
    }

    /// Whether `folder`, found as a leftover of the removed item `key`, still is one (D37), from a fresh scan: the item
    /// is still not installed, the folder is still named after it, and no installed item names it now that did not
    /// before. `Err` says what changed.
    pub(crate) fn still_left_behind(&self, key: &str, folder: &Leftover) -> Result<(), String> {
        let scan = self.read(&crate::inventory::Selection::All, true, |_, _| {});
        let now = self.find_removed(&scan);
        let Some(item) = now.items.iter().find(|item| item.key == key) else {
            return Err("the app is installed again, or no longer leaves this folder".into());
        };
        let Some(found) = item.folders.iter().find(|found| found.path == folder.path) else {
            return Err("it is no longer named after the app".into());
        };
        if let Some(user) = found
            .also_used_by
            .iter()
            .find(|user| !folder.also_used_by.contains(user))
        {
            return Err(format!("{user} is installed now and may use it"));
        }
        Ok(())
    }

    /// Measures every folder of `removed` once, counting at most `budget` files and folders in each, and sorts the
    /// folders of each item and the items largest first.
    pub fn measure_removed(&self, removed: &mut Removed, budget: usize) {
        let mut paths: Vec<PathBuf> = removed
            .items
            .iter()
            .flat_map(|item| item.folders.iter().map(|folder| folder.path.clone()))
            .collect();
        paths.sort();
        paths.dedup();
        let sizes = measure(&self.host, &paths, budget);
        for item in &mut removed.items {
            for folder in &mut item.folders {
                let (bytes, complete) = sizes.get(&folder.path).copied().unwrap_or((0, true));
                folder.size_bytes = Some(bytes);
                folder.size_complete = complete;
            }
            item.folders
                .sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
        }
        removed.items.sort_by(|a, b| {
            b.bytes()
                .cmp(&a.bytes())
                .then_with(|| a.display_name().to_lowercase().cmp(&b.display_name().to_lowercase()))
                .then_with(|| a.key.cmp(&b.key))
        });
    }
}

/// The item as leftover discovery knows an installed one: its names, its source and whether it was sandboxed.
fn as_package(item: &SeenItem) -> Package {
    let id = item
        .key
        .strip_prefix(item.source.as_str())
        .and_then(|rest| rest.strip_prefix(':'))
        .unwrap_or(&item.key);
    let mut package = Package::new(item.source.clone(), id, item.name.clone(), Scope::User);
    package.title.clone_from(&item.title);
    package.app_ids.clone_from(&item.app_ids);
    package.launchers = item
        .launchers
        .iter()
        .map(|id| Launcher {
            id: id.clone(),
            name: id.clone(),
            icon: None,
            path: PathBuf::new(),
            shadows: Vec::new(),
            program: None,
            hidden: true,
        })
        .collect();
    package.sandboxed = item.sandboxed;
    package
}

/// The folders Housekeeper keeps its own files in: its history, its record of items seen and its environment are not
/// the leftovers of an app that happens to be called `housekeeper`.
pub(crate) fn own_folders(host: &Host) -> HashSet<PathBuf> {
    [
        host.state_home(),
        host.cache_home(),
        host.dir_from_var("XDG_CONFIG_HOME", ".config"),
        host.data_home(),
    ]
    .into_iter()
    .map(|root| root.join("housekeeper"))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{ChangeOutcome, StepOutcome, history};
    use crate::history::{remember, unix_now};
    use crate::inventory::Selection;
    use crate::queue::Cancel;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::{Fixture, HOME};

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    /// When the items were last seen: an hour ago, so the record has not forgotten them (D42).
    fn then() -> i64 {
        unix_now() - 3_600
    }

    /// A scan with `before` installed, remembered, then one with `after`: what removing the difference leaves.
    fn after_removing(fixture: &Fixture, before: Vec<Stub>, after: Vec<Stub>) -> (Housekeeper, Scan) {
        let first = housekeeper(fixture, "/usr/bin", before);
        remember(&first.host, &first.scan(&Selection::All), then()).unwrap();
        let hk = housekeeper(fixture, "/usr/bin", after);
        let scan = hk.scan(&Selection::All);
        (hk, scan)
    }

    fn dpkg(names: &[&str]) -> Vec<Stub> {
        vec![Stub {
            id: "dpkg",
            packages: names.iter().map(|name| package("dpkg", name, None, &[])).collect(),
            ..Stub::default()
        }]
    }

    #[test]
    fn a_removed_app_is_named_with_the_folders_it_left_largest_first() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/gone/settings"), "0123456789")
            .file(&home(".cache/gone/blob"), "x".repeat(100))
            .file(&home(".config/kept/settings"), "still installed")
            .file(&home(".config/unrelated/x"), "belongs to nothing seen");
        let (hk, scan) = after_removing(&fixture, dpkg(&["gone", "kept"]), dpkg(&["kept"]));

        let mut removed = hk.find_removed(&scan);
        assert_eq!(removed.items.len(), 1, "only the app that is gone");
        assert!(removed.items[0].folders.iter().all(|f| f.size_bytes.is_none()));
        hk.measure_removed(&mut removed, 1_000);

        let item = &removed.items[0];
        assert_eq!((item.key.as_str(), item.display_name()), ("dpkg:gone", "gone"));
        let folders: Vec<(String, Option<u64>, bool)> = item
            .folders
            .iter()
            .map(|f| (f.path.display().to_string(), f.size_bytes, f.preselected()))
            .collect();
        assert_eq!(
            folders,
            [
                (home(".cache/gone"), Some(100), true),
                (home(".config/gone"), Some(10), false),
            ],
            "a cache nothing uses is preselected; settings are the user's"
        );
        assert!((item.last_seen - then()).abs() <= 2, "last seen an hour ago");
    }

    #[test]
    fn an_app_that_left_nothing_is_not_listed_and_a_folder_another_install_may_use_says_so() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".config/shared/settings"), "1")
            .file(&home(".config/quiet/readme"), "")
            .file(&home(".config/quiet2/readme"), "");
        let before = vec![
            Stub {
                id: "dpkg",
                packages: vec![
                    package("dpkg", "shared", None, &[]),
                    package("dpkg", "nothing", None, &[]),
                ],
                ..Stub::default()
            },
            Stub {
                id: "snap",
                packages: vec![package("snap", "shared", None, &[])],
                ..Stub::default()
            },
        ];
        let after = vec![
            Stub {
                id: "dpkg",
                ..Stub::default()
            },
            Stub {
                id: "snap",
                packages: vec![package("snap", "shared", None, &[])],
                ..Stub::default()
            },
        ];
        let (hk, scan) = after_removing(&fixture, before, after);

        let removed = hk.find_removed(&scan);
        let names: Vec<&str> = removed.items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(names, ["dpkg:shared"], "`nothing` left no folder");
        let folder = &removed.items[0].folders[0];
        assert_eq!(
            folder.also_used_by,
            ["snap:shared"],
            "the snap of the same app may still use it"
        );
        assert!(!folder.preselected());
    }

    #[test]
    fn a_source_that_was_not_read_completely_takes_nothing_for_removed() {
        let fixture = Fixture::new();
        fixture.file(&home(".config/gone/settings"), "1");
        let first = housekeeper(&fixture, "/usr/bin", dpkg(&["gone"]));
        remember(&first.host, &first.scan(&Selection::All), then()).unwrap();
        let broken = vec![Stub {
            id: "dpkg",
            broken: true,
            ..Stub::default()
        }];
        let hk = housekeeper(&fixture, "/usr/bin", broken);
        let scan = hk.scan(&Selection::All);
        assert!(
            hk.find_removed(&scan).items.is_empty(),
            "the failed source may still have it"
        );
    }

    #[test]
    fn housekeepers_own_folders_are_never_a_leftover() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".local/state/housekeeper/history.jsonl"), "{}")
            .file(&home(".cache/housekeeper/scan.json"), "{}")
            .file(&home(".config/housekeeper/env.sh"), "export A=1");
        let (hk, scan) = after_removing(&fixture, dpkg(&["housekeeper"]), dpkg(&["other"]));
        assert!(hk.find_removed(&scan).items.is_empty());
    }

    fn chosen(removed: &Removed) -> (RemovedItem, Vec<Leftover>) {
        let item = removed.items[0].clone();
        let folders = item.folders.iter().filter(|f| f.preselected()).cloned().collect();
        (item, folders)
    }

    #[test]
    fn the_chosen_folders_go_to_the_trash_and_the_change_is_recorded() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/gone/blob"), "x")
            .file(&home(".config/gone/settings"), "kept: not chosen");
        let (hk, scan) = after_removing(&fixture, dpkg(&["gone"]), dpkg(&[]));
        let removed = hk.find_removed(&scan);
        let (item, folders) = chosen(&removed);
        assert_eq!(folders.len(), 1, "only the cache is preselected");

        let done = hk.remove_leftovers(&item, &folders, &Cancel::default(), &|_| {});

        assert_eq!(done.entry.change, crate::history::Change::Leftovers);
        assert_eq!(
            (done.entry.item.as_str(), done.entry.title.as_str()),
            ("dpkg:gone", "gone")
        );
        assert_eq!(done.entry.outcome, ChangeOutcome::Done);
        let host = fixture.host(crate::testing::FakeRunner::new());
        assert!(host.exists(home(".local/share/Trash/files/gone/blob")));
        assert!(!host.exists(home(".cache/gone")));
        assert!(host.exists(home(".config/gone/settings")), "what was not chosen stays");
        assert_eq!(history(&host).unwrap(), [done.entry]);
    }

    #[test]
    fn a_folder_stays_when_the_app_came_back_or_another_install_uses_it_now() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/gone/blob"), "x")
            .file(&home(".cache/other/blob"), "y");
        let (hk, scan) = after_removing(&fixture, dpkg(&["gone", "other"]), dpkg(&[]));
        let removed = hk.find_removed(&scan);
        let items: Vec<&str> = removed.items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(items, ["dpkg:gone", "dpkg:other"]);
        let gone = removed.items[0].clone();
        let other = removed.items[1].clone();
        let (gone_folders, other_folders) = (gone.folders.clone(), other.folders.clone());

        // Between the review and the removal the app is installed again, and a snap of `other` appears.
        let later = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                Stub {
                    id: "dpkg",
                    packages: vec![package("dpkg", "gone", None, &[])],
                    ..Stub::default()
                },
                Stub {
                    id: "snap",
                    packages: vec![package("snap", "other", None, &[])],
                    ..Stub::default()
                },
            ],
        );
        let back = later.remove_leftovers(&gone, &gone_folders, &Cancel::default(), &|_| {});
        let used = later.remove_leftovers(&other, &other_folders, &Cancel::default(), &|_| {});

        assert_eq!(back.entry.outcome, ChangeOutcome::NotDone);
        assert!(
            matches!(&back.entry.steps[0].outcome, StepOutcome::Skipped { reason } if reason.contains("installed again"))
        );
        assert_eq!(used.entry.outcome, ChangeOutcome::NotDone);
        assert!(
            matches!(&used.entry.steps[0].outcome, StepOutcome::Skipped { reason } if reason.contains("snap:other is installed now"))
        );
        let host = fixture.host(crate::testing::FakeRunner::new());
        assert!(host.exists(home(".cache/gone/blob")) && host.exists(home(".cache/other/blob")));
    }

    #[test]
    fn a_folder_swapped_for_another_since_it_was_found_is_not_moved() {
        let fixture = Fixture::new();
        fixture.file(&home(".cache/gone/blob"), "x");
        let (hk, scan) = after_removing(&fixture, dpkg(&["gone"]), dpkg(&[]));
        let (item, folders) = chosen(&hk.find_removed(&scan));
        // Moved aside and replaced by a new folder of the same name: another device/inode.
        std::fs::rename(
            fixture
                .host(crate::testing::FakeRunner::new())
                .real_path(home(".cache/gone")),
            fixture
                .host(crate::testing::FakeRunner::new())
                .real_path(home(".cache/gone-old")),
        )
        .unwrap();
        fixture.file(&home(".cache/gone/blob"), "new folder");

        let done = hk.remove_leftovers(&item, &folders, &Cancel::default(), &|_| {});

        assert_eq!(done.entry.outcome, ChangeOutcome::NotDone);
        assert!(
            matches!(&done.entry.steps[0].outcome, StepOutcome::Skipped { reason } if reason.contains("not the same folder"))
        );
        assert!(
            fixture
                .host(crate::testing::FakeRunner::new())
                .exists(home(".cache/gone/blob"))
        );
    }
}
