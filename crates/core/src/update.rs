//! Update checks (decision D57): which installed packages each source could update, and to what, asked as the user
//! without changing anything outside Housekeeper's own cache.
//!
//! A check is only ever shown. The last one is kept in the cache (`$XDG_CACHE_HOME/housekeeper/updates.json`) like
//! the last scan (D39); whatever acts on an update checks the live system again (D37).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::history::unix_now;
use crate::hold::Holds;
use crate::host::Host;
use crate::inventory::Housekeeper;
use crate::model::{Availability, Package, SourceId, SourceInfo};
use crate::platform::Platform;
use crate::source::{ScanContext, Source, SourceError};
use crate::update_plan::UpdatePlan;

/// Version of the JSON document produced from an [`UpdateCheck`]. Bumped on incompatible changes.
pub const UPDATES_SCHEMA: u32 = 1;

/// The name of Housekeeper's package in the sources that hold it.
const OWN_NAME: &str = "housekeeper";

/// The `origin` of an update that is Housekeeper itself, offered from its own releases (D76), whichever source installed
/// it: its plan downloads the release's file instead of asking the package manager.
pub const OWN_ORIGIN: &str = "github.com/mhsiddiqui/housekeeper";

/// What a check of Housekeeper's own releases found (D76). It reads only the packages that can hold Housekeeper and asks
/// its releases on GitHub, so it does not wait for any package manager's update check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnCheck {
    /// When it was made, Unix seconds.
    pub checked_at: i64,
    /// Housekeeper was found installed as a package or an AppImage it keeps. `false` for a tarball or `cargo install`:
    /// no release can be compared with it, so none is offered, and "no update" does not mean it is up to date.
    pub found: bool,
    /// The version installed there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// A newer release, with `origin` [`OWN_ORIGIN`], planned like any other update (`source:id` names it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<Update>,
    /// Why it could not be checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// How long fetching repository data for one check may take: the first download of a distribution's metadata can be
/// a hundred megabytes (Fedora's), on a slow line too. It only stops a tool that hangs.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Ability: tell which of the source's installed packages have updates, and how they would be installed.
pub trait Updater: Send + Sync {
    /// The updates for `installed` (the source's packages, as its inventory lists them), from the repository data the
    /// source's tool can fetch or read as the user. Takes no lock and writes nothing outside Housekeeper's cache.
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError>;

    /// How `updates` (some or all of this source's, from a check) would be installed, by the rules of the source's
    /// tool (D58), with what the tool says the update takes when it can tell without root. `installed` is the source's
    /// inventory. Reads only.
    fn plan(&self, host: &Host, installed: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError>;

    /// Whether `housekeeper update --all` takes this source's updates: its tool keeps holds, so the user can keep a
    /// package back (D58, D60). Updates of the others are installed only when named.
    fn in_update_all(&self) -> bool {
        false
    }

    /// Which packages the source's tool holds, and how to hold or release one (D60), for tools that keep holds.
    fn holds(&self) -> Option<&dyn Holds> {
        None
    }

    /// Whether its check uses an update source the user sets for a package ([`crate::update_source`], D61): for apps
    /// from downloaded files, which may say nowhere where their newer releases are.
    fn takes_update_source(&self) -> bool {
        false
    }

    /// What is new in `update` of `package` (one of the source's), from where the source keeps it (D61), as text;
    /// `Ok(None)` when it keeps none. May reach the network the way the tool does (`apt-get changelog`).
    fn notes(&self, _host: &Host, _package: &Package, _update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
        Ok(None)
    }
}

/// What is new in an update, from where its source keeps it (D61).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseNotes {
    /// Where they come from, for people: "`apt-get changelog`", "flathub's catalog data".
    pub from: String,
    /// Plain text: no markup and no control characters; paragraphs apart by a blank line.
    pub text: String,
}

/// What one source's check found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub updates: Vec<Update>,
    /// When the repository data the check compared against was fetched, in seconds since the Unix epoch; `None` when
    /// the tool cannot tell.
    pub data_from: Option<i64>,
    /// Problems that did not stop the check (the data could not be fetched, so older data was used).
    pub warnings: Vec<String>,
}

/// A newer version of an installed package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    pub source: SourceId,
    /// The installed package's `Package::id`.
    pub id: String,
    pub name: String,
    /// The version installed now.
    pub installed: Option<String>,
    /// The version the update brings.
    pub version: String,
    /// Where the new version comes from: repositories, remote, channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// The source says it fixes a security problem.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub security: bool,
}

impl Update {
    /// `package` updated to `version`.
    pub fn of(package: &Package, version: impl Into<String>) -> Self {
        Self {
            source: package.source.clone(),
            id: package.id.clone(),
            name: package.name.clone(),
            installed: package.version.clone(),
            version: version.into(),
            origin: None,
            security: false,
        }
    }

