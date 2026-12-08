//! What starts when the user logs in, and which app opens each kind of file and link (plan 10.5, decision D71): read
//! from the platform's own files, each entry with the item that owns it. Nothing here changes anything.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::inventory::{Housekeeper, Scan};
use crate::model::{Package, SourceId};
use crate::ownership::{Ownership, all_paths, chain};
use crate::remove::Step;
use crate::source::Source;

/// Version of the JSON documents produced from [`Startup`] and [`Defaults`](crate::defaults::Defaults).
pub const STARTUP_SCHEMA: u32 = 1;

/// How a program is started at login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartupKind {
    /// A desktop entry in an autostart folder: the session starts it.
    Autostart,
    /// A service of the user's systemd manager that is enabled.
    UserUnit,
}

/// Whose it is: the user's own file, or one the system (a package, the administrator) put there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    User,
    System,
}

/// One thing that starts at login, as the platform reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawStartup {
    /// Names it for the user and the other commands: `autostart:foo.desktop`, `unit:pipewire.service`.
    pub id: String,
    pub kind: StartupKind,
    /// What it is called: the entry's name, or the unit's description.
    pub name: String,
    /// The command it runs, as written.
    pub command: Option<String>,
    /// The file that decides it (logical, absolute).
    pub file: PathBuf,
    pub from: Origin,
    /// Whether it starts at login.
    pub enabled: bool,
    /// Why it does not, when it does not.
    pub off_because: Option<String>,
}

/// What owns an entry: the item whose package put the file there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupOwner {
    pub source: SourceId,
    /// `source:id` of the package, when it can be told.
    pub key: Option<String>,
    /// The package's name for people, or the source's when there is no package.
    pub name: String,
}

/// One thing that starts at login, and what owns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupEntry {
    #[serde(flatten)]
    pub entry: RawStartup,
    /// `None` when no source accounts for the file: the user made it, or a program did.
    pub owner: Option<StartupOwner>,
}

/// Everything that starts at login.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Startup {
    pub schema: u32,
    /// Entries that start first, then the ones that do not, each by name.
    pub entries: Vec<StartupEntry>,
    /// Problems that may hide an entry or an owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Turning one thing that starts at login on or off, planned for review (D72).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupReview {
    /// The entry as it is now.
    pub entry: RawStartup,
    /// What the change makes it: starting (`true`) or not.
    pub enable: bool,
    /// Each run as the user, each that changes a file keeping a copy of it first.
    pub steps: Vec<Step>,
    pub blockers: Vec<String>,
    pub cautions: Vec<String>,
}

impl StartupReview {
    /// Why it cannot be carried out: the plan is blocked, or has nothing to do.
    pub fn refusal(&self) -> Option<String> {
        if !self.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", self.blockers.join("; ")))
        } else if self.steps.is_empty() {
            Some("there is nothing to change".into())
        } else {
            None
        }
    }
}

