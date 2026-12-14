//! Changes the page asked for (D51). The page never sends a plan: the backend keeps every review it made, the page
//! names one by its number, and a review is spent once it is carried out. Changes run one at a time, in the order they
//! were asked for, on one worker thread; each is checked against the live system again just before it starts (D37).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};

use housekeeper_core::history::{Change, ChangeOutcome, HistoryEntry, unix_now};
use housekeeper_core::{
    Action, Cache, Caches, Cancel, Clean, DefaultReview, Details, EnvReview, Event, HoldReview, Housekeeper,
    IconReview, Inspection, InstallAfter, Leftovers, LockHolder, OWN_ORIGIN, OrphanSet, Orphans, Removed, RemovedItem,
    StartupReview, UndoReview, UpdateReview,
};
use serde::Serialize;

/// How many reviews are kept; the oldest is forgotten first. A forgotten review has to be made again.
const KEPT_REVIEWS: usize = 32;

/// What the user reviewed, as the backend planned it.
pub enum Reviewed {
    Removal(Box<Details>),
    Install(Box<Inspection>),
    Icon(Box<IconReview>),
    /// Updates as planned; a task carries out one source's plan, so it is queued with that plan alone.
    Update(Box<UpdateReview>),
    Hold(Box<HoldReview>),
    /// A change to the startup files (D63).
    Environment(Box<EnvReview>),
    /// Putting back the files a change of the history changed (D63).
    Undo(Box<UndoReview>),
    /// The folders an app that is no longer installed left, as found (D68); a task takes the ones the user ticked.
    Leftovers(Box<RemovedItem>),
    /// Caches to clean, all of one kind: the system tool's own, or folders in the home folder (D69).
    Caches(Vec<Cache>),
    /// One source's orphaned dependencies and the plan that removes them (D70).
    Orphans(Box<OrphanSet>),
    /// Turning something that starts at login on or off (D72).
    Startup(Box<StartupReview>),
    /// Choosing the app that opens a type (D72).
    Defaults(Box<DefaultReview>),
    /// What the leftovers view listed; not a change, kept so a change can name an item of it by number.
    LeftoversListed(Removed),
    /// What the caches view listed.
    CachesListed(Caches),
    /// What the orphans view listed.
    OrphansListed(Orphans),
}

/// Reviews waiting to be carried out, by number.
#[derive(Default)]
pub struct Reviews {
    last: u64,
    held: VecDeque<(u64, Reviewed)>,
}

impl Reviews {
    /// Keeps `reviewed` and gives its number.
    pub fn keep(&mut self, reviewed: Reviewed) -> u64 {
        self.last += 1;
        if self.held.len() == KEPT_REVIEWS {
            self.held.pop_front();
        }
        self.held.push_back((self.last, reviewed));
        self.last
    }

    /// The review numbered `id`, which stays: a listing a change names an item of.
    pub fn peek(&self, id: u64) -> Option<&Reviewed> {
        self.held
            .iter()
            .find(|(held, _)| *held == id)
            .map(|(_, reviewed)| reviewed)
    }

    /// The review numbered `id`, which is spent by taking it.
    pub fn take(&mut self, id: u64) -> Option<Reviewed> {
        let at = self.held.iter().position(|(held, _)| *held == id)?;
        self.held.remove(at).map(|(_, reviewed)| reviewed)
    }
}

/// Where a change is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum TaskState {
    /// Waiting for the changes asked for before it.
    Queued,
    /// Its plan is being checked against the live system again.
    Checking,
    /// Another program holds the package manager's lock.
    Waiting {
        holder: LockHolder,
    },
    Running,
    /// It ran, or was stopped before it started while waiting for a lock; `entry` says how each step went.
    Finished {
        outcome: ChangeOutcome,
    },
    /// The system changed since the review, so nothing was done.
    Refused {
        reason: String,
    },
    /// Cancelled before it started; nothing was done.
    Cancelled,
}

/// One change the page asked for.
#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: u64,
    pub change: Change,
    /// The item's `source:id`, or the file being installed.
    pub item: String,
    pub title: String,
    /// Seconds since the Unix epoch.
    pub queued_at: i64,
    pub state: TaskState,
    /// As written to the history, once it ran.
    pub entry: Option<HistoryEntry>,
    pub history_error: Option<String>,
    /// Files an update downloads, to install through their own review once it is done (D61).
    pub installs: Vec<InstallAfter>,
    /// The updates an update task carries out (`source:id`) and the removals it allowed, to plan them again.
    pub updates: Vec<String>,
    pub allowed_removals: Vec<String>,
    /// An update task that updates Housekeeper itself: the page installs its file and starts the new version.
    pub own: bool,
}