    pub fn origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into()).filter(|origin| !origin.is_empty());
        self
    }

    pub fn security(mut self, security: bool) -> Self {
        self.security = security;
        self
    }
}

/// How one source's check went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum CheckStatus {
    Ok {
        updates: usize,
        /// When the repository data compared against was fetched (seconds since the Unix epoch), if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_from: Option<i64>,
        /// Problems that did not stop the check.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<String>,
    },
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    #[serde(flatten)]
    pub info: SourceInfo,
    pub status: CheckStatus,
    pub elapsed_ms: u64,
}

/// Every available source's answer, at one time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheck {
    pub schema: u32,
    /// When the check was made, in seconds since the Unix epoch.
    pub checked_at: i64,
    /// The sources that can tell, in platform order; unavailable ones are left out.
    pub sources: Vec<CheckReport>,
    /// In source order, then by name.
    pub updates: Vec<Update>,
    /// Problems outside any one source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

fn file(host: &Host) -> PathBuf {
    host.cache_home().join("housekeeper").join("updates.json")
}

/// What the updater of one source can do, for front ends to offer only what it can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdaterInfo {
    pub source: SourceId,
    /// "Update all" takes its updates (`Updater::in_update_all`, D58).
    pub in_update_all: bool,
    /// Its tool keeps holds Housekeeper can change (`Updater::holds`, D60).
    pub holds: bool,
    /// It takes an update source the user sets (`Updater::takes_update_source`, D61).
    pub takes_update_source: bool,
}

impl Housekeeper {
    /// Asks every available source that can tell (`Source::updater`) which of its packages have updates, all at once.
    /// Each reads its packages, then checks them; one that fails or panics is reported, not fatal (D14). The result is
    /// stored as the last check ([`last_update_check`](Self::last_update_check)); a check that cannot be stored is a
    /// warning.
    pub fn check_updates(&self) -> UpdateCheck {
        let mut check = self.check_sources(|_| true);
        if let Err(e) = self.store_check(&check) {
            check
                .warnings
                .push(format!("could not store this check for next time: {e}"));
        }
        check
    }

    /// Checks only Housekeeper's own releases ([`OwnCheck`]): the packages of the sources that can hold Housekeeper
    /// (`Platform::own_sources`) are read, and the release newer than the installed one, if any, is looked up on the
    /// web. No package manager is asked for updates. When a check is stored (the last one), Housekeeper's entry in it
    /// is brought up to date and the rest of it is left as it was; without one nothing is stored, since a check of one
    /// package would say that everything else is up to date.
    pub fn check_own_update(&self) -> OwnCheck {
        let all = self.platform.sources();
        let mut own = OwnCheck {
            checked_at: unix_now(),
            found: false,
            installed: None,
            update: None,
            error: None,
        };
        let holders = self.platform.own_sources();
        for source in all.iter().filter(|source| holders.contains(&source.info().id.as_str())) {
            if !matches!(source.probe(&self.host), Availability::Available { .. }) {
                continue;
            }
            let context = ScanContext::new(all);
            let installed = match source.inventory(&self.host, &context) {
                Ok(installed) => installed,
                Err(error) => {
                    own.error
                        .get_or_insert(format!("could not read {}: {error}", source.info().label));
                    continue;
                }
            };
            for package in installed
                .iter()
                .filter(|package| package.name.eq_ignore_ascii_case(OWN_NAME))
            {
                own.found = true;
                own.installed.clone_from(&package.version);
                match self.platform.own_update(&self.host, package) {
                    Ok(update) => own.update = update,
                    Err(error) => own.error = Some(error.reason()),
                }
            }
        }
        self.store_own(&own);
        own
    }

    /// Puts what `own` found in place of Housekeeper's entry in the stored last check, if there is one. A check that
    /// found nothing out (Housekeeper not installed that way, or a failure) changes nothing.
    fn store_own(&self, own: &OwnCheck) {
        if !own.found || own.error.is_some() {
            return;
        }
        let Some(mut check) = self.last_update_check() else {
            return;
        };
        check
            .updates
            .retain(|update| update.origin.as_deref() != Some(OWN_ORIGIN));
        if let Some(update) = &own.update {
            let at = check
                .updates
                .iter()
                .rposition(|other| other.source == update.source)
                .map_or(check.updates.len(), |last| last + 1);
            check.updates.insert(at, update.clone());
        }
        recount(&mut check);
        let _ = self.store_check(&check);
    }

