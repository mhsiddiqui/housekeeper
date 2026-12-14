//! Carrying out a reviewed change (decisions D37, D41, D44, D47, D56, D59, D63): a removal (plan 4.5), an install from
//! a file (5.5), a new icon for an app's menu entry, one source's updates (7.4), a change to the environment (8.3) or
//! undoing one. The plan's steps run in order as one job of the operation queue, as the user or through the root
//! helper; a removal then moves the leftovers the user chose to the Trash; one history entry records how it went.

use std::io;
use std::path::{Path, PathBuf};

use crate::command::Cmd;
use crate::defaults::DefaultReview;
use crate::environment::EnvReview;
use crate::helper::{HELPER_PROTOCOL, HelperOperation, HelperReply, HelperRequest, STEP_TIMEOUT};
use crate::history::{
    Backup, Change, ChangeOutcome, HistoryEntry, StepOutcome, StepRecord, backups_folder, record, unix_now,
};
use crate::hold::HoldReview;
use crate::host::sha256_of;
use crate::icon::{IconChoice, IconReview};
use crate::inspect::Inspection;
use crate::inventory::Housekeeper;
use crate::leftovers::{Leftover, ShellLine};
use crate::queue::{Cancel, Event, Job, Outcome, Queue};
use crate::remove::{Action, Actor, DigestAlgorithm, FileDigest, RemovalPlan, Step};
use crate::removed::RemovedItem;
use crate::show::{Details, Lookup};
use crate::source::SourceError;
use crate::startup::StartupReview;
use crate::trash::{TrashError, trash};
use crate::undo::UndoReview;
use crate::update::Update;
use crate::update_plan::{SourcePlan, UpdatePlan, VersionChange};

/// Why a system without a root helper cannot carry out steps that need root.
const NO_HELPER: &str = "this system has no way to reach Housekeeper's root helper";

/// What came of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// As written to the history.
    pub entry: HistoryEntry,
    /// Why the entry could not be written to the history, if it could not.
    pub history_error: Option<String>,
}

impl Housekeeper {
    /// Whether `reviewed` still describes the system (D37): the item is still installed in the same version, still not
    /// protected, and planning its removal again (simulation included) gives the same plan. `Err` says what changed.
    pub fn still_as_reviewed(&self, reviewed: &Details) -> Result<(), String> {
        let Lookup::Found(now) = self.show(&reviewed.package.key()) else {
            return Err("it is no longer installed".into());
        };
        if now.package.version != reviewed.package.version {
            return Err(format!(
                "its version changed from {} to {}",
                reviewed.package.version.as_deref().unwrap_or("unknown"),
                now.package.version.as_deref().unwrap_or("unknown")
            ));
        }
        if let Some(reason) = &now.package.protected {
            return Err(format!("it is protected now: {reason}"));
        }
        if now.removal != reviewed.removal {
            return Err("planning its removal again gives a different plan (what it would take changed)".into());
        }
        Ok(())
    }

    /// Whether `reviewed` still describes the file and the system (D37, D47): the file has the same contents (its
    /// checksum), still fits, and planning its install again (simulation included) gives the same plan. `Err` says
    /// what changed.
    pub fn still_as_inspected(&self, reviewed: &Inspection) -> Result<(), String> {
        let now = match self.inspect_with(&reviewed.path, reviewed.replacing.as_ref()) {
            Ok(Some(now)) => now,
            Ok(None) => return Err("it is no longer a file Housekeeper knows".into()),
            Err(e) => return Err(e.to_string()),
        };
        if now.sha256 != reviewed.sha256 {
            return Err("the file changed (its SHA-256 checksum is not the same)".into());
        }
        if now.fit != reviewed.fit {
            return Err("whether it fits this system changed".into());
        }
        if now.install != reviewed.install {
            return Err("planning its install again gives a different plan (what it would take changed)".into());
        }
        Ok(())
    }

    /// Whether `reviewed` still describes the app and its menu entry (D37): planning the icon change again, from a
    /// fresh scan, gives the same plan, so the entry, the image (whose checksum names its copy) and what is in the way
    /// are as they were. `Err` says what changed.
    pub fn icon_still_as_reviewed(&self, reviewed: &IconReview) -> Result<(), String> {
        let now = self.plan_icon(&reviewed.item, &reviewed.launcher.id, reviewed.choice.clone())?;
        if now.plan != reviewed.plan {
            return Err(
                "planning the icon change again gives a different plan (the menu entry or the image changed)".into(),
            );
        }
        Ok(())
    }