/// A task's work, for the worker.
pub struct Work {
    id: u64,
    reviewed: Reviewed,
    /// For a removal, the leftover folders and startup-file lines the user ticked.
    leftovers: Leftovers,
    cancel: Cancel,
}

/// Every task since the app started, and the line of work waiting for the worker.
pub struct Changes {
    tasks: Mutex<Vec<(Task, Cancel)>>,
    line: Mutex<Sender<Work>>,
}

impl Changes {
    /// The changes, and the end of the line the worker takes them from.
    pub fn new() -> (Self, Receiver<Work>) {
        let (line, work) = std::sync::mpsc::channel();
        let changes = Self {
            tasks: Mutex::new(Vec::new()),
            line: Mutex::new(line),
        };
        (changes, work)
    }

    fn tasks(&self) -> MutexGuard<'_, Vec<(Task, Cancel)>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every task, oldest first.
    pub fn list(&self) -> Vec<Task> {
        self.tasks().iter().map(|(task, _)| task.clone()).collect()
    }

    /// Queues `reviewed` (with the leftover folders and startup-file lines the user ticked, for a removal) and gives its
    /// task.
    pub fn queue(&self, reviewed: Reviewed, leftovers: Leftovers) -> Result<Task, String> {
        let (change, item, title, installs) = match &reviewed {
            Reviewed::Removal(details) => (
                Change::Remove,
                details.package.key(),
                details.package.display_name().to_string(),
                Vec::new(),
            ),
            Reviewed::Install(inspection) => (
                Change::Install,
                inspection.path.display().to_string(),
                inspection.display_name(),
                Vec::new(),
            ),
            Reviewed::Icon(review) => (Change::Icon, review.item.clone(), review.title.clone(), Vec::new()),
            Reviewed::Update(review) => {
                let [planned] = review.plans.as_slice() else {
                    return Err("an update task carries out one source's plan".into());
                };
                let title = match planned.plan.updates.as_slice() {
                    [one] => one.name.clone(),
                    many => format!("{} ({} updates)", planned.info.label, many.len()),
                };
                (
                    Change::Update,
                    planned.info.id.to_string(),
                    title,
                    planned.plan.installs.clone(),
                )
            }
            Reviewed::Hold(review) => (
                if review.hold { Change::Hold } else { Change::Unhold },
                review.package.key(),
                review.package.display_name().to_string(),
                Vec::new(),
            ),
            Reviewed::Environment(plan) => (Change::Environment, plan.change.item(), plan.change.title(), Vec::new()),
            Reviewed::Undo(undo) => (
                Change::Undo,
                undo.entry.item.clone(),
                undo.entry.title.clone(),
                Vec::new(),
            ),
            Reviewed::Leftovers(item) => (
                Change::Leftovers,
                item.key.clone(),
                item.display_name().to_string(),
                Vec::new(),
            ),
            Reviewed::Caches(caches) => {
                let (item, title) = match caches.as_slice() {
                    [cache] if matches!(cache.clean, Clean::Tool { .. }) => {
                        (format!("caches:{}", cache.id), cache.label.clone())
                    }
                    _ => ("caches:folders".to_string(), "Caches in your home folder".to_string()),
                };
                (Change::Caches, item, title, Vec::new())
            }
            Reviewed::Orphans(set) => (
                Change::Orphans,
                format!("orphans:{}", set.source),
                format!("Orphaned dependencies of {}", set.label),
                Vec::new(),
            ),
            Reviewed::Startup(review) => (
                Change::Startup,
                review.entry.id.clone(),
                format!(
                    "{} {} at login",
                    if review.enable { "Start" } else { "Do not start" },
                    review.entry.name
                ),
                Vec::new(),
            ),
            Reviewed::Defaults(review) => (
                Change::Defaults,
                format!("defaults:{}", review.mime),
                format!(
                    "Open {} with {}",
                    review.mime,
                    review.app_name.as_deref().unwrap_or(&review.app)
                ),
                Vec::new(),
            ),
            Reviewed::LeftoversListed(_) | Reviewed::CachesListed(_) | Reviewed::OrphansListed(_) => {
                return Err("a listing is not a change".into());
            }
        };
        let own = matches!(&reviewed, Reviewed::Update(review)
            if review.plans.iter().flat_map(|planned| &planned.plan.updates).any(|update| update.origin.as_deref() == Some(OWN_ORIGIN)));
        let (updates, allowed_removals) = match &reviewed {
            Reviewed::Update(review) => (
                review
                    .plans
                    .iter()
                    .flat_map(|planned| &planned.plan.updates)
                    .map(|update| format!("{}:{}", update.source, update.id))
                    .collect(),
                review
                    .plans
                    .iter()
                    .flat_map(|planned| planned.plan.allowed_removals.iter().cloned())
                    .collect(),
            ),
            _ => (Vec::new(), Vec::new()),
        };
        let cancel = Cancel::default();
        let task = {
            let mut tasks = self.tasks();
            let task = Task {
                id: tasks.len() as u64 + 1,
                change,
                item,
                title,
                queued_at: unix_now(),
                state: TaskState::Queued,
                entry: None,
                history_error: None,
                installs,
                updates,
                allowed_removals,
                own,
            };
            tasks.push((task.clone(), cancel.clone()));
            task
        };
        let work = Work {
            id: task.id,
            reviewed,
            leftovers,
            cancel,
        };
        self.line
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(work)
            .map_err(|_| "the worker that carries out changes has stopped".to_string())?;
        Ok(task)
    }