    /// Checks the available sources `wanted` picks, as [`check_updates`](Self::check_updates) does, without storing
    /// the result.
    pub(crate) fn check_sources(&self, wanted: impl Fn(&SourceInfo) -> bool) -> UpdateCheck {
        let all = self.platform.sources();
        let checkable: Vec<(&dyn Source, &dyn Updater)> = all
            .iter()
            .filter(|source| wanted(&source.info()))
            .filter_map(|source| Some((source.as_ref(), source.updater()?)))
            .collect();
        let results: Vec<Option<(CheckReport, Vec<Update>)>> = thread::scope(|scope| {
            let handles: Vec<_> = checkable
                .iter()
                .map(|(source, updater)| {
                    scope.spawn(move || check_one(*source, *updater, &self.host, all, self.platform.as_ref()))
                })
                .collect();
            handles
                .into_iter()
                .zip(&checkable)
                .map(|(handle, (source, _))| {
                    handle.join().unwrap_or_else(|_| {
                        Some((
                            report(source.info(), failed("internal error while checking"), 0),
                            Vec::new(),
                        ))
                    })
                })
                .collect()
        });
        let mut check = UpdateCheck {
            schema: UPDATES_SCHEMA,
            checked_at: unix_now(),
            sources: Vec::new(),
            updates: Vec::new(),
            warnings: Vec::new(),
        };
        for (report, mut updates) in results.into_iter().flatten() {
            updates.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            check.sources.push(report);
            check.updates.extend(updates);
        }
        check
    }

    pub(crate) fn store_check(&self, check: &UpdateCheck) -> Result<(), SourceError> {
        // Serializing cannot fail: every field is plain data with string keys.
        let bytes = serde_json::to_vec(check).unwrap_or_default();
        self.host.write_atomic(file(&self.host), &bytes)
    }

    /// The last update check, if one was stored and this version can read it. A missing, damaged or differently shaped
    /// file (another `schema`) is no check.
    pub fn last_update_check(&self) -> Option<UpdateCheck> {
        let text = self.host.read_optional(file(&self.host)).ok()??;
        serde_json::from_str::<UpdateCheck>(&text)
            .ok()
            .filter(|check| check.schema == UPDATES_SCHEMA)
    }

    /// Takes `done` (updates just installed) out of the stored last check, so it no longer offers them. Nothing
    /// happens without a stored check; one that cannot be written again stays as it was.
    pub(crate) fn forget_updates(&self, done: &[Update]) {
        self.forget_where(|update| done.iter().any(|d| d.source == update.source && d.id == update.id));
    }

    /// Removes `file`, a file an update downloaded and that is installed now. Only a file in
    /// [`Host::update_downloads`] goes; a failure to remove it is ignored, as the folder is emptied at the next start.
    pub(crate) fn discard_download(&self, file: &Path) {
        let inside = file.starts_with(self.host.update_downloads())
            && file.components().all(|part| !matches!(part, Component::ParentDir));
        if inside {
            let _ = self.host.remove_file(file);
        }
    }

    /// Removes what an earlier run left in [`Host::update_downloads`]: the files of updates that were downloaded and
    /// never installed. Call it once when a front end that keeps downloads between steps starts, never while one is
    /// waiting to be installed.
    pub fn clear_downloads(&self) {
        let dir = self.host.update_downloads();
        for entry in self.host.read_dir(&dir).unwrap_or_default() {
            let _ = self.host.remove_file(&entry.path);
        }
    }

    /// Takes the update of `package` out of the stored last check: a newer file of it was installed.
    pub(crate) fn forget_replaced(&self, package: &Package) {
        self.forget_where(|update| update.source == package.source && update.id == package.id);
    }

    fn forget_where(&self, gone: impl Fn(&Update) -> bool) {
        let Some(mut check) = self.last_update_check() else {
            return;
        };
        let before = check.updates.len();
        check.updates.retain(|update| !gone(update));
        if check.updates.len() == before {
            return;
        }
        recount(&mut check);
        let _ = self.store_check(&check);
    }

    /// What the updater of each source that has one can do, in platform order, whether or not the source is here.
    pub fn updaters(&self) -> Vec<UpdaterInfo> {
        self.platform
            .sources()
            .iter()
            .filter_map(|source| {
                let updater = source.updater()?;
                Some(UpdaterInfo {
                    source: source.info().id,
                    in_update_all: updater.in_update_all(),
                    holds: updater.holds().is_some(),
                    takes_update_source: updater.takes_update_source(),
                })
            })
            .collect()
    }
}

/// Sets each source's update count in `check` to the updates it lists.
fn recount(check: &mut UpdateCheck) {
    for report in &mut check.sources {
        if let CheckStatus::Ok { updates, .. } = &mut report.status {
            *updates = check.updates.iter().filter(|u| u.source == report.info.id).count();
        }
    }
}

