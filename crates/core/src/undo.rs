//! Undoing a change (decisions D63, D72): putting back the copies of the files its steps changed, as a plan the user
//! reviews. A change can be undone when its steps kept copies: a change to the environment, to what starts at login or
//! to the app that opens a type, and undoing one.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::history::{Change, ChangeOutcome, HistoryEntry, StepOutcome, history};
use crate::host::sha256_of;
use crate::inventory::Housekeeper;
use crate::remove::{Action, Actor, Step};

/// Undoing one change, planned for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoReview {
    /// Its place in the history, the oldest change being 1, as `housekeeper history` numbers them.
    pub number: usize,
    /// The change, as the history keeps it.
    pub entry: HistoryEntry,
    /// Each file it changed put back as it was, the last one changed first; each run as the user.
    pub steps: Vec<Step>,
    pub blockers: Vec<String>,
}

impl UndoReview {
    /// Why it cannot be carried out: the plan is blocked, or has nothing to do.
    pub fn refusal(&self) -> Option<String> {
        if !self.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", self.blockers.join("; ")))
        } else if self.steps.is_empty() {
            Some("there is nothing to put back".into())
        } else {
            None
        }
    }
}

impl Housekeeper {
    /// How the change `number` of the history (1 the oldest) would be undone; with `None`, the latest change to the
    /// environment not undone yet. `Err` when there is no such change, or it kept no copies of what it changed.
    pub fn plan_undo(&self, number: Option<usize>) -> Result<UndoReview, String> {
        let entries = history(&self.host).map_err(|e| e.to_string())?;
        let undone = |index: usize| {
            let entry = &entries[index];
            entries[index + 1..].iter().any(|later| {
                later.change == Change::Undo
                    && later.outcome == ChangeOutcome::Done
                    && later.undoes == Some(entry.at)
                    && later.item == entry.item
            })
        };
        let index = match number {
            Some(number) => {
                let index = number
                    .checked_sub(1)
                    .filter(|index| *index < entries.len())
                    .ok_or_else(|| format!("the history has no change {number} (`housekeeper history` lists them)"))?;
                let entry = &entries[index];
                if !undoable(entry) {
                    return Err(format!(
                        "change {number} cannot be undone: changes to the environment, to what starts at login and \
                         to the app that opens a type can, and undoing one can"
                    ));
                }
                index
            }
            None => (0..entries.len())
                .rev()
                .find(|index| entries[*index].change != Change::Undo && undoable(&entries[*index]) && !undone(*index))
                .ok_or("there is no change to undo")?,
        };
        let entry = &entries[index];
        let mut blockers = Vec::new();
        if undone(index) {
            blockers.push("it was undone already".to_string());
        }
        let mut steps = Vec::new();
        let mut checked = HashSet::new();
        for record in entry.steps.iter().rev() {
            let Some(backup) = record.backup.as_ref().filter(|_| record.outcome == StepOutcome::Done) else {
                continue;
            };
            // The last step to change a file left it as it should be now; each earlier one finds the file as it left
            // it once the later ones are put back.
            if checked.insert(&backup.file) {
                match self.host.read_optional(&backup.file) {
                    Ok(now) if now.as_deref().map(|text| sha256_of(text.as_bytes())) == backup.sha256 => {}
                    Ok(_) => blockers.push(format!(
                        "{} changed since, and putting back its copy would lose that",
                        backup.file.display()
                    )),
                    Err(e) => blockers.push(e.to_string()),
                }
            }
            if let Some(copy) = backup.copy.as_ref().filter(|copy| !self.host.exists(copy)) {
                blockers.push(format!(
                    "the copy of {} kept before the change, {}, is gone",
                    backup.file.display(),
                    copy.display()
                ));
            }
            steps.push(Step {
                by: Actor::User,
                action: Action::RestoreFile {
                    path: backup.file.clone(),
                    copy: backup.copy.clone(),
                    sha256: backup.sha256.clone(),
                },
            });
        }
        Ok(UndoReview {
            number: index + 1,
            entry: entry.clone(),
            steps,
            blockers,
        })
    }

    /// Whether `reviewed` still holds (D37): planning it again gives the same plan. `Err` says what changed.
    pub fn undo_still_as_reviewed(&self, reviewed: &UndoReview) -> Result<(), String> {
        let now = self.plan_undo(Some(reviewed.number))?;
        if now != *reviewed {
            return Err("planning it again gives a different plan (a file changed)".into());
        }
        Ok(())
    }
}

/// Whether the change kept copies of the files it changed, which only changes of files Housekeeper makes as the user
/// do: the environment, what starts at login, the app that opens a type, and undoing one of them.
fn undoable(entry: &HistoryEntry) -> bool {
    matches!(
        entry.change,
        Change::Environment | Change::Startup | Change::Defaults | Change::Undo
    ) && kept_copies(entry)
}

/// Whether a step of the change kept a copy of a file it changed.
fn kept_copies(entry: &HistoryEntry) -> bool {
    entry
        .steps
        .iter()
        .any(|record| record.outcome == StepOutcome::Done && record.backup.is_some())
}
