//! Signs that an app was used (plan 10.8, decision D74): the newest write in the app's own per-user folders, and the
//! time the app last opened a document, as the platform's list of recent documents says. Linux keeps no reliable "last
//! launched", so these are only signs: shown as "last sign of use" when there is one, and nothing when there is none.
//! Never a reason to remove anything.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::inventory::Housekeeper;
use crate::leftovers::{self, MEASURE_BUDGET, names};
use crate::model::Package;

/// An app that opened a document, as the platform's list of recent documents records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentApp {
    /// The name the app registered itself with.
    pub name: String,
    /// The command it registered, as written (`'gedit %u'`).
    pub exec: String,
    /// The last time it opened a document, in seconds since the Unix epoch.
    pub last: i64,
    /// How many documents it opened, as recorded.
    pub count: u64,
}

/// Where a sign of use came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignFrom {
    /// Something in the app's own per-user folders was last written then.
    Folders,
    /// The app last opened a document then.
    Documents,
}

impl SignFrom {
    /// For people: "its folders were last written then".
    pub fn text(self) -> &'static str {
        match self {
            Self::Folders => "something in its own folders was written then",
            Self::Documents => "it last opened a document then",
        }
    }
}

/// The latest sign that an app was used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastSign {
    /// Seconds since the Unix epoch.
    pub at: i64,
    pub from: SignFrom,
}

/// One of an item's per-user folders, for [`last_sign`]: when anything in it was last written, as far as it was looked at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FolderWrite {
    pub newest: Option<i64>,
    /// Every file in it was looked at: a file written later may be among those not looked at otherwise.
    pub complete: bool,
    /// Another installed item is named like the folder too: whose it is, is not known.
    pub shared: bool,
}

/// The latest sign that `package` was used, from its folders (`folders`; a shared or only partly looked at folder says
/// nothing) and from `recent`, the apps that opened documents; `None` when there is none.
pub(crate) fn last_sign(package: &Package, folders: &[FolderWrite], recent: &[RecentApp]) -> Option<LastSign> {
    let written = folders
        .iter()
        .filter(|folder| folder.complete && !folder.shared)
        .filter_map(|folder| folder.newest)
        .max()
        .map(|at| LastSign {
            at,
            from: SignFrom::Folders,
        });
    let opened = recent
        .iter()
        .filter(|app| matches(app, package))
        .map(|app| app.last)
        .max()
        .map(|at| LastSign {
            at,
            from: SignFrom::Documents,
        });
    [written, opened].into_iter().flatten().max_by_key(|sign| sign.at)
}

/// Whether `app` is `package`: its command is one of the package's commands or launchers' programs, or is named like the
/// package (its name, an AppStream ID or a launcher's ID). The name an app registers is not used: two different apps
/// can carry the same one (`Document Viewer`), and a sign for the wrong app would say it was used.
fn matches(app: &RecentApp, package: &Package) -> bool {
    let program = app
        .exec
        .trim()
        .trim_matches(['\'', '"'])
        .split_whitespace()
        .next()
        .map(|word| {
            Path::new(word)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(word)
        });
    let Some(program) = program.filter(|program| !program.is_empty()) else {
        return false;
    };
    if package.commands.iter().any(|command| command == program)
        || package.launchers.iter().any(|launcher| {
            launcher
                .program
                .as_deref()
                .and_then(Path::file_name)
                .is_some_and(|name| name == program)
        })
    {
        return true;
    }
    names(package).contains(&program.to_lowercase())
}

impl Housekeeper {
    /// The apps the platform's list of recent documents says opened a document, with the last time.
    pub fn recent_apps(&self) -> Vec<RecentApp> {
        self.platform.recent_apps(&self.host)
    }

    /// The latest sign that the installed item `key` (`source:id`) was used, from a fresh scan; `None` when it is not
    /// installed or there is no sign.
    pub fn last_sign_of(&self, key: &str) -> Option<LastSign> {
        let scan = self.read(&crate::inventory::Selection::All, true, |_, _| {});
        let package = scan.packages.iter().find(|package| package.key() == key)?;
        self.last_sign(package, &scan.packages, &self.recent_apps())
    }

    /// The latest sign that `package` (one of `installed`) was used, from its per-user folders (each looked at up to
    /// [`MEASURE_BUDGET`] files and folders) and `recent` ([`recent_apps`](Self::recent_apps), read once by a caller
    /// that asks about many items).
    pub fn last_sign(&self, package: &Package, installed: &[Package], recent: &[RecentApp]) -> Option<LastSign> {
        let install_roots = leftovers::install_roots(self.platform.as_ref(), &self.host);
        let folders: Vec<FolderWrite> =
            leftovers::folders(self.platform.as_ref(), &self.host, package, installed, &install_roots)
                .into_iter()
                .map(|folder| {
                    let walked = leftovers::walk(&self.host, &folder.path, MEASURE_BUDGET);
                    FolderWrite {
                        newest: walked.newest,
                        complete: walked.complete,
                        shared: !folder.also_used_by.is_empty(),
                    }
                })
                .collect();
        last_sign(package, &folders, recent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Launcher;
    use crate::stub::package;

    fn recent(name: &str, exec: &str, last: i64) -> RecentApp {
        RecentApp {
            name: name.into(),
            exec: exec.into(),
            last,
            count: 1,
        }
    }

    fn folder(newest: i64, complete: bool, shared: bool) -> FolderWrite {
        FolderWrite {
            newest: Some(newest),
            complete,
            shared,
        }
    }

    #[test]
    fn the_latest_of_the_folders_and_the_documents_wins_and_says_where_it_came_from() {
        let editor = package("dpkg", "gedit", None, &["gedit"]);
        let docs = [recent("gedit", "'gedit %u'", 300), recent("gedit", "'gedit %u'", 100)];

        let sign = last_sign(&editor, &[folder(200, true, false)], &docs).unwrap();
        assert_eq!((sign.at, sign.from), (300, SignFrom::Documents));
        let sign = last_sign(&editor, &[folder(400, true, false)], &docs).unwrap();
        assert_eq!((sign.at, sign.from), (400, SignFrom::Folders));
    }

    #[test]
    fn a_folder_that_is_shared_or_not_looked_at_to_the_end_says_nothing() {
        let tool = package("dpkg", "tool", None, &[]);
        assert_eq!(
            last_sign(&tool, &[folder(500, false, false), folder(600, true, true)], &[]),
            None
        );
        assert_eq!(last_sign(&tool, &[], &[]), None, "no sign is no answer, not an old one");
    }

    #[test]
    fn an_app_that_opened_a_document_is_the_item_whose_command_or_name_it_runs_and_no_other() {
        let mut viewer = package("dpkg", "papers", None, &["papers"]);
        viewer.launchers = vec![Launcher {
            id: "org.gnome.Papers.desktop".into(),
            name: "Document Viewer".into(),
            icon: None,
            path: Default::default(),
            shadows: Vec::new(),
            program: Some("/usr/bin/papers".into()),
            hidden: false,
        }];
        let other = package("dpkg", "evince", None, &["evince"]);
        let docs = [
            recent("Document Viewer", "'papers %u'", 10),
            recent("Document Viewer", "'evince %u'", 20),
            recent("gnome-shell", "'gio open %u'", 30),
        ];
        // Both register as "Document Viewer", but each is found by its own command.
        assert_eq!(last_sign(&viewer, &[], &docs).map(|s| s.at), Some(10));
        assert_eq!(last_sign(&other, &[], &docs).map(|s| s.at), Some(20));
        assert_eq!(last_sign(&package("dpkg", "vim", None, &["vim"]), &[], &docs), None);
    }
}