impl Housekeeper {
    /// How the entry `id` (as `housekeeper startup` lists it) would be turned on (`enable`) or off. `Err` when nothing
    /// that starts at login has that ID; a change the platform cannot make is a blocker of the plan.
    pub fn plan_startup(&self, id: &str, enable: bool) -> Result<StartupReview, String> {
        let entry = self
            .platform
            .startup_entries(&self.host)
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("nothing that starts at login is called {id} (`housekeeper startup` lists them)"))?;
        let mut review = StartupReview {
            entry,
            enable,
            steps: Vec::new(),
            blockers: Vec::new(),
            cautions: Vec::new(),
        };
        match self.platform.startup_plan(&self.host, &review.entry, enable) {
            Ok(steps) => review.steps = steps,
            Err(reason) => review.blockers.push(reason),
        }
        Ok(review)
    }

    /// Whether `reviewed` still holds (D37): planning it again gives the same plan. `Err` says what changed.
    pub fn startup_still_as_reviewed(&self, reviewed: &StartupReview) -> Result<(), String> {
        let now = self.plan_startup(&reviewed.entry.id, reviewed.enable)?;
        if now != *reviewed {
            return Err("planning it again gives a different plan (its files changed)".into());
        }
        Ok(())
    }

    /// What starts at login on this system, with the item that owns each file, from `scan`'s packages.
    pub fn startup(&self, scan: &Scan) -> Startup {
        let mut startup = Startup {
            schema: STARTUP_SCHEMA,
            ..Startup::default()
        };
        let raw = self.platform.startup_entries(&self.host);
        let paths: Vec<PathBuf> = raw.iter().map(|entry| entry.file.clone()).collect();
        let owners = self.owners_of(scan, &paths, &mut startup.warnings);
        startup.entries = raw
            .into_iter()
            .zip(owners)
            .map(|(entry, owner)| StartupEntry { entry, owner })
            .collect();
        startup.entries.sort_by(|a, b| {
            b.entry
                .enabled
                .cmp(&a.entry.enabled)
                .then_with(|| a.entry.name.to_lowercase().cmp(&b.entry.name.to_lowercase()))
                .then_with(|| a.entry.id.cmp(&b.entry.id))
        });
        startup
    }

    /// The owner of each of `paths`, asked of every source's package database once (the files' symlinks followed), in
    /// the same order. A source that cannot answer is named in `warnings`.
    pub(crate) fn owners_of(
        &self,
        scan: &Scan,
        paths: &[PathBuf],
        warnings: &mut Vec<String>,
    ) -> Vec<Option<StartupOwner>> {
        let chains: Vec<Vec<PathBuf>> = paths.iter().map(|path| chain(&self.host, path)).collect();
        let sources = self.platform.sources();
        let asked: Vec<&dyn Source> = sources.iter().map(|source| source.as_ref()).collect();
        let mut failures = Vec::new();
        let ownership = Ownership::ask(&self.host, sources, &asked, &all_paths(&chains), &mut failures);
        for (info, error) in failures {
            warnings.push(format!("could not ask {} who owns the files: {error}", info.label));
        }
        chains
            .iter()
            .map(|hops| {
                let owner = ownership.owner(hops, &scan.packages)?;
                let package: Option<&Package> = owner.package.as_ref();
                Some(StartupOwner {
                    source: owner.source.id.clone(),
                    key: package.map(Package::key),
                    name: package.map_or_else(|| owner.source.label.to_string(), |p| p.display_name().to_string()),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::inventory::Selection;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::Fixture;

    #[test]
    fn each_entry_has_the_item_whose_package_owns_its_file_and_the_ones_that_do_not_start_come_last() {
        let fixture = Fixture::new();
        fixture
            .file("/etc/xdg/autostart/dropbox.desktop", "")
            .file("/etc/xdg/autostart/off-thing.desktop", "")
            .file("/etc/xdg/autostart/handmade.desktop", "");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![
                    package("dpkg", "dropbox", None, &[]),
                    package("dpkg", "other", None, &[]),
                ],
                files: vec![
                    ("/etc/xdg/autostart/dropbox.desktop", "dropbox"),
                    ("/etc/xdg/autostart/off-thing.desktop", "other"),
                ],
                ..Stub::default()
            }],
        );
        let startup = hk.startup(&hk.scan(&Selection::All));

        let rows: Vec<(&str, bool, Option<&str>)> = startup
            .entries
            .iter()
            .map(|e| {
                (
                    e.entry.id.as_str(),
                    e.entry.enabled,
                    e.owner.as_ref().and_then(|o| o.key.as_deref()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("autostart:dropbox.desktop", true, Some("dpkg:dropbox")),
                ("autostart:handmade.desktop", true, None),
                ("autostart:off-thing.desktop", false, Some("dpkg:other")),
            ]
        );
    }

    #[test]
    fn turning_an_entry_off_is_recorded_with_its_copy_and_can_be_undone() {
        use crate::history::{Change, ChangeOutcome, history};
        use crate::queue::Cancel;

        let fixture = Fixture::new();
        fixture.file("/etc/xdg/autostart/app.desktop", "");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                ..Stub::default()
            }],
        );
        assert!(
            hk.plan_startup("autostart:nothing.desktop", false)
                .unwrap_err()
                .contains("housekeeper startup")
        );
        let review = hk.plan_startup("autostart:app.desktop", false).unwrap();
        assert_eq!(hk.startup_still_as_reviewed(&review), Ok(()));

        let recorded = hk.change_startup(&review, &Cancel::default(), &|_| {});

        assert_eq!(recorded.entry.change, Change::Startup);
        assert_eq!(recorded.entry.item, "autostart:app.desktop");
        assert_eq!(recorded.entry.title, "Do not start app at login");
        assert_eq!(recorded.entry.outcome, ChangeOutcome::Done);
        let host = fixture.host(crate::testing::FakeRunner::new());
        assert_eq!(
            host.read_to_string("/home/user/.config/autostart/app.desktop").unwrap(),
            "hidden\n"
        );
        assert_eq!(history(&host).unwrap().len(), 1);

        let undo = hk.plan_undo(None).unwrap();
        assert_eq!(
            undo.entry.item, "autostart:app.desktop",
            "the latest change that kept a copy"
        );
        assert!(undo.refusal().is_none());
    }
}