    /// Cancels a task that has not started: one waiting its turn is skipped, one waiting for a lock stops waiting.
    /// A running or finished task cannot be: stopping a package manager halfway can break its database (D41).
    pub fn cancel(&self, id: u64) -> Result<Task, String> {
        let mut tasks = self.tasks();
        let (task, cancel) = tasks
            .iter_mut()
            .find(|(task, _)| task.id == id)
            .ok_or_else(|| format!("there is no change numbered {id}"))?;
        match task.state {
            TaskState::Queued => task.state = TaskState::Cancelled,
            TaskState::Checking | TaskState::Waiting { .. } => {}
            _ => {
                return Err(format!(
                    "{} has started or is over, so it cannot be cancelled",
                    task.title
                ));
            }
        }
        cancel.cancel();
        Ok(task.clone())
    }

    /// Changes task `id` with `change` and gives it as it is now.
    fn update(&self, id: u64, change: impl FnOnce(&mut Task)) -> Option<Task> {
        let mut tasks = self.tasks();
        let (task, _) = tasks.iter_mut().find(|(task, _)| task.id == id)?;
        change(task);
        Some(task.clone())
    }

    /// The source and the `index`th download of task `id`, an update that is done (D61), to review its install.
    pub fn downloaded(&self, id: u64, index: usize) -> Result<(String, InstallAfter), String> {
        let tasks = self.tasks();
        let (task, _) = tasks
            .iter()
            .find(|(task, _)| task.id == id)
            .ok_or_else(|| format!("there is no change numbered {id}"))?;
        let done = TaskState::Finished {
            outcome: ChangeOutcome::Done,
        };
        if task.change != Change::Update || task.state != done {
            return Err(format!("{} is not a finished update", task.title));
        }
        let after = task
            .installs
            .get(index)
            .ok_or_else(|| format!("{} downloaded no file {index}", task.title))?;
        Ok((task.item.clone(), after.clone()))
    }
}

impl Changes {
    /// Where a finished install of task `id` put an AppImage: the target of its step that moved a file whose name ends
    /// in `.AppImage`. `None` for any other install. Err when `id` is no install that was done.
    pub fn installed_appimage(&self, id: u64) -> Result<Option<PathBuf>, String> {
        let tasks = self.tasks();
        let (task, _) = tasks
            .iter()
            .find(|(task, _)| task.id == id)
            .ok_or_else(|| format!("there is no change numbered {id}"))?;
        let done = TaskState::Finished {
            outcome: ChangeOutcome::Done,
        };
        if task.change != Change::Install || task.state != done {
            return Err(format!("{} is not an install that was done", task.title));
        }
        Ok(task
            .entry
            .iter()
            .flat_map(|entry| &entry.steps)
            .find_map(|record| match &record.step.action {
                Action::Move { to, .. } if to.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("appimage")) => {
                    Some(to.clone())
                }
                _ => None,
            }))
    }
}

