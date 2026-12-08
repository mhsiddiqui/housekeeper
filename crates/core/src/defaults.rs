//! Which app opens each kind of file and link (plan 10.5, decision D71): the platform says, per type, the app that
//! opens it now and how that came about, and the others that could; this adds the item each app belongs to. Nothing
//! here changes anything.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::inventory::{Housekeeper, Scan};
use crate::model::Package;
use crate::remove::Step;
use crate::startup::STARTUP_SCHEMA;

/// The types listed unless the user asks for every one: links, and the files people open most.
pub const COMMON_TYPES: &[&str] = &[
    "x-scheme-handler/http",
    "x-scheme-handler/https",
    "text/html",
    "x-scheme-handler/mailto",
    "text/plain",
    "application/pdf",
    "image/png",
    "image/jpeg",
    "image/svg+xml",
    "video/mp4",
    "video/x-matroska",
    "audio/mpeg",
    "audio/flac",
    "application/zip",
    "inode/directory",
    "text/markdown",
];

/// How the app that opens a type came to be the one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "kebab-case")]
pub enum DefaultHow {
    /// A file names it: the user's own (`~/.config/mimeapps.list`, `user`) or the system's, such as a desktop's
    /// defaults.
    Chosen { file: PathBuf, user: bool },
    /// Nobody chose: the first of the apps that say they open it.
    First,
}

/// What choosing an app for a type takes, as the platform plans it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultPlan {
    /// Each run as the user, each that changes a file keeping a copy of it first.
    pub steps: Vec<Step>,
    /// What to know before: the app does not say it opens the type.
    pub cautions: Vec<String>,
}

/// One type and its apps, as the platform reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawDefault {
    /// `text/html`, `x-scheme-handler/https`.
    pub mime: String,
    /// The app (a desktop entry ID, `firefox.desktop`) that opens it; `None` when no installed app does.
    pub app: Option<String>,
    pub how: Option<DefaultHow>,
    /// The other installed apps that say they open it, in order.
    pub others: Vec<String>,
}

/// An app that opens a type, and the item it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultApp {
    /// The desktop entry ID.
    pub id: String,
    /// Its name in the menu, when the scan knows it.
    pub name: Option<String>,
    /// `source:id` of the item whose menu entry it is, when the scan knows one.
    pub item: Option<String>,
    /// The item's name for people.
    pub item_name: Option<String>,
}

/// One type with the app that opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultEntry {
    pub mime: String,
    pub app: Option<DefaultApp>,
    pub how: Option<DefaultHow>,
    pub others: Vec<DefaultApp>,
    /// One of [`COMMON_TYPES`].
    pub common: bool,
}

/// Which app opens what.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defaults {
    pub schema: u32,
    /// Every type an app is listed for, by type.
    pub entries: Vec<DefaultEntry>,
}

/// Choosing the app that opens one type, planned for review (D72).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultReview {
    pub mime: String,
    /// The desktop entry ID of the app to choose.
    pub app: String,
    /// The app's name in the menu, when the scan knows it.
    pub app_name: Option<String>,
    /// The app that opens the type now.
    pub now: Option<DefaultApp>,
    /// Each run as the user, each that changes a file keeping a copy of it first.
    pub steps: Vec<Step>,
    pub blockers: Vec<String>,
    pub cautions: Vec<String>,
}

impl DefaultReview {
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
    /// How `app` (a desktop entry ID, `firefox.desktop`) would become the app that opens `mime`. A change the platform
    /// cannot make, or one that changes nothing, is a blocker of the plan.
    pub fn plan_default(&self, scan: &Scan, mime: &str, app: &str) -> DefaultReview {
        let defaults = self.defaults(scan);
        let now = defaults
            .entries
            .iter()
            .find(|entry| entry.mime == mime)
            .and_then(|entry| entry.app.clone());
        let name = scan
            .packages
            .iter()
            .flat_map(|package| &package.launchers)
            .find(|launcher| launcher.id == app)
            .map(|launcher| launcher.name.clone());
        let mut review = DefaultReview {
            mime: mime.to_string(),
            app: app.to_string(),
            app_name: name,
            now,
            steps: Vec::new(),
            blockers: Vec::new(),
            cautions: Vec::new(),
        };
        if review.now.as_ref().is_some_and(|now| now.id == app) {
            review.blockers.push(format!("{app} opens {mime} already"));
            return review;
        }
        match self.platform.default_plan(&self.host, mime, app) {
            Ok(plan) => {
                review.steps = plan.steps;
                review.cautions = plan.cautions;
            }
            Err(reason) => review.blockers.push(reason),
        }
        review
    }