    /// Carries out `reviewed`'s removal plan, then moves `leftovers` (the folders the user chose) to the Trash and takes
    /// `lines` (the startup-file lines the user chose, D66) out, each file copied first, and records the outcome in
    /// the history. Steps run in order and stop at the first that fails; leftovers and lines go only when every step
    /// was done, and a line only while it still reads as it was found. The change waits in the operation queue while
    /// its backend's lock is held; `cancel` stops it before it starts. A blocked or empty plan is not carried out.
    pub fn remove(
        &self,
        reviewed: &Details,
        leftovers: &[Leftover],
        lines: &[ShellLine],
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let plan = reviewed.removal.clone().unwrap_or_else(RemovalPlan::unknown);
        let package = &reviewed.package;
        let refusal = if !plan.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", plan.blockers.join("; ")))
        } else if plan.steps.is_empty() {
            Some("nothing records how it is removed".to_string())
        } else {
            None
        };
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(&plan.steps).unwrap_or(package.source.as_str()).to_string(),
            steps: &plan.steps,
            sha256: None,
            reviewed: None,
            leftovers,
            lines,
            recheck: Recheck::Nothing,
        };
        let entry = HistoryEntry {
            at: 0,
            change: Change::Remove,
            item: package.key(),
            title: package.display_name().to_string(),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(entry, job, refusal, cancel, events)
    }

    /// Moves `leftovers`, folders the user chose of the app `item` (`source:id`) that is no longer installed (D68), to the
    /// Trash, and records the outcome in the history. Each folder is checked again just before it goes, from a fresh
    /// scan (D37): the app must still be gone, no other install may now name the folder, and it must be the folder
    /// that was found. One that is not stays, with the reason; the others go. It runs as one job of the operation
    /// queue (no package manager's lock is held for it); `cancel` stops it before it starts.
    pub fn remove_leftovers(
        &self,
        item: &RemovedItem,
        leftovers: &[Leftover],
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let job = ChangeJob {
            housekeeper: self,
            backend: "files".to_string(),
            steps: &[],
            sha256: None,
            reviewed: None,
            leftovers,
            lines: &[],
            recheck: Recheck::Removed(&item.key),
        };
        let entry = HistoryEntry {
            at: 0,
            change: Change::Leftovers,
            item: item.key.clone(),
            title: item.display_name().to_string(),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(entry, job, None, cancel, events)
    }

    /// Carries out `plan`, a reviewed removal of several packages at once (orphans, D70), and records it as `entry`.
    /// `source` is the backend when no step names a package tool.
    pub(crate) fn carry_plan(
        &self,
        entry: HistoryEntry,
        plan: &RemovalPlan,
        source: &str,
        refusal: Option<String>,
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(&plan.steps).unwrap_or(source).to_string(),
            steps: &plan.steps,
            sha256: None,
            reviewed: None,
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        };
        self.carry(entry, job, refusal, cancel, events)
    }

    /// Carries out one cleaning of caches (D69): `steps` for the root helper, then `leftovers`, folders that go to the
    /// Trash after being checked as caches again, and records it as `entry`.
    pub(crate) fn carry_caches(
        &self,
        entry: HistoryEntry,
        steps: &[Step],
        leftovers: &[Leftover],
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(steps).unwrap_or("files").to_string(),
            steps,
            sha256: None,
            reviewed: None,
            leftovers,
            lines: &[],
            recheck: Recheck::Caches,
        };
        self.carry(entry, job, None, cancel, events)
    }

    /// Carries out `reviewed`'s install plan and records the outcome in the history (D47). Steps run in order and stop
    /// at the first that fails; a step for the root helper has it install its own copy of the file, and only if the
    /// copy has the checksum the inspection read. The change waits in the operation queue while its backend's lock is
    /// held; `cancel` stops it before it starts. A file that does not fit, or whose plan is missing, blocked or empty,
    /// is not installed.
    pub fn install(&self, reviewed: &Inspection, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let steps = reviewed.install.as_ref().map_or(&[][..], |plan| plan.steps.as_slice());
        let source = reviewed.source.as_ref().map_or("", |source| source.id.as_str());
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(steps).unwrap_or(source).to_string(),
            steps,
            sha256: Some(&reviewed.sha256),
            reviewed: None,
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        };
        let entry = HistoryEntry {
            at: 0,
            change: Change::Install,
            item: format!("{source}:{}", reviewed.package_name()),
            title: reviewed.display_name(),
            file: Some(reviewed.path.clone()),
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        let recorded = self.carry(entry, job, reviewed.refusal(), cancel, events);
        if recorded.entry.outcome == ChangeOutcome::Done {
            // The newer file of an installed package an update offered: nothing is left to offer for it.
            if let Some(replaced) = &reviewed.replacing {
                self.forget_replaced(replaced);
            }
            // A file an update downloaded has done its job; one the user chose stays where it is.
            self.discard_download(&reviewed.path);
        }
        recorded
    }

    /// Carries out `reviewed`'s icon change and records the outcome in the history (D56). Steps run in order, as the
    /// user, and stop at the first that fails. A blocked or empty plan is not carried out.
    pub fn change_icon(&self, reviewed: &IconReview, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let job = ChangeJob {
            housekeeper: self,
            backend: "launchers".to_string(),
            steps: &reviewed.plan.steps,
            sha256: None,
            reviewed: None,
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        };
        let entry = HistoryEntry {
            at: 0,
            change: Change::Icon,
            item: reviewed.item.clone(),
            title: reviewed.title.clone(),
            file: match &reviewed.choice {
                IconChoice::Image { path } => Some(path.clone()),
                IconChoice::Original => None,
            },
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(entry, job, reviewed.refusal(), cancel, events)
    }

    /// Carries out one source's reviewed update plan and records the outcome in the history (D59), with each package's
    /// version before and the one it was reviewed to get. Steps run in order and stop at the first that fails; the
    /// root helper's steps carry what the plan's simulation showed, so the helper refuses an update that now takes
    /// more. The change waits in the operation queue while its backend's lock is held; `cancel` stops it before it
    /// starts. A blocked or empty plan is not carried out. Once it is done, its updates leave the stored last check,
    /// except those that only downloaded a file (`UpdatePlan::installs`): they stay until that file is installed
    /// through its own review, so closing the app between the two does not lose the update.
    pub fn update(&self, planned: &SourcePlan, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let plan = &planned.plan;
        let refusal = if !plan.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", plan.blockers.join("; ")))
        } else if plan.steps.is_empty() {
            Some("the plan has no steps".to_string())
        } else {
            None
        };
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(&plan.steps).unwrap_or(planned.info.id.as_str()).to_string(),
            steps: &plan.steps,
            sha256: None,
            reviewed: Some(plan),
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        };
        let versions = match &plan.simulation {
            Some(simulation) if !simulation.upgrades.is_empty() => simulation.upgrades.clone(),
            _ => plan
                .updates
                .iter()
                .map(|update| VersionChange::new(&update.name, update.installed.clone(), &update.version))
                .collect(),
        };
        let entry = HistoryEntry {
            at: 0,
            change: Change::Update,
            item: planned.info.id.to_string(),
            title: planned.info.label.to_string(),
            file: None,
            versions,
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        let recorded = self.carry(entry, job, refusal, cancel, events);
        if recorded.entry.outcome == ChangeOutcome::Done {
            self.forget_updates(&installed_by_the_steps(plan));
        }
        recorded
    }

    /// Holds or releases a package as `reviewed` plans (D60) and records the outcome in the history. Steps run in
    /// order and stop at the first that fails, waiting in the operation queue while the tool's lock is held; `cancel`
    /// stops it before it starts. A blocked or empty plan is not carried out.
    pub fn hold(&self, reviewed: &HoldReview, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let package = &reviewed.package;
        let steps = &reviewed.plan.steps;
        let job = ChangeJob {
            housekeeper: self,
            backend: backend(steps).unwrap_or(package.source.as_str()).to_string(),
            steps,
            sha256: None,
            reviewed: None,
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        };
        let entry = HistoryEntry {
            at: 0,
            change: if reviewed.hold { Change::Hold } else { Change::Unhold },
            item: package.key(),
            title: package.display_name().to_string(),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(entry, job, reviewed.refusal(), cancel, events)
    }

    /// Carries out `reviewed`'s change to the environment (D63) and records it in the history with the copies of the
    /// files its steps kept. Steps run in order, as the user, and stop at the first that fails. A blocked or empty plan
    /// is not carried out.
    pub fn change_environment(
        &self,
        reviewed: &EnvReview,
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let entry = HistoryEntry {
            at: 0,
            change: Change::Environment,
            item: reviewed.change.item(),
            title: reviewed.change.title(),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(
            entry,
            self.user_job(&reviewed.steps),
            reviewed.refusal(),
            cancel,
            events,
        )
    }

    /// Carries out `reviewed`'s change to what starts at login (D72) and records it in the history with the copies of
    /// the files its steps kept. Steps run in order, as the user, and stop at the first that fails. A blocked or empty
    /// plan is not carried out.
    pub fn change_startup(
        &self,
        reviewed: &StartupReview,
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let entry = HistoryEntry {
            at: 0,
            change: Change::Startup,
            item: reviewed.entry.id.clone(),
            title: format!(
                "{} {} at login",
                if reviewed.enable { "Start" } else { "Do not start" },
                reviewed.entry.name
            ),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(
            entry,
            self.user_job(&reviewed.steps),
            reviewed.refusal(),
            cancel,
            events,
        )
    }

    /// Carries out `reviewed`'s choice of the app that opens a type (D72) and records it in the history with the copy of
    /// the file it kept. A blocked or empty plan is not carried out.
    pub fn change_default(
        &self,
        reviewed: &DefaultReview,
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let entry = HistoryEntry {
            at: 0,
            change: Change::Defaults,
            item: format!("defaults:{}", reviewed.mime),
            title: format!(
                "Open {} with {}",
                reviewed.mime,
                reviewed.app_name.as_deref().unwrap_or(&reviewed.app)
            ),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(
            entry,
            self.user_job(&reviewed.steps),
            reviewed.refusal(),
            cancel,
            events,
        )
    }

    /// Undoes the change `reviewed` names by putting back the copies its steps kept (D63), and records that in the
    /// history, itself with copies, so it can be undone too. Steps run in order, as the user, and stop at the first
    /// that fails. A blocked or empty plan is not carried out.
    pub fn undo(&self, reviewed: &UndoReview, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let entry = HistoryEntry {
            at: 0,
            change: Change::Undo,
            item: reviewed.entry.item.clone(),
            title: reviewed.entry.title.clone(),
            file: None,
            versions: Vec::new(),
            undoes: Some(reviewed.entry.at),
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        self.carry(
            entry,
            self.user_job(&reviewed.steps),
            reviewed.refusal(),
            cancel,
            events,
        )
    }

    /// A job of steps that change the user's files, which no package manager's lock holds back.
    fn user_job<'a>(&'a self, steps: &'a [Step]) -> ChangeJob<'a> {
        ChangeJob {
            housekeeper: self,
            backend: "files".to_string(),
            steps,
            sha256: None,
            reviewed: None,
            leftovers: &[],
            lines: &[],
            recheck: Recheck::Nothing,
        }
    }

    /// Runs `job` through the operation queue, unless `refusal` says why not, and records how it went in `entry`,
    /// which is then added to the history.
    fn carry(
        &self,
        mut entry: HistoryEntry,
        job: ChangeJob<'_>,
        refusal: Option<String>,
        cancel: &Cancel,
        events: &(dyn Fn(Event) + Sync),
    ) -> Recorded {
        let (steps, leftovers, lines) = (job.steps, job.leftovers, job.lines);
        let records = match refusal {
            Some(reason) => skipped(steps, leftovers, lines, &reason),
            None => match Queue::new(vec![job])
                .run(self.platform.as_ref(), &self.host, cancel, events)
                .pop()
            {
                Some(Outcome::Ran(records)) => records,
                Some(Outcome::LockTimeout(holder)) => {
                    let who = holder.program.unwrap_or_else(|| "another program".into());
                    let reason = format!("{who} held {} for longer than Housekeeper waits", holder.lock.display());
                    skipped(steps, leftovers, lines, &reason)
                }
                Some(Outcome::Cancelled) | None => skipped(steps, leftovers, lines, "cancelled before it started"),
            },
        };
        // Done when every step of the plan was; a leftover that changed since it was found and stayed does not undo it.
        entry.outcome = if records.iter().any(|r| matches!(r.outcome, StepOutcome::Failed { .. })) {
            ChangeOutcome::Failed
        } else if !steps.is_empty() && records[..steps.len()].iter().all(|r| r.outcome == StepOutcome::Done) {
            ChangeOutcome::Done
        } else if steps.is_empty() && records.iter().any(|r| r.outcome == StepOutcome::Done) {
            // Leftovers alone: done when something went, whatever changed and stayed.
            ChangeOutcome::Done
        } else {
            ChangeOutcome::NotDone
        };
        entry.steps = records;
        entry.at = unix_now();
        let history_error = record(&self.host, &entry).err().map(|e| e.to_string());
        Recorded { entry, history_error }
    }

    /// Carries out one step. A package file is installed only with `sha256`, its checksum when it was inspected; an
    /// update tells the root helper what `reviewed`, its plan, showed it taking and the removals the user allowed.
    /// What the helper says an update would now also remove goes into `would_remove`; the copy a step that changes a
    /// file keeps goes into `backup`.
    fn run_step(
        &self,
        step: &Step,
        sha256: Option<&str>,
        reviewed: Option<&UpdatePlan>,
        would_remove: &mut Vec<String>,
        backup: &mut Option<Backup>,
    ) -> StepOutcome {
        match (&step.by, &step.action) {
            (Actor::User, Action::Run { argv }) => {
                let Some((program, args)) = argv.split_first() else {
                    return StepOutcome::Failed {
                        reason: "the step has no command".into(),
                    };
                };
                match self.host.run(&Cmd::new(program).args(args).timeout(STEP_TIMEOUT)) {
                    Ok(output) if output.success() => StepOutcome::Done,
                    Ok(output) => StepOutcome::Failed {
                        reason: failure(output.code, &output.stderr),
                    },
                    Err(e) => StepOutcome::Failed { reason: e.to_string() },
                }
            }
            (Actor::User, Action::Trash { path }) => match trash(&self.host, path, unix_now()) {
                Ok(_) => StepOutcome::Done,
                Err(e) => StepOutcome::Failed { reason: e.to_string() },
            },
            (Actor::Helper, Action::Trash { path }) => self.ask_helper(HelperOperation::Trash { path: path.clone() }),
            (_, Action::RemovePackages { tool, packages, .. }) => self.ask_helper(HelperOperation::RemovePackages {
                tool: tool.clone(),
                packages: packages.clone(),
            }),
            (_, Action::InstallPackageFile { tool, file, .. }) => match sha256 {
                Some(sha256) => self.ask_helper(HelperOperation::InstallPackageFile {
                    tool: tool.clone(),
                    file: file.clone(),
                    sha256: sha256.to_string(),
                }),
                None => StepOutcome::Failed {
                    reason: "a package file is installed only after it is inspected".into(),
                },
            },
            (Actor::User, Action::Move { from, to }) => self.move_file(from, to),
            (Actor::User, Action::CopyFile { from, to, sha256 }) => self.copy_file(from, to, sha256),
            (Actor::User, Action::WriteFile { path, contents }) => {
                match self.host.create_new(path, contents.as_bytes()) {
                    Ok(true) => StepOutcome::Done,
                    Ok(false) => StepOutcome::Failed {
                        reason: format!("{} is there already", path.display()),
                    },
                    Err(e) => StepOutcome::Failed { reason: e.to_string() },
                }
            }
            (
                Actor::User,
                action @ (Action::ReplaceFile { .. }
                | Action::EditLine { .. }
                | Action::AppendText { .. }
                | Action::RestoreFile { .. }),
            ) => match self.change_file(action) {
                Ok(kept) => {
                    *backup = Some(kept);
                    StepOutcome::Done
                }
                Err(reason) => StepOutcome::Failed { reason },
            },
            (Actor::User, Action::StoreSecret { argv, value, .. }) => {
                let Some((program, args)) = argv.split_first() else {
                    return StepOutcome::Failed {
                        reason: "the step has no command".into(),
                    };
                };
                // The keyring may ask the user to unlock it first, so it is given as long as any step.
                let cmd = Cmd::new(program).args(args).stdin(value.as_str()).timeout(STEP_TIMEOUT);
                match self.host.run(&cmd) {
                    Ok(output) if output.success() => StepOutcome::Done,
                    Ok(output) => StepOutcome::Failed {
                        reason: failure(output.code, &output.stderr),
                    },
                    Err(e) => StepOutcome::Failed { reason: e.to_string() },
                }
            }
            (Actor::Helper, Action::Run { .. }) => StepOutcome::Failed {
                reason: "the root helper does not run commands it is given".into(),
            },
            (Actor::Helper, Action::StoreSecret { .. }) => StepOutcome::Failed {
                reason: "the root helper does not keep secrets".into(),
            },
            (
                Actor::Helper,
                Action::Move { .. }
                | Action::WriteFile { .. }
                | Action::CopyFile { .. }
                | Action::ReplaceFile { .. }
                | Action::EditLine { .. }
                | Action::AppendText { .. }
                | Action::RestoreFile { .. },
            ) => StepOutcome::Failed {
                reason: "the root helper does not move, copy or write files it is told to".into(),
            },
            (_, Action::UpgradePackages { tool, packages, .. }) => self.ask_helper_reporting(
                HelperOperation::UpgradePackages {
                    tool: tool.clone(),
                    packages: packages.clone(),
                    removes: reviewed.map(UpdatePlan::removals).unwrap_or_default(),
                },
                would_remove,
            ),
            (_, Action::UpgradeSystem { tool, .. }) => self.ask_helper_reporting(
                HelperOperation::UpgradeSystem {
                    tool: tool.clone(),
                    brings: reviewed
                        .and_then(|plan| plan.simulation.as_ref())
                        .map(|simulation| simulation.brings()),
                    removes: reviewed.map(UpdatePlan::removals).unwrap_or_default(),
                },
                would_remove,
            ),
            (
                _,
                Action::HoldPackage {
                    tool, package, hold, ..
                },
            ) => self.ask_helper(HelperOperation::HoldPackage {
                tool: tool.clone(),
                package: package.clone(),
                hold: *hold,
            }),
            (_, Action::CleanPackageCache { tool, .. }) => {
                self.ask_helper(HelperOperation::CleanPackageCache { tool: tool.clone() })
            }
            (Actor::User, Action::Download { url, to, digest }) => self.download(url, to, digest.as_ref()),
            (Actor::Helper, Action::Download { .. }) => StepOutcome::Failed {
                reason: "the root helper does not download files".into(),
            },
        }
    }

    /// Carries out a step that changes a file of the user's (D63): checks the file is as the plan saw it, keeps a copy
    /// of it (readable by the user alone), then writes it whole. `Err` says why it was not changed.
    fn change_file(&self, action: &Action) -> Result<Backup, String> {
        let changed = |path: &Path| format!("{} changed since the plan was made", path.display());
        match action {
            Action::ReplaceFile { path, contents, sha256 } => {
                let now = self.text_of(path)?;
                if now.as_deref().map(|text| sha256_of(text.as_bytes())) != *sha256 {
                    return Err(changed(path));
                }
                self.write_kept(path, now.as_deref(), Some(contents))
            }
            Action::EditLine {
                path,
                line,
                text,
                with,
                sha256,
            } => {
                let now = self.text_of(path)?.ok_or_else(|| changed(path))?;
                let mut lines: Vec<&str> = now.split_inclusive('\n').collect();
                let reads_as_planned = |found: &str| match sha256 {
                    Some(sha256) => sha256_of(found.trim().as_bytes()) == *sha256,
                    None => found.trim() == text,
                };
                let index = line
                    .checked_sub(1)
                    .filter(|index| lines.get(*index).is_some_and(|found| reads_as_planned(found)))
                    .ok_or_else(|| format!("line {line} of {} no longer reads `{text}`", path.display()))?;
                let replaced;
                match with {
                    Some(with) => {
                        let old = lines[index];
                        replaced = format!("{with}{}", &old[old.trim_end_matches(['\r', '\n']).len()..]);
                        lines[index] = &replaced;
                    }
                    None => {
                        lines.remove(index);
                    }
                }
                self.write_kept(path, Some(&now), Some(&lines.concat()))
            }
            Action::AppendText { path, text } => {
                let now = self.text_of(path)?;
                let new = format!("{}{text}", now.as_deref().unwrap_or_default());
                self.write_kept(path, now.as_deref(), Some(&new))
            }
            Action::RestoreFile { path, copy, sha256 } => {
                let now = self.text_of(path)?;
                if now.as_deref().map(|text| sha256_of(text.as_bytes())) != *sha256 {
                    return Err(changed(path));
                }
                let old = match copy {
                    Some(copy) => Some(self.host.read_to_string(copy).map_err(|e| e.to_string())?),
                    None => None,
                };
                self.write_kept(path, now.as_deref(), old.as_deref())
            }
            _ => Err("the step does not change a file".into()),
        }
    }

    /// Takes a startup-file line a removal chose out of its file (D66), keeping a copy of the file first. Skipped when
    /// the line no longer reads as it was found: what changed it may still need it.
    fn take_line_out(&self, line: &ShellLine, backup: &mut Option<Backup>) -> StepOutcome {
        let still = self.text_of(&line.file).ok().flatten().is_some_and(|text| {
            line.line
                .checked_sub(1)
                .and_then(|index| text.lines().nth(index))
                .is_some_and(|found| found.trim() == line.text)
        });
        if !still {
            return StepOutcome::Skipped {
                reason: format!(
                    "line {} of {} changed since it was found, so it stays",
                    line.line,
                    line.file.display()
                ),
            };
        }
        match self.change_file(&line_step(line).action) {
            Ok(kept) => {
                *backup = Some(kept);
                StepOutcome::Done
            }
            Err(reason) => StepOutcome::Failed { reason },
        }
    }

    fn text_of(&self, path: &Path) -> Result<Option<String>, String> {
        self.host.read_optional(path).map_err(|e| e.to_string())
    }

    /// Keeps a copy of the file at `path`, which holds `now` (`None`: nothing is there), then makes it hold `new`, or
    /// removes it when `new` is `None`.
    fn write_kept(&self, path: &Path, now: Option<&str>, new: Option<&str>) -> Result<Backup, String> {
        let copy = match now {
            Some(text) => Some(self.keep_copy(path, text)?),
            None => None,
        };
        match (now, new) {
            (_, Some(new)) => self.host.rewrite(path, new.as_bytes()),
            (Some(_), None) => self.host.remove_file(path),
            (None, None) => Ok(()),
        }
        .map_err(|e| e.to_string())?;
        Ok(Backup {
            file: path.to_path_buf(),
            copy,
            sha256: new.map(|new| sha256_of(new.as_bytes())),
        })
    }

    /// Writes `text`, what the file at `path` holds, to a new file in the backups folder, readable by the user alone.
    fn keep_copy(&self, path: &Path, text: &str) -> Result<PathBuf, String> {
        let folder = backups_folder(&self.host);
        let name = path
            .file_name()
            .map_or_else(|| "file".into(), |name| name.to_string_lossy().into_owned());
        let at = unix_now();
        for n in 1..=100 {
            let copy = folder.join(if n == 1 {
                format!("{at}-{name}")
            } else {
                format!("{at}-{n}-{name}")
            });
            if self
                .host
                .create_private(&copy, text.as_bytes())
                .map_err(|e| e.to_string())?
            {
                return Ok(copy);
            }
        }
        Err(format!(
            "there is no free name for a copy of {} in {}",
            path.display(),
            folder.display()
        ))
    }

    /// Downloads `url` into a new file at `to` and checks it against `digest`; a download that does not match is
    /// removed again.
    fn download(&self, url: &str, to: &Path, digest: Option<&FileDigest>) -> StepOutcome {
        if self.host.symlink_metadata(to).is_some() {
            return StepOutcome::Failed {
                reason: format!("{} is there already", to.display()),
            };
        }
        if let Err(e) = self.host.download(url, to) {
            return StepOutcome::Failed { reason: e.to_string() };
        }
        let Some(digest) = digest else {
            return StepOutcome::Done;
        };
        let (name, got) = match digest.algorithm {
            DigestAlgorithm::Sha256 => ("SHA-256", self.host.sha256(to)),
            DigestAlgorithm::Sha1 => ("SHA-1", self.host.sha1(to)),
        };
        match got {
            Ok(got) if got.eq_ignore_ascii_case(&digest.hex) => StepOutcome::Done,
            Ok(got) => {
                let _ = self.host.remove_file(to);
                StepOutcome::Failed {
                    reason: format!(
                        "the download's {name} checksum is {got}, not {} as {} gives, so it was removed",
                        digest.hex, digest.from
                    ),
                }
            }
            Err(e) => StepOutcome::Failed { reason: e.to_string() },
        }
    }

    /// Moves `from` to `to`, making `to`'s folder, unless something is at `to` already. A rename, so only within one
    /// file system.
    fn move_file(&self, from: &Path, to: &Path) -> StepOutcome {
        if self.host.symlink_metadata(to).is_some() {
            return StepOutcome::Failed {
                reason: format!("{} is there already", to.display()),
            };
        }
        if let Some(Err(e)) = to.parent().map(|dir| self.host.create_dir_all(dir)) {
            return StepOutcome::Failed { reason: e.to_string() };
        }
        match self.host.rename(from, to) {
            Ok(()) => StepOutcome::Done,
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => StepOutcome::Failed {
                reason: format!("{} is on another file system than {}", from.display(), to.display()),
            },
            Err(e) => StepOutcome::Failed {
                reason: SourceError::io(from, e).to_string(),
            },
        }
    }

    /// Copies `from` to `to`, making `to`'s folder, unless something is at `to` already. The copy must have the checksum
    /// `sha256`; otherwise it is removed again.
    fn copy_file(&self, from: &Path, to: &Path, sha256: &str) -> StepOutcome {
        if self.host.symlink_metadata(to).is_some() {
            return StepOutcome::Failed {
                reason: format!("{} is there already", to.display()),
            };
        }
        if let Some(Err(e)) = to.parent().map(|dir| self.host.create_dir_all(dir)) {
            return StepOutcome::Failed { reason: e.to_string() };
        }
        match self.host.copy_new(from, to) {
            Ok(copied) if copied == sha256 => StepOutcome::Done,
            Ok(copied) => {
                let _ = self.host.remove_file(to);
                StepOutcome::Failed {
                    reason: format!(
                        "{} changed since the plan was made: its SHA-256 checksum is {copied}, not {sha256}",
                        from.display()
                    ),
                }
            }
            Err(e) => StepOutcome::Failed { reason: e.to_string() },
        }
    }

    /// Why steps run by the root helper cannot be carried out on this machine, or `None` when they can be.
    pub fn root_helper_problem(&self) -> Option<String> {
        match self.platform.root_helper() {
            None => Some(NO_HELPER.into()),
            Some(helper) => helper.unavailable(&self.host),
        }
    }

    fn ask_helper(&self, operation: HelperOperation) -> StepOutcome {
        self.ask_helper_reporting(operation, &mut Vec::new())
    }

    /// [`ask_helper`](Self::ask_helper), keeping in `would_remove` the packages the helper says an update would now
    /// also remove when it refuses one for that.
    fn ask_helper_reporting(&self, operation: HelperOperation, would_remove: &mut Vec<String>) -> StepOutcome {
        let Some(helper) = self.platform.root_helper() else {
            return StepOutcome::Failed {
                reason: NO_HELPER.into(),
            };
        };
        let request = HelperRequest {
            protocol: HELPER_PROTOCOL,
            operation,
        };
        match helper.ask(&self.host, &request) {
            Ok(HelperReply::Done { .. }) => StepOutcome::Done,
            Ok(HelperReply::Failed { code, stderr, .. }) => StepOutcome::Failed {
                reason: failure(code, &stderr),
            },
            Ok(HelperReply::Refused {
                reason,
                would_remove: reported,
            }) => {
                *would_remove = reported;
                StepOutcome::Failed {
                    reason: format!("the root helper refused: {reason}"),
                }
            }
            Err(reason) => StepOutcome::Failed { reason },
        }
    }
}

/// One change for the queue: a removal's, an install's or an update's steps, then the leftovers a removal takes.
struct ChangeJob<'a> {
    housekeeper: &'a Housekeeper,
    backend: String,
    steps: &'a [Step],
    /// The checksum an install's file had when it was inspected.
    sha256: Option<&'a str>,
    /// An update's plan: what the package manager said it takes, and the removals the user allowed.
    reviewed: Option<&'a UpdatePlan>,
    leftovers: &'a [Leftover],
    /// The startup-file lines a removal takes out (D66).
    lines: &'a [ShellLine],
    /// What each leftover folder is checked against, from a fresh scan, just before it goes (D37).
    recheck: Recheck<'a>,
}

/// What a leftover folder must still be, when it goes to the Trash.
enum Recheck<'a> {
    /// What a removal found for the app it removed: it is checked only to be the folder that was found.
    Nothing,
    /// A leftover of the app `key` that is no longer installed (D68): the app is still gone and no other install now
    /// names the folder.
    Removed(&'a str),
    /// A cache (D69): still a cache of a package manager or one nothing installed names.
    Caches,
}

impl Job for ChangeJob<'_> {
    type Output = Vec<StepRecord>;

    fn backend(&self) -> &str {
        &self.backend
    }

    fn run(self) -> Vec<StepRecord> {
        let mut records = Vec::new();
        let mut failed = false;
        for step in self.steps {
            let mut would_remove = Vec::new();
            let mut backup = None;
            let outcome = if failed {
                StepOutcome::Skipped {
                    reason: "an earlier step failed".into(),
                }
            } else {
                self.housekeeper
                    .run_step(step, self.sha256, self.reviewed, &mut would_remove, &mut backup)
            };
            failed |= matches!(outcome, StepOutcome::Failed { .. });
            records.push(StepRecord {
                step: step.clone(),
                outcome,
                would_remove,
                backup,
            });
        }
        let current = match self.recheck {
            Recheck::Caches if !self.leftovers.is_empty() && !failed => Some(self.housekeeper.cache_folders_now()),
            _ => None,
        };
        for leftover in self.leftovers {
            let outcome = if failed {
                StepOutcome::Skipped {
                    reason: "the removal did not finish, so what it leaves behind stays".into(),
                }
            } else {
                let moved = match (&self.recheck, &current) {
                    (Recheck::Caches, Some(current)) => {
                        if current.contains(&leftover.path) {
                            self.housekeeper.trash_found(leftover, |_| true)
                        } else {
                            Err(TrashError::Changed {
                                path: leftover.path.clone(),
                                reason: "it is no longer a cache of a package manager or one nothing installed names"
                                    .into(),
                            })
                        }
                    }
                    (Recheck::Removed(key), _) => self
                        .housekeeper
                        .still_left_behind(key, leftover)
                        .map_err(|reason| TrashError::Changed {
                            path: leftover.path.clone(),
                            reason,
                        })
                        .and_then(|()| self.housekeeper.trash_leftover(leftover)),
                    _ => self.housekeeper.trash_leftover(leftover),
                };
                match moved {
                    Ok(_) => StepOutcome::Done,
                    Err(e @ (TrashError::Changed { .. } | TrashError::Missing(_))) => {
                        StepOutcome::Skipped { reason: e.to_string() }
                    }
                    Err(e) => StepOutcome::Failed { reason: e.to_string() },
                }
            };
            records.push(StepRecord {
                step: Step::trash(Actor::User, &leftover.path),
                outcome,
                would_remove: Vec::new(),
                backup: None,
            });
        }
        // From the last line of each file up, so taking one out does not move the others.
        let mut lines: Vec<&ShellLine> = self.lines.iter().collect();
        lines.sort_by(|a, b| (&a.file, b.line).cmp(&(&b.file, a.line)));
        for line in lines {
            let mut backup = None;
            let outcome = if failed {
                StepOutcome::Skipped {
                    reason: "the removal did not finish, so the lines it added stay".into(),
                }
            } else {
                self.housekeeper.take_line_out(line, &mut backup)
            };
            records.push(StepRecord {
                step: line_step(line),
                outcome,
                would_remove: Vec::new(),
                backup,
            });
        }
        records
    }
}

/// The package tool the plan changes packages with, which is the backend whose lock it waits for.
fn backend(steps: &[Step]) -> Option<&str> {
    steps.iter().find_map(|step| match &step.action {
        Action::RemovePackages { tool, .. }
        | Action::InstallPackageFile { tool, .. }
        | Action::UpgradePackages { tool, .. }
        | Action::UpgradeSystem { tool, .. }
        | Action::HoldPackage { tool, .. }
        | Action::CleanPackageCache { tool, .. } => Some(tool.as_str()),
        _ => None,
    })
}

/// The step that takes `line` out of its file.
fn line_step(line: &ShellLine) -> Step {
    Step {
        by: Actor::User,
        action: Action::EditLine {
            path: line.file.clone(),
            line: line.line,
            text: line.text.clone(),
            with: None,
            sha256: None,
        },
    }
}

/// Every step, leftover and line, not tried for `reason`.
fn skipped(steps: &[Step], leftovers: &[Leftover], lines: &[ShellLine], reason: &str) -> Vec<StepRecord> {
    steps
        .iter()
        .cloned()
        .chain(
            leftovers
                .iter()
                .map(|leftover| Step::trash(Actor::User, &leftover.path)),
        )
        .chain(lines.iter().map(line_step))
        .map(|step| StepRecord {
            step,
            outcome: StepOutcome::Skipped { reason: reason.into() },
            would_remove: Vec::new(),
            backup: None,
        })
        .collect()
}

/// A failed program in one line: the last thing it said on standard error, or its exit code.
fn failure(code: Option<i32>, stderr: &str) -> String {
    let said = stderr.lines().rev().map(str::trim).find(|line| !line.is_empty());
    match (said, code) {
        (Some(line), _) => line.chars().take(300).collect(),
        (None, Some(code)) => format!("it exited with code {code}"),
        (None, None) => "it was stopped".into(),
    }
}

/// The updates of `plan` that its steps installed: all but those whose new file is only downloaded and still waits for
/// its install review (`UpdatePlan::installs`).
fn installed_by_the_steps(plan: &UpdatePlan) -> Vec<Update> {
    plan.updates
        .iter()
        .filter(|update| !plan.installs.iter().any(|after| after.replacing == update.id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::history;
    use crate::install::InstallPlan;
    use crate::remove::Tier;
    use crate::stub::{Stub, housekeeper_removing, package};
    use crate::testing::{FakeRunner, Fixture, HOME};

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    /// `stub:tool`, removed by uninstalling it as the user and then its system package through the helper.
    fn source() -> Stub {
        Stub {
            id: "stub",
            packages: vec![package("stub", "tool", None, &[])],
            plan: Some(RemovalPlan::new(
                Tier::PackageManager,
                vec![
                    Step::run(Actor::User, ["tool", "--uninstall"]),
                    Step::remove_packages("apt", vec!["tool".into()], vec!["apt-get".into(), "remove".into()]),
                ],
            )),
            ..Stub::default()
        }
    }

    fn done() -> HelperReply {
        HelperReply::Done {
            command: vec!["apt-get".into()],
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    fn reviewed(hk: &Housekeeper) -> Details {
        match hk.show("stub:tool") {
            Lookup::Found(details) => *details,
            other => panic!("{other:?}"),
        }
    }

    fn outcomes(recorded: &Recorded) -> Vec<&StepOutcome> {
        recorded.entry.steps.iter().map(|record| &record.outcome).collect()
    }

    #[test]
    fn a_removal_takes_its_lines_out_after_its_steps_copying_each_file_and_a_line_edited_since_stays() {
        let fixture = Fixture::new();
        let tool = home(".tool");
        fixture.dir(&tool);
        let bashrc = "export TOOL_HOME=\"$HOME/.tool\"\nalias ll='ls -l'\nexport PATH=\"$HOME/.tool/bin:$PATH\"\n\
                      . \"$HOME/.tool/env\"\n";
        fixture.file(&home(".bashrc"), bashrc);
        let mut stub = source();
        stub.packages = vec![package("stub", "tool", Some(&tool), &[])];
        let runner = FakeRunner::new().respond("tool --uninstall", "");
        let (hk, _) = housekeeper_removing(&fixture, vec![stub], runner, done());
        let details = reviewed(&hk);
        let lines = &details.leftovers.shell_lines;
        let found: Vec<(usize, bool)> = lines.iter().map(|line| (line.line, line.preselected())).collect();
        assert_eq!(found, [(1, true), (3, true), (4, true)]);
        // The PATH line is edited between the review and the removal: it stays, the others come out.
        let edited = bashrc.replace("$PATH\"", "$PATH:/opt\"");
        fixture.file(&home(".bashrc"), &edited);

        let removal = hk.remove(&details, &[], lines, &Cancel::default(), &|_| {});
        assert_eq!(removal.entry.outcome, ChangeOutcome::Done);
        let lines_taken: Vec<(usize, bool)> = removal.entry.steps[2..]
            .iter()
            .map(|record| match &record.step.action {
                Action::EditLine { line, with: None, .. } => (*line, record.outcome == StepOutcome::Done),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(lines_taken, [(4, true), (3, false), (1, true)], "from the last line up");
        let host = fixture.host(FakeRunner::new());
        assert_eq!(
            host.read_to_string(home(".bashrc")).unwrap(),
            "alias ll='ls -l'\nexport PATH=\"$HOME/.tool/bin:$PATH:/opt\"\n"
        );
        let copy = removal.entry.steps[2]
            .backup
            .as_ref()
            .and_then(|backup| backup.copy.clone());
        assert_eq!(host.read_to_string(copy.unwrap()).unwrap(), edited);
        assert!(
            hk.plan_undo(Some(1)).is_err(),
            "a removal is not undone by putting its lines back"
        );
    }

    #[test]
    fn a_reviewed_removal_runs_its_steps_then_trashes_the_chosen_leftovers_and_is_recorded() {
        let fixture = Fixture::new();
        fixture.file(&home(".cache/tool/blob"), "x");
        let runner = FakeRunner::new().respond("tool --uninstall", "");
        let (hk, helper) = housekeeper_removing(&fixture, vec![source()], runner, done());
        let details = reviewed(&hk);
        assert_eq!(hk.still_as_reviewed(&details), Ok(()));
        let chosen: Vec<Leftover> = details
            .leftovers
            .folders
            .iter()
            .filter(|f| f.preselected())
            .cloned()
            .collect();

        let removal = hk.remove(&details, &chosen, &[], &Cancel::default(), &|_| {});
        assert_eq!(removal.entry.outcome, ChangeOutcome::Done);
        assert_eq!(outcomes(&removal), [&StepOutcome::Done; 3]);
        assert_eq!(
            helper.asked.lock().unwrap()[0].operation,
            HelperOperation::RemovePackages {
                tool: "apt".into(),
                packages: vec!["tool".into()],
            },
            "the helper is given the tool and the names, not the command"
        );
        let fixture_host = fixture.host(FakeRunner::new());
        assert!(fixture_host.exists(home(".local/share/Trash/files/tool/blob")));
        assert_eq!(history(&fixture_host).unwrap(), [removal.entry]);
    }

    #[test]
    fn a_failed_step_stops_the_rest_and_keeps_the_leftovers() {
        let fixture = Fixture::new();
        fixture.file(&home(".cache/tool/blob"), "x");
        let runner = FakeRunner::new().respond("tool --uninstall", "");
        let failed = HelperReply::Failed {
            command: vec!["apt-get".into()],
            code: Some(100),
            stdout: String::new(),
            stderr: "Reading package lists...\nE: Could not get lock /var/lib/dpkg/lock-frontend\n".into(),
        };
        let (hk, _) = housekeeper_removing(&fixture, vec![source()], runner, failed);
        let details = reviewed(&hk);
        let removal = hk.remove(&details, &details.leftovers.folders, &[], &Cancel::default(), &|_| {});
        assert_eq!(removal.entry.outcome, ChangeOutcome::Failed);
        assert_eq!(
            outcomes(&removal)[1..],
            [
                &StepOutcome::Failed {
                    reason: "E: Could not get lock /var/lib/dpkg/lock-frontend".into()
                },
                &StepOutcome::Skipped {
                    reason: "the removal did not finish, so what it leaves behind stays".into()
                },
            ]
        );
        assert!(fixture.host(FakeRunner::new()).exists(home(".cache/tool/blob")));
    }

    #[test]
    fn a_blocked_plan_changes_nothing() {
        let fixture = Fixture::new();
        let mut blocked = source();
        blocked.plan = blocked.plan.map(|plan| plan.blocked("part of the system image"));
        // Any command or helper request would be a change: the runner panics on commands it was not given.
        let (hk, helper) = housekeeper_removing(&fixture, vec![blocked], FakeRunner::new(), done());
        let removal = hk.remove(&reviewed(&hk), &[], &[], &Cancel::default(), &|_| {});
        assert_eq!(removal.entry.outcome, ChangeOutcome::NotDone);
        assert!(helper.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_new_version_since_the_review_is_a_change() {
        let fixture = Fixture::new();
        let (hk, _) = housekeeper_removing(&fixture, vec![source()], FakeRunner::new(), done());
        let mut details = reviewed(&hk);
        details.package.version = Some("1.0".into());
        let change = hk.still_as_reviewed(&details).unwrap_err();
        assert!(change.contains("version changed from 1.0"), "{change}");
    }

    /// `stub`, which installs `.pkg` files through the system's package tool, run by the root helper.
    fn installer() -> Stub {
        Stub {
            id: "stub",
            install: Some(InstallPlan::new(vec![Step::install_package_file(
                "apt",
                home("Downloads/app.pkg"),
                vec!["apt-get".into(), "install".into()],
            )])),
            ..Stub::default()
        }
    }

    fn inspected(hk: &Housekeeper) -> Inspection {
        hk.inspect(Path::new(&home("Downloads/app.pkg"))).unwrap().unwrap()
    }

    #[test]
    fn an_inspected_file_is_installed_by_the_helper_only_with_the_checksum_it_had_and_recorded() {
        let fixture = Fixture::new();
        fixture.file(&home("Downloads/app.pkg"), "PKG app 1.0");
        let (hk, helper) = housekeeper_removing(&fixture, vec![installer()], FakeRunner::new(), done());
        let inspection = inspected(&hk);
        assert_eq!(hk.still_as_inspected(&inspection), Ok(()));

        let installed = hk.install(&inspection, &Cancel::default(), &|_| {});
        assert_eq!(installed.entry.outcome, ChangeOutcome::Done);
        assert_eq!(
            helper.asked.lock().unwrap()[0].operation,
            HelperOperation::InstallPackageFile {
                tool: "apt".into(),
                file: home("Downloads/app.pkg").into(),
                sha256: "e9dd8097fe79de71a19aa8c28bce427c6173ec5f8d9b0d863471bd155fdd15e1".into(),
            },
            "the helper is given the tool, the file and its checksum when inspected, not the command"
        );
        assert_eq!(
            (installed.entry.item.as_str(), installed.entry.change),
            ("stub:app", Change::Install)
        );
        assert_eq!(history(&fixture.host(FakeRunner::new())).unwrap(), [installed.entry]);
    }

    #[test]
    fn a_file_an_update_downloaded_goes_once_installed_and_a_file_the_user_chose_stays() {
        let fixture = Fixture::new();
        let downloaded = home(".cache/housekeeper/downloads/app.pkg");
        fixture
            .file(&downloaded, "PKG app 1.0")
            .file(&home("Downloads/app.pkg"), "PKG app 1.0");
        let (hk, _) = housekeeper_removing(&fixture, vec![installer()], FakeRunner::new(), done());
        let host = fixture.host(FakeRunner::new());

        let chosen = hk.install(&inspected(&hk), &Cancel::default(), &|_| {});
        assert_eq!(chosen.entry.outcome, ChangeOutcome::Done);
        assert!(
            host.exists(home("Downloads/app.pkg")),
            "a file the user chose is left alone"
        );

        let inspection = hk.inspect(Path::new(&downloaded)).unwrap().unwrap();
        let installed = hk.install(&inspection, &Cancel::default(), &|_| {});
        assert_eq!(installed.entry.outcome, ChangeOutcome::Done);
        assert!(
            !host.exists(&downloaded),
            "the downloaded file is removed once installed"
        );
    }

    #[test]
    fn a_downloaded_file_whose_install_failed_stays_for_another_try() {
        let fixture = Fixture::new();
        let downloaded = home(".cache/housekeeper/downloads/app.pkg");
        fixture.file(&downloaded, "PKG app 1.0");
        let failing = HelperReply::Failed {
            command: vec!["apt-get".into()],
            code: Some(100),
            stdout: String::new(),
            stderr: "E: broken".into(),
        };
        let (hk, _) = housekeeper_removing(&fixture, vec![installer()], FakeRunner::new(), failing);
        let inspection = hk.inspect(Path::new(&downloaded)).unwrap().unwrap();
        let installed = hk.install(&inspection, &Cancel::default(), &|_| {});
        assert_eq!(installed.entry.outcome, ChangeOutcome::Failed);
        assert!(fixture.host(FakeRunner::new()).exists(&downloaded));
    }

    #[test]
    fn clearing_the_downloads_removes_what_an_earlier_run_left_and_nothing_else() {
        let fixture = Fixture::new();
        fixture
            .file(&home(".cache/housekeeper/downloads/old.pkg"), "PKG")
            .file(&home(".cache/housekeeper/downloads/older.deb"), "DEB")
            .file(&home(".cache/housekeeper/updates.json"), "{}")
            .file(&home("Downloads/mine.pkg"), "PKG");
        let (hk, _) = housekeeper_removing(&fixture, vec![installer()], FakeRunner::new(), done());
        hk.clear_downloads();
        let host = fixture.host(FakeRunner::new());
        assert!(host.read_dir(home(".cache/housekeeper/downloads")).unwrap().is_empty());
        assert!(host.exists(home(".cache/housekeeper/updates.json")) && host.exists(home("Downloads/mine.pkg")));
    }

    #[test]
    fn a_file_changed_since_it_was_inspected_is_not_installed() {
        let fixture = Fixture::new();
        fixture.file(&home("Downloads/app.pkg"), "PKG app 1.0");
        let (hk, helper) = housekeeper_removing(&fixture, vec![installer()], FakeRunner::new(), done());
        let inspection = inspected(&hk);
        fixture.file(&home("Downloads/app.pkg"), "PKG app 1.0, and something else");
        let change = hk.still_as_inspected(&inspection).unwrap_err();
        assert!(change.contains("SHA-256 checksum"), "{change}");

        let mut blocked = inspection;
        if let Some(plan) = &mut blocked.install {
            plan.blockers.push("the package manager refuses: a conflict".into());
        }
        let installed = hk.install(&blocked, &Cancel::default(), &|_| {});
        assert_eq!(installed.entry.outcome, ChangeOutcome::NotDone);
        assert!(
            helper.asked.lock().unwrap().is_empty(),
            "a blocked plan asks nothing of the helper"
        );
    }

    #[test]
    fn an_install_as_the_user_moves_the_file_and_writes_its_entry_but_replaces_nothing() {
        let fixture = Fixture::new();
        fixture
            .file(&home("Downloads/app.pkg"), "PKG app 1.0")
            .file(&home(".local/share/applications/taken.desktop"), "mine");
        let entry = home(".local/share/applications/app.desktop");
        let taken = home(".local/share/applications/taken.desktop");
        let stub = Stub {
            id: "stub",
            install: Some(InstallPlan::new(vec![
                Step::move_file(Actor::User, home("Downloads/app.pkg"), home("Applications/app.pkg")),
                Step::write_file(Actor::User, &entry, "[Desktop Entry]\n"),
                Step::write_file(Actor::User, &taken, "theirs"),
                Step::run(Actor::User, ["true"]),
            ])),
            ..Stub::default()
        };
        let (hk, helper) = housekeeper_removing(&fixture, vec![stub], FakeRunner::new(), done());
        let installed = hk.install(&inspected(&hk), &Cancel::default(), &|_| {});
        assert_eq!(
            outcomes(&installed),
            [
                &StepOutcome::Done,
                &StepOutcome::Done,
                &StepOutcome::Failed {
                    reason: format!("{taken} is there already")
                },
                &StepOutcome::Skipped {
                    reason: "an earlier step failed".into()
                },
            ]
        );
        assert_eq!(installed.entry.outcome, ChangeOutcome::Failed);
        let host = fixture.host(FakeRunner::new());
        assert!(host.exists(home("Applications/app.pkg")) && !host.exists(home("Downloads/app.pkg")));
        assert_eq!(host.read_to_string(&entry).unwrap(), "[Desktop Entry]\n");
        assert_eq!(
            host.read_to_string(&taken).unwrap(),
            "mine",
            "a file already there is kept"
        );
        assert!(helper.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn an_icon_change_copies_only_the_image_reviewed_and_is_recorded() {
        let fixture = Fixture::new();
        fixture.file(&home("Pictures/logo.png"), "PNG logo");
        let (hk, _) = housekeeper_removing(&fixture, vec![], FakeRunner::new(), done());
        let host = fixture.host(FakeRunner::new());
        let sha256 = host.sha256(home("Pictures/logo.png")).unwrap();
        let copy = home(".local/share/icons/housekeeper/app/logo.png");
        let entry = home(".local/share/applications/app.desktop");
        let review = |sha256: &str| IconReview {
            item: "stub:app".into(),
            title: "App".into(),
            launcher: crate::model::Launcher {
                id: "app.desktop".into(),
                name: "App".into(),
                icon: Some("app".into()),
                path: "/usr/share/applications/app.desktop".into(),
                shadows: Vec::new(),
                program: None,
                hidden: false,
            },
            choice: IconChoice::Image {
                path: home("Pictures/logo.png").into(),
            },
            plan: crate::icon::IconPlan {
                steps: vec![
                    Step::copy_file(Actor::User, home("Pictures/logo.png"), &copy, sha256),
                    Step::write_file(Actor::User, &entry, "[Desktop Entry]\n"),
                ],
                ..Default::default()
            },
        };

        let changed_since = hk.change_icon(&review(&"0".repeat(64)), &Cancel::default(), &|_| {});
        assert!(
            matches!(outcomes(&changed_since)[0], StepOutcome::Failed { reason } if reason.contains("changed since")),
            "{changed_since:?}"
        );
        assert!(!host.exists(&copy), "a copy that is not the image reviewed is removed");
        assert!(!host.exists(&entry));

        let changed = hk.change_icon(&review(&sha256), &Cancel::default(), &|_| {});
        assert_eq!(outcomes(&changed), [&StepOutcome::Done, &StepOutcome::Done]);
        assert_eq!(host.read_to_string(&copy).unwrap(), "PNG logo");
        assert_eq!(
            (changed.entry.change, changed.entry.outcome),
            (Change::Icon, ChangeOutcome::Done)
        );
    }

    /// `stub:tool`, whose update the stub's tool simulates as removing `old-plugin`.
    fn updating() -> Stub {
        let tool = package("stub", "tool", None, &[]);
        let simulation = crate::update_plan::UpdateSimulation {
            by: "stub".into(),
            upgrades: vec![VersionChange::new("tool", Some("1.0".into()), "2.0")],
            removes: vec!["old-plugin".into()],
            ..crate::update_plan::UpdateSimulation::default()
        };
        Stub {
            id: "stub",
            updates: Some(crate::update::Checked {
                updates: vec![crate::update::Update::of(&tool, "2.0")],
                ..crate::update::Checked::default()
            }),
            packages: vec![tool],
            in_update_all: true,
            update_simulation: Some(simulation),
            ..Stub::default()
        }
    }

    #[test]
    fn an_update_gives_the_helper_what_the_plan_showed_and_records_each_version() {
        let fixture = Fixture::new();
        let (hk, helper) = housekeeper_removing(&fixture, vec![updating()], FakeRunner::new(), done());
        let allowed = ["libcurl-mini4".to_string()];
        let review = hk.plan_updates_allowing(&crate::update_plan::UpdateChoice::All, &allowed);
        assert_eq!(hk.updates_still_as_reviewed(&review), Ok(()));

        let updated = hk.update(&review.plans[0], &Cancel::default(), &|_| {});
        assert_eq!(
            (updated.entry.change, updated.entry.outcome),
            (Change::Update, ChangeOutcome::Done)
        );
        assert_eq!(updated.entry.versions[0].to_string(), "tool 1.0 → 2.0");
        assert_eq!(
            helper.asked.lock().unwrap()[0].operation,
            HelperOperation::UpgradePackages {
                tool: "stub".into(),
                packages: vec![crate::remove::UpgradeTo {
                    package: "tool".into(),
                    version: "2.0".into()
                }],
                removes: vec!["old-plugin".into(), "libcurl-mini4".into()],
            },
            "the helper may remove only what the plan showed and what the user allowed"
        );
        assert_eq!(history(&fixture.host(FakeRunner::new())).unwrap(), [updated.entry]);
        let last = hk.last_update_check().unwrap();
        assert!(
            last.updates.is_empty(),
            "a done update is no longer offered: {:?}",
            last.updates
        );
        assert!(matches!(
            last.sources[0].status,
            crate::update::CheckStatus::Ok { updates: 0, .. }
        ));
    }

    #[test]
    fn the_removals_the_helper_refuses_an_update_for_are_recorded_with_its_step() {
        let fixture = Fixture::new();
        let refused = HelperReply::Refused {
            reason: "the update would now also remove libcurl-mini4".into(),
            would_remove: vec!["libcurl-mini4".into()],
        };
        let (hk, _) = housekeeper_removing(&fixture, vec![updating()], FakeRunner::new(), refused);
        let review = hk.plan_updates(&crate::update_plan::UpdateChoice::All);
        let updated = hk.update(&review.plans[0], &Cancel::default(), &|_| {});
        assert_eq!(updated.entry.outcome, ChangeOutcome::Failed);
        assert_eq!(updated.entry.steps[0].would_remove, ["libcurl-mini4"]);
        assert_eq!(
            history(&fixture.host(FakeRunner::new())).unwrap()[0].steps[0].would_remove,
            ["libcurl-mini4"],
            "the history keeps them for the next try"
        );
        assert!(
            hk.last_update_check().unwrap().updates.len() == 1,
            "a failed update is still offered"
        );
    }

    #[test]
    fn an_update_that_only_downloaded_its_file_is_not_done_until_the_file_is_installed() {
        use crate::update_plan::InstallAfter;
        let tool = package("stub", "tool", None, &[]);
        let own = package("stub", "housekeeper", None, &[]);
        let mut plan = UpdatePlan::new(&[Update::of(&tool, "2.0"), Update::of(&own, "9.9")], Vec::new());
        assert_eq!(
            installed_by_the_steps(&plan)
                .iter()
                .map(|u| u.id.as_str())
                .collect::<Vec<_>>(),
            ["tool", "housekeeper"]
        );
        plan.installs.push(InstallAfter {
            file: home("Downloads/housekeeper-9.9.pkg").into(),
            replacing: own.id.clone(),
        });
        assert_eq!(
            installed_by_the_steps(&plan)
                .iter()
                .map(|u| u.id.as_str())
                .collect::<Vec<_>>(),
            ["tool"],
            "what only downloaded stays offered, so closing the app before the install review loses nothing"
        );
    }

    #[test]
    fn installing_the_file_of_an_offered_update_stops_offering_it() {
        let fixture = Fixture::new();
        fixture.file(&home("Downloads/app.pkg"), "PKG app 2.0");
        let app = package("stub", "app", None, &[]);
        let other = package("stub", "other", None, &[]);
        let mut source = installer();
        source.packages = vec![app.clone(), other.clone()];
        source.updates = Some(crate::update::Checked {
            updates: vec![
                crate::update::Update::of(&app, "2.0"),
                crate::update::Update::of(&other, "2.0"),
            ],
            ..crate::update::Checked::default()
        });
        let (hk, _) = housekeeper_removing(&fixture, vec![source], FakeRunner::new(), done());
        let offered = |hk: &Housekeeper| {
            hk.last_update_check()
                .unwrap()
                .updates
                .iter()
                .map(|u| u.id.clone())
                .collect::<Vec<_>>()
        };
        hk.check_updates();
        assert_eq!(offered(&hk), ["app", "other"]);

        let inspection = hk
            .inspect_replacing(Path::new(&home("Downloads/app.pkg")), &app)
            .unwrap()
            .unwrap();
        assert_eq!(
            hk.install(&inspection, &Cancel::default(), &|_| {}).entry.outcome,
            ChangeOutcome::Done
        );
        assert_eq!(offered(&hk), ["other"], "only the package the file replaced");
    }

    #[test]
    fn a_download_is_kept_only_when_it_matches_the_checksum_its_publisher_gives() {
        let fixture = Fixture::new();
        let web = crate::testing::FakeWeb::new()
            .respond("https://example.org/App.AppImage", "hello\n")
            .respond_with(
                "https://example.org/gone",
                crate::web::WebResponse {
                    status: 404,
                    ..crate::web::WebResponse::default()
                },
            );
        let hk = crate::stub::housekeeper_downloading(&fixture, web);
        let digest = |algorithm, hex: &str| {
            Some(FileDigest {
                algorithm,
                hex: hex.into(),
                from: "its .zsync file".into(),
            })
        };
        let run = |to: &str, url: &str, digest| {
            hk.run_step(
                &Step::download(url, home(to), digest),
                None,
                None,
                &mut Vec::new(),
                &mut None,
            )
        };
        let read = |to: &str| fixture.host(FakeRunner::new()).read_optional(home(to)).unwrap();

        let sha1 = digest(DigestAlgorithm::Sha1, "F572D396FAE9206628714FB2CE00F72E94F2258F");
        assert_eq!(
            run("Downloads/a", "https://example.org/App.AppImage", sha1),
            StepOutcome::Done
        );
        assert_eq!(read("Downloads/a").as_deref(), Some("hello\n"));

        let sha256 = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";
        let right = digest(DigestAlgorithm::Sha256, sha256);
        assert_eq!(
            run("Downloads/b", "https://example.org/App.AppImage", right),
            StepOutcome::Done
        );

        let wrong = digest(DigestAlgorithm::Sha256, &sha256.replace('5', "6"));
        let StepOutcome::Failed { reason } = run("Downloads/c", "https://example.org/App.AppImage", wrong) else {
            panic!("a download that does not match its checksum is not done");
        };
        assert!(reason.contains(&format!("checksum is {sha256}")), "{reason}");
        assert_eq!(read("Downloads/c"), None, "it is removed again");

        assert!(matches!(
            run("Downloads/d", "https://example.org/gone", None),
            StepOutcome::Failed { .. }
        ));
        assert_eq!(read("Downloads/d"), None, "an answer other than 200 leaves no file");

        let StepOutcome::Failed { reason } = run("Downloads/a", "https://example.org/App.AppImage", None) else {
            panic!("a download never replaces a file");
        };
        assert!(reason.ends_with("is there already"), "{reason}");
        assert_eq!(read("Downloads/a").as_deref(), Some("hello\n"));
    }
}
