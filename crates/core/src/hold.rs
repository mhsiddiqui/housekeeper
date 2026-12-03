//! Holds (decision D60): each tool's own way of keeping a package at the version it has, read into the scan and
//! changed with that tool. Housekeeper keeps no holds of its own: every other updater would ignore them.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::inventory::Housekeeper;
use crate::model::Package;
use crate::remove::Step;
use crate::show::Lookup;
use crate::source::{Source, SourceError};
use crate::update::Updater;

/// Ability of an updater: tell which of the source's packages its tool holds, and how one would be held or released.
pub trait Holds: Send + Sync {
    /// Which of `installed` (the source's packages) the tool holds: `(Package::id, how)`, `how` for people (`held
    /// with apt-mark`). Read as the user; changes nothing.
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError>;

    /// How `package` (one of the source's) would be held (`hold`) or released, with the tool's own command. Reads only.
    fn plan(&self, host: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError>;
}

/// How a package would be held or released.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldPlan {
    /// What would be done, in order.
    pub steps: Vec<Step>,
    /// Why it must not be carried out (the tool's holds live in a file Housekeeper does not change, a plugin is
    /// missing).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<String>,
    /// What to know before going ahead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cautions: Vec<String>,
}

impl HoldPlan {
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            ..Self::default()
        }
    }

    /// A plan that cannot be carried out, and why.
    pub fn blocked(reason: impl Into<String>) -> Self {
        Self {
            blockers: vec![reason.into()],
            ..Self::default()
        }
    }

    pub fn caution(mut self, caution: impl Into<String>) -> Self {
        self.cautions.push(caution.into());
        self
    }
}

/// Holding or releasing one package, planned for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldReview {
    /// The package, as the scan found it (with `held`).
    pub package: Package,
    /// `true` to hold it, `false` to release it.
    pub hold: bool,
    pub plan: HoldPlan,
}

impl HoldReview {
    /// Why the review must not be carried out, or `None` when it may.
    pub fn refusal(&self) -> Option<String> {
        if !self.plan.blockers.is_empty() {
            Some(self.plan.blockers.join("; "))
        } else if self.plan.steps.is_empty() {
            Some("the plan has no steps".into())
        } else {
            None
        }
    }
}

/// Marks the packages of `source` (as its inventory listed them) that its tool holds (D60). A source whose updater
/// offers no holds leaves them as they are.
pub(crate) fn read_holds(source: &dyn Source, host: &Host, packages: &mut [Package]) -> Result<(), SourceError> {
    let Some(holds) = source.updater().and_then(Updater::holds) else {
        return Ok(());
    };
    let held: HashMap<String, String> = holds.held(host, packages)?.into_iter().collect();
    for package in packages.iter_mut() {
        package.held = held.get(&package.id).cloned();
    }
    Ok(())
}

impl Housekeeper {
    /// Plans holding (`hold`) or releasing `package`, an item a lookup found, with its source's tool (D60). Holding a
    /// held package or releasing one that is not held is blocked, as is a package whose tool keeps no holds.
    pub fn plan_hold(&self, package: &Package, hold: bool) -> HoldReview {
        let source = self
            .platform
            .sources()
            .iter()
            .find(|source| source.info().id == package.source);
        let holds = source.and_then(|source| source.updater()).and_then(Updater::holds);
        let plan = match (holds, &package.held) {
            (None, _) => HoldPlan::blocked(format!(
                "{} keeps no holds Housekeeper can change",
                source.map_or_else(|| package.source.to_string(), |source| source.info().label.to_string())
            )),
            (Some(_), Some(how)) if hold => HoldPlan::blocked(format!("it is held already ({how})")),
            (Some(_), None) if !hold => HoldPlan::blocked("it is not held".to_string()),
            (Some(holds), _) => holds
                .plan(&self.host, package, hold)
                .unwrap_or_else(|e| HoldPlan::blocked(format!("could not plan it: {e}"))),
        };
        HoldReview {
            package: package.clone(),
            hold,
            plan,
        }
    }

    /// Whether `reviewed` still describes the system (D37): the package is still installed, held or not as it was, and
    /// planning again gives the same plan. `Err` says what changed.
    pub fn hold_still_as_reviewed(&self, reviewed: &HoldReview) -> Result<(), String> {
        let Lookup::Found(now) = self.show(&reviewed.package.key()) else {
            return Err("it is no longer installed".into());
        };
        if now.package.held != reviewed.package.held {
            return Err("whether it is held changed".into());
        }
        if self.plan_hold(&now.package, reviewed.hold).plan != reviewed.plan {
            return Err("planning it again gives a different plan".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helper::{HelperOperation, HelperReply};
    use crate::history::{Change, ChangeOutcome, history};
    use crate::queue::Cancel;
    use crate::stub::{Stub, housekeeper_removing, package};
    use crate::testing::{FakeRunner, Fixture};
    use crate::update::Checked;

    fn stub(held: Option<Vec<(&'static str, &'static str)>>) -> Stub {
        Stub {
            id: "stub",
            packages: vec![package("stub", "vim", None, &[]), package("stub", "curl", None, &[])],
            updates: Some(Checked::default()),
            held,
            ..Stub::default()
        }
    }

    fn done() -> HelperReply {
        HelperReply::Done {
            command: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    fn found(hk: &Housekeeper, key: &str) -> Package {
        match hk.show(key) {
            Lookup::Found(details) => details.package,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_scan_shows_what_the_tool_holds_and_a_hold_goes_through_the_helper_and_the_history() {
        let fixture = Fixture::new();
        let held = Some(vec![("vim", "held with stub-mark")]);
        let (hk, helper) = housekeeper_removing(&fixture, vec![stub(held)], FakeRunner::new(), done());
        let vim = found(&hk, "stub:vim");
        assert_eq!(vim.held.as_deref(), Some("held with stub-mark"));
        assert_eq!(
            hk.plan_hold(&vim, true).refusal().as_deref(),
            Some("it is held already (held with stub-mark)")
        );
        assert!(hk.plan_hold(&vim, false).refusal().is_none());

        let curl = found(&hk, "stub:curl");
        assert_eq!(curl.held, None);
        assert_eq!(hk.plan_hold(&curl, false).refusal().as_deref(), Some("it is not held"));
        let review = hk.plan_hold(&curl, true);
        assert_eq!(hk.hold_still_as_reviewed(&review), Ok(()));
        let recorded = hk.hold(&review, &Cancel::default(), &|_| {});
        assert_eq!(
            (recorded.entry.change, recorded.entry.outcome),
            (Change::Hold, ChangeOutcome::Done)
        );
        assert_eq!(
            helper.asked.lock().unwrap()[0].operation,
            HelperOperation::HoldPackage {
                tool: "stub".into(),
                package: "curl".into(),
                hold: true
            },
            "the helper is given the tool, the package and which way, not the command"
        );
        assert_eq!(history(&fixture.host(FakeRunner::new())).unwrap(), [recorded.entry]);
    }

    #[test]
    fn a_package_whose_tool_keeps_no_holds_is_never_held() {
        let fixture = Fixture::new();
        let (hk, helper) = housekeeper_removing(&fixture, vec![stub(None)], FakeRunner::new(), done());
        let review = hk.plan_hold(&found(&hk, "stub:vim"), true);
        assert_eq!(
            review.refusal().as_deref(),
            Some("stub keeps no holds Housekeeper can change")
        );
        let recorded = hk.hold(&review, &Cancel::default(), &|_| {});
        assert_eq!(recorded.entry.outcome, ChangeOutcome::NotDone);
        assert!(helper.asked.lock().unwrap().is_empty());
    }
}