    /// Whether `reviewed` still holds (D37): planning it again, from a fresh scan, gives the same plan. `Err` says what
    /// changed.
    pub fn default_still_as_reviewed(&self, reviewed: &DefaultReview) -> Result<(), String> {
        let scan = self.read(&crate::inventory::Selection::All, true, |_, _| {});
        if self.plan_default(&scan, &reviewed.mime, &reviewed.app) != *reviewed {
            return Err("planning it again gives a different plan (its files changed)".into());
        }
        Ok(())
    }

    /// Every type the platform lists an app for, with each app's item from `scan`. The ones the user did not choose an
    /// app for and that are not [`COMMON_TYPES`] are left to the front end to show or not (`all`).
    pub fn defaults(&self, scan: &Scan) -> Defaults {
        let app = |id: &str| -> DefaultApp {
            let owner = scan
                .packages
                .iter()
                .find(|package| package.launchers.iter().any(|launcher| launcher.id == id));
            let name = owner
                .and_then(|package| package.launchers.iter().find(|launcher| launcher.id == id))
                .map(|launcher| launcher.name.clone());
            DefaultApp {
                id: id.to_string(),
                name,
                item: owner.map(Package::key),
                item_name: owner.map(|package| package.display_name().to_string()),
            }
        };
        let mut entries: Vec<DefaultEntry> = self
            .platform
            .default_apps(&self.host)
            .into_iter()
            .map(|raw| DefaultEntry {
                common: COMMON_TYPES.contains(&raw.mime.as_str()),
                app: raw.app.as_deref().map(app),
                how: raw.how,
                others: raw.others.iter().map(|id| app(id)).collect(),
                mime: raw.mime,
            })
            .collect();
        entries.sort_by(|a, b| a.mime.cmp(&b.mime));
        Defaults {
            schema: STARTUP_SCHEMA,
            entries,
        }
    }
}

impl DefaultEntry {
    /// Whether a short list shows it: the user chose its app, or it is one of [`COMMON_TYPES`].
    pub fn listed_by_default(&self) -> bool {
        self.common || matches!(self.how, Some(DefaultHow::Chosen { user: true, .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Selection;
    use crate::model::Launcher;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::Fixture;

    fn launcher(id: &str, name: &str) -> Launcher {
        Launcher {
            id: id.into(),
            name: name.into(),
            icon: None,
            path: PathBuf::new(),
            shadows: Vec::new(),
            program: None,
            hidden: false,
        }
    }

    #[test]
    fn an_app_is_named_as_its_menu_names_it_with_the_item_whose_entry_it_is() {
        let fixture = Fixture::new();
        fixture.file("/usr/share/applications/stub.desktop", "");
        let mut browser = package("dpkg", "stub-browser", None, &[]);
        browser.launchers = vec![launcher("stub.desktop", "Stub Browser")];
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                packages: vec![browser],
                ..Stub::default()
            }],
        );
        let defaults = hk.defaults(&hk.scan(&Selection::All));

        let [html] = &defaults.entries[..] else {
            panic!("one type: {defaults:?}")
        };
        let app = html.app.as_ref().unwrap();
        assert_eq!(
            (app.name.as_deref(), app.item.as_deref(), html.common),
            (Some("Stub Browser"), Some("dpkg:stub-browser"), true)
        );
        assert_eq!(
            html.others[0].name, None,
            "an app no scanned item has a menu entry for is named by its ID"
        );
        assert_eq!(html.others[0].id, "other.desktop");
        assert!(html.listed_by_default(), "text/html is a common type");
    }

    #[test]
    fn choosing_an_app_is_a_plan_that_is_blocked_when_it_already_opens_the_type_and_is_recorded_when_made() {
        use crate::history::{Change, ChangeOutcome};
        use crate::queue::Cancel;

        let fixture = Fixture::new();
        fixture.file("/usr/share/applications/stub.desktop", "");
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "dpkg",
                ..Stub::default()
            }],
        );
        let scan = hk.scan(&Selection::All);

        let already = hk.plan_default(&scan, "text/html", "stub.desktop");
        assert_eq!(already.blockers, ["stub.desktop opens text/html already"]);
        assert!(already.refusal().is_some());

        let review = hk.plan_default(&scan, "text/html", "other.desktop");
        assert!(review.blockers.is_empty());
        assert_eq!(review.now.as_ref().map(|now| now.id.as_str()), Some("stub.desktop"));
        assert_eq!(hk.default_still_as_reviewed(&review), Ok(()));
        let recorded = hk.change_default(&review, &Cancel::default(), &|_| {});
        assert_eq!(recorded.entry.change, Change::Defaults);
        assert_eq!(recorded.entry.item, "defaults:text/html");
        assert_eq!(recorded.entry.title, "Open text/html with other.desktop");
        assert_eq!(recorded.entry.outcome, ChangeOutcome::Done);
        let host = fixture.host(crate::testing::FakeRunner::new());
        assert_eq!(
            host.read_to_string("/home/user/.config/mimeapps.list").unwrap(),
            "text/html=other.desktop;\n"
        );
    }
}