/// Carries out the work on the line, one task at a time, until the line closes. `told` hears every task's new state.
pub fn work(housekeeper: &Housekeeper, changes: &Changes, line: Receiver<Work>, told: impl Fn(&Task) + Sync) {
    let tell = |id: u64, change: &dyn Fn(&mut Task)| {
        if let Some(task) = changes.update(id, change) {
            told(&task);
        }
    };
    for work in line {
        if work.cancel.is_cancelled() {
            tell(work.id, &|task| task.state = TaskState::Cancelled);
            continue;
        }
        tell(work.id, &|task| task.state = TaskState::Checking);
        let checked = match &work.reviewed {
            Reviewed::Removal(details) => housekeeper.still_as_reviewed(details),
            Reviewed::Install(inspection) => housekeeper.still_as_inspected(inspection),
            Reviewed::Icon(review) => housekeeper.icon_still_as_reviewed(review),
            Reviewed::Update(review) => housekeeper.updates_still_as_reviewed(review),
            Reviewed::Hold(review) => housekeeper.hold_still_as_reviewed(review),
            Reviewed::Environment(plan) => housekeeper.environment_still_as_reviewed(plan),
            Reviewed::Undo(undo) => housekeeper.undo_still_as_reviewed(undo),
            // Each folder is checked again, from a fresh scan, just before it goes (D37).
            Reviewed::Leftovers(_) | Reviewed::Caches(_) => Ok(()),
            Reviewed::Orphans(set) => housekeeper.orphans_still_as_reviewed(set),
            Reviewed::Startup(review) => housekeeper.startup_still_as_reviewed(review),
            Reviewed::Defaults(review) => housekeeper.default_still_as_reviewed(review),
            Reviewed::LeftoversListed(_) | Reviewed::CachesListed(_) | Reviewed::OrphansListed(_) => {
                Err("a listing is not a change".into())
            }
        };
        if let Err(reason) = checked {
            tell(work.id, &|task| {
                task.state = TaskState::Refused { reason: reason.clone() };
            });
            continue;
        }
        let events = |event: Event| match event {
            Event::Waiting { holder, .. } => tell(work.id, &|task| {
                task.state = TaskState::Waiting { holder: holder.clone() };
            }),
            Event::Started { .. } => tell(work.id, &|task| task.state = TaskState::Running),
            Event::Finished { .. } | Event::Cancelled { .. } => {}
        };
        let recorded = match &work.reviewed {
            Reviewed::Removal(details) => housekeeper.remove(
                details,
                &work.leftovers.folders,
                &work.leftovers.shell_lines,
                &work.cancel,
                &events,
            ),
            Reviewed::Install(inspection) => housekeeper.install(inspection, &work.cancel, &events),
            Reviewed::Icon(review) => housekeeper.change_icon(review, &work.cancel, &events),
            Reviewed::Update(review) => match review.plans.first() {
                Some(planned) => housekeeper.update(planned, &work.cancel, &events),
                None => {
                    tell(work.id, &|task| {
                        task.state = TaskState::Refused {
                            reason: "there was no plan to carry out".into(),
                        };
                    });
                    continue;
                }
            },
            Reviewed::Hold(review) => housekeeper.hold(review, &work.cancel, &events),
            Reviewed::Environment(plan) => housekeeper.change_environment(plan, &work.cancel, &events),
            Reviewed::Undo(undo) => housekeeper.undo(undo, &work.cancel, &events),
            Reviewed::Leftovers(item) => {
                housekeeper.remove_leftovers(item, &work.leftovers.folders, &work.cancel, &events)
            }
            Reviewed::Caches(caches) => match housekeeper
                .clean_caches(caches, &work.cancel, &events)
                .into_iter()
                .next()
            {
                Some(recorded) => recorded,
                None => {
                    tell(work.id, &|task| {
                        task.state = TaskState::Refused {
                            reason: "there was nothing to clean".into(),
                        };
                    });
                    continue;
                }
            },
            Reviewed::Orphans(set) => housekeeper.remove_orphans(set, &work.cancel, &events),
            Reviewed::Startup(review) => housekeeper.change_startup(review, &work.cancel, &events),
            Reviewed::Defaults(review) => housekeeper.change_default(review, &work.cancel, &events),
            Reviewed::LeftoversListed(_) | Reviewed::CachesListed(_) | Reviewed::OrphansListed(_) => continue,
        };
        tell(work.id, &|task| {
            task.state = TaskState::Finished {
                outcome: recorded.entry.outcome,
            };
            task.entry = Some(recorded.entry.clone());
            task.history_error = recorded.history_error.clone();
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::{Fit, FormatInfo};

    use super::*;

    fn file(name: &str) -> Reviewed {
        Reviewed::Install(Box::new(Inspection {
            path: PathBuf::from(format!("/home/user/Downloads/{name}")),
            sha256: "0".repeat(64),
            format: FormatInfo {
                id: "deb".into(),
                title: "Debian package".into(),
            },
            evidence: String::new(),
            source: None,
            package: None,
            fit: Fit::Fits,
            install: None,
            warnings: Vec::new(),
            replacing: None,
        }))
    }

    #[test]
    fn a_review_is_carried_out_once_and_old_ones_are_forgotten() {
        let mut reviews = Reviews::default();
        let first = reviews.keep(file("first.deb"));
        assert!(reviews.take(first).is_some());
        assert!(reviews.take(first).is_none(), "a review is spent by carrying it out");

        let oldest = reviews.keep(file("oldest.deb"));
        for at in 0..KEPT_REVIEWS {
            reviews.keep(file(&format!("{at}.deb")));
        }
        assert!(reviews.take(oldest).is_none(), "the oldest review is forgotten first");
        assert!(reviews.take(oldest + KEPT_REVIEWS as u64).is_some());
    }

    #[test]
    fn a_listing_stays_for_every_change_that_names_an_item_of_it_and_is_not_a_change_itself() {
        let mut reviews = Reviews::default();
        let listed = reviews.keep(Reviewed::LeftoversListed(Removed::default()));
        assert!(reviews.peek(listed).is_some());
        assert!(
            reviews.peek(listed).is_some(),
            "naming an item does not spend the listing"
        );

        let (changes, _line) = Changes::new();
        let queued = changes.queue(Reviewed::LeftoversListed(Removed::default()), Leftovers::default());
        assert!(queued.is_err(), "a listing is not queued");
        assert!(changes.list().is_empty());
    }

    #[test]
    fn only_a_change_that_has_not_started_can_be_cancelled() {
        let (changes, _line) = Changes::new();
        let waiting = changes.queue(file("waiting.deb"), Leftovers::default()).unwrap();
        let over = changes.queue(file("over.deb"), Leftovers::default()).unwrap();
        changes.update(over.id, |task| {
            task.state = TaskState::Finished {
                outcome: ChangeOutcome::Done,
            }
        });

        assert_eq!(changes.cancel(waiting.id).unwrap().state, TaskState::Cancelled);
        assert!(changes.cancel(over.id).is_err());
        assert!(changes.cancel(99).is_err());
        assert_eq!(changes.list().len(), 2);
    }

    #[test]
    fn a_download_is_installed_only_after_its_update_is_done() {
        let (changes, _line) = Changes::new();
        let task = changes.queue(file("app.deb"), Leftovers::default()).unwrap();
        changes.update(task.id, |task| {
            task.change = Change::Update;
            task.item = "appimage".into();
            task.installs = vec![InstallAfter {
                file: PathBuf::from("/home/user/Downloads/App-2.AppImage"),
                replacing: "/home/user/Applications/App-1.AppImage".into(),
            }];
        });
        assert!(
            changes.downloaded(task.id, 0).is_err(),
            "the download is not there before the update is done"
        );
        changes.update(task.id, |task| {
            task.state = TaskState::Finished {
                outcome: ChangeOutcome::Done,
            }
        });
        let (source, after) = changes.downloaded(task.id, 0).unwrap();
        assert_eq!(source, "appimage");
        assert_eq!(after.file, PathBuf::from("/home/user/Downloads/App-2.AppImage"));
        assert!(changes.downloaded(task.id, 1).is_err());
    }

    #[test]
    fn the_appimage_an_install_put_in_place_is_read_from_its_record() {
        use housekeeper_core::history::{StepOutcome, StepRecord};
        use housekeeper_core::{Actor, Step};
        let (changes, _line) = Changes::new();
        let task = changes.queue(file("app.deb"), Leftovers::default()).unwrap();
        let record = |step| StepRecord {
            step,
            outcome: StepOutcome::Done,
            would_remove: Vec::new(),
            backup: None,
        };
        changes.update(task.id, |task| {
            task.entry = Some(HistoryEntry {
                at: 1,
                change: Change::Install,
                item: "appimage:app".into(),
                title: "App".into(),
                file: None,
                versions: Vec::new(),
                undoes: None,
                steps: vec![
                    record(Step::move_file(
                        Actor::User,
                        "/cache/App-2.AppImage",
                        "/home/u/Applications/App-2.AppImage",
                    )),
                    record(Step::write_file(
                        Actor::User,
                        "/home/u/.local/share/applications/app.desktop",
                        "",
                    )),
                ],
                outcome: ChangeOutcome::Done,
            });
        });
        assert!(changes.installed_appimage(task.id).is_err(), "not before it was done");
        changes.update(task.id, |task| {
            task.state = TaskState::Finished {
                outcome: ChangeOutcome::Done,
            }
        });
        assert_eq!(
            changes.installed_appimage(task.id).unwrap(),
            Some(PathBuf::from("/home/u/Applications/App-2.AppImage"))
        );
    }
}