/// `source`'s report and the updates its `updater` found, or `None` when the source is not available here. `all` is
/// every source of the platform, which reading its packages may consult.
fn check_one(
    source: &dyn Source,
    updater: &dyn Updater,
    host: &Host,
    all: &[Arc<dyn Source>],
    platform: &dyn Platform,
) -> Option<(CheckReport, Vec<Update>)> {
    let started = Instant::now();
    let info = source.info();
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match catch_unwind(AssertUnwindSafe(|| source.probe(host))) {
        Ok(Availability::Unavailable { .. }) => return None,
        Err(_) => {
            return Some((
                report(info, failed("internal error while probing"), elapsed()),
                Vec::new(),
            ));
        }
        Ok(Availability::Available { .. }) => {}
    }
    let context = ScanContext::new(all);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let installed = source.inventory(host, &context)?;
        let mut checked = updater.check(host, &installed)?;
        // Housekeeper's own release, when the source holds Housekeeper and its tool offers nothing for it (D76).
        let offered: Vec<String> = checked.updates.iter().map(|update| update.id.clone()).collect();
        for package in installed.iter().filter(|package| !offered.contains(&package.id)) {
            match platform.own_update(host, package) {
                Ok(Some(update)) => checked.updates.push(update),
                Ok(None) => {}
                Err(error) => checked.warnings.push(format!(
                    "Housekeeper's own releases could not be checked: {}",
                    error.reason()
                )),
            }
        }
        Ok::<Checked, SourceError>(checked)
    }));
    let (status, updates) = match outcome {
        Err(_) => (failed("internal error while checking"), Vec::new()),
        Ok(Err(error)) => (failed(error.to_string()), Vec::new()),
        Ok(Ok(checked)) => {
            let mut warnings = context.into_warnings();
            warnings.extend(checked.warnings);
            let status = CheckStatus::Ok {
                updates: checked.updates.len(),
                data_from: checked.data_from,
                warnings,
            };
            (status, checked.updates)
        }
    };
    Some((report(info, status, elapsed()), updates))
}

fn report(info: SourceInfo, status: CheckStatus, elapsed_ms: u64) -> CheckReport {
    CheckReport {
        info,
        status,
        elapsed_ms,
    }
}

fn failed(error: impl Into<String>) -> CheckStatus {
    CheckStatus::Failed { error: error.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::{Fixture, HOME};

    fn checked(updates: Vec<Update>) -> Checked {
        Checked {
            updates,
            data_from: Some(1_700_000_000),
            warnings: vec!["used older lists".into()],
        }
    }

    #[test]
    fn every_source_that_can_tell_is_asked_and_one_that_fails_does_not_hide_the_others() {
        let fixture = Fixture::new();
        let zed = package("apt", "zed", None, &[]);
        let curl = package("apt", "curl", None, &[]);
        let sources = vec![
            Stub {
                id: "apt",
                packages: vec![zed.clone(), curl.clone()],
                updates: Some(checked(vec![
                    Update::of(&zed, "2.0"),
                    Update::of(&curl, "8.1").security(true),
                ])),
                ..Stub::default()
            },
            Stub {
                id: "broken",
                updates_fail: true,
                ..Stub::default()
            },
            Stub {
                id: "silent",
                ..Stub::default()
            },
        ];
        let hk = housekeeper(&fixture, "/usr/bin", sources);
        let check = hk.check_updates();

        let ids: Vec<&str> = check.sources.iter().map(|report| report.info.id.as_str()).collect();
        assert_eq!(ids, ["apt", "broken"], "a source with no updater is not asked");
        assert_eq!(
            check.sources[0].status,
            CheckStatus::Ok {
                updates: 2,
                data_from: Some(1_700_000_000),
                warnings: vec!["used older lists".into()],
            }
        );
        assert!(matches!(check.sources[1].status, CheckStatus::Failed { .. }));
        let names: Vec<&str> = check.updates.iter().map(|update| update.name.as_str()).collect();
        assert_eq!(names, ["curl", "zed"]);
        assert!(check.updates[0].security);
        assert!(check.warnings.is_empty());
    }

    #[test]
    fn the_last_check_is_kept_and_a_damaged_or_older_one_is_ignored() {
        let fixture = Fixture::new();
        let app = package("apt", "app", None, &[]);
        let sources = vec![Stub {
            id: "apt",
            packages: vec![app.clone()],
            updates: Some(checked(vec![Update::of(&app, "2.0")])),
            ..Stub::default()
        }];
        let hk = housekeeper(&fixture, "/usr/bin", sources);
        assert_eq!(hk.last_update_check(), None, "nothing stored yet");

        let check = hk.check_updates();
        assert_eq!(hk.last_update_check(), Some(check.clone()));

        let path = format!("{HOME}/.cache/housekeeper/updates.json");
        let mut older = check;
        older.schema = UPDATES_SCHEMA + 1;
        fixture.file(&path, serde_json::to_vec(&older).unwrap());
        assert_eq!(hk.last_update_check(), None);
        fixture.file(&path, "{\"schema\": 1, \"checked_at\": ");
        assert_eq!(hk.last_update_check(), None);
    }
}
