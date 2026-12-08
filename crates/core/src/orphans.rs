//! Orphaned dependencies: packages that were installed to satisfy another package and that nothing needs any more (plan
//! 10.4, decision D70). What is an orphan is the package manager's own answer (apt's and dnf's `autoremove`, pacman's
//! unrequired dependencies, Flatpak's unused runtimes, Homebrew's `autoremove`), asked through an [`OrphanFinder`] a
//! source offers; Housekeeper adds the review: each source's orphans are one removal plan with the tool's simulation of
//! that removal, and a protected package is never in it (D5, D32).

use serde::{Deserialize, Serialize};

use crate::carry::Recorded;
use crate::history::{Change, ChangeOutcome, HistoryEntry};
use crate::host::Host;
use crate::inventory::{Housekeeper, Scan, Selection, SourceStatus};
use crate::model::{Package, SourceId};
use crate::queue::{Cancel, Event};
use crate::remove::RemovalPlan;
use crate::source::SourceError;

/// Ability: say which of the source's installed packages the package manager considers no longer needed.
pub trait OrphanFinder: Send + Sync {
    /// The `Package::id`s of this source's packages (`installed` are all of them) that nothing needs any more, as the
    /// package manager itself says, and who said so. Reads only: it may run the tool's own simulation when that needs
    /// no root.
    fn orphans(&self, host: &Host, installed: &[Package]) -> Result<OrphansFound, SourceError>;

    /// How `packages` (all of this source's, all of them orphans) are removed in one change, with the tool's
    /// simulation of that removal when it can tell without root.
    fn plan(&self, host: &Host, packages: &[Package]) -> Result<RemovalPlan, SourceError>;
}

/// What an [`OrphanFinder`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphansFound {
    /// Who answered, for people: "`apt-get --simulate autoremove`".
    pub by: String,
    /// The `Package::id`s, as the source's inventory gives them.
    pub ids: Vec<String>,
}

/// One orphaned package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Orphan {
    /// `source:id`, as the other commands name it.
    pub key: String,
    pub name: String,
    pub version: Option<String>,
    /// What the package takes on disk, where its source knows it.
    pub size_bytes: Option<u64>,
}

/// A package the tool lists that Housekeeper leaves out, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub key: String,
    pub name: String,
    pub why: String,
}

/// One source's orphans, and the one change that removes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanSet {
    pub source: SourceId,
    /// The source's name for people.
    pub label: String,
    /// Who said they are orphans.
    pub by: String,
    /// By name.
    pub packages: Vec<Orphan>,
    /// Listed by the tool and left out: protected packages (D5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<Kept>,
    /// Removes `packages`, as the tool does, simulated where it can be; blocked when it would take anything else.
    pub plan: RemovalPlan,
}

impl OrphanSet {
    /// What the packages take where their source knows it; `None` when it knows none.
    pub fn bytes(&self) -> Option<u64> {
        self.packages
            .iter()
            .filter_map(|package| package.size_bytes)
            .reduce(|total, bytes| total + bytes)
    }
}

/// Every source's orphans.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Orphans {
    /// Sources with at least one orphan, in scan order.
    pub sets: Vec<OrphanSet>,
    /// Sources that could not be asked, and other problems.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Housekeeper {
    /// The orphans of every source of `scan` that can say which they are and was read completely. A package that is
    /// protected is kept out and said so; the rest are one plan per source, blocked when the tool's simulation would
    /// take anything the tool did not list, or refuses.
    pub fn orphans(&self, scan: &Scan) -> Orphans {
        let mut orphans = Orphans::default();
        for source in self.platform.sources() {
            let info = source.info();
            let Some(finder) = source.orphan_finder() else {
                continue;
            };
            if !scan
                .sources
                .iter()
                .any(|report| report.info.id == info.id && matches!(report.status, SourceStatus::Ok { .. }))
            {
                continue;
            }
            let mine: Vec<Package> = scan.packages.iter().filter(|p| p.source == info.id).cloned().collect();
            let found = match finder.orphans(&self.host, &mine) {
                Ok(found) => found,
                Err(error) => {
                    orphans
                        .warnings
                        .push(format!("could not ask {} for its orphans: {error}", info.label));
                    continue;
                }
            };
            let (listed, unknown): (Vec<&Package>, Vec<&String>) = {
                let mut listed = Vec::new();
                let mut unknown = Vec::new();
                for id in &found.ids {
                    match mine.iter().find(|package| &package.id == id) {
                        Some(package) => listed.push(package),
                        None => unknown.push(id),
                    }
                }
                (listed, unknown)
            };
            if !unknown.is_empty() {
                orphans.warnings.push(format!(
                    "{} listed packages the scan does not have: {}",
                    info.label,
                    unknown.iter().map(|id| id.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
            let (kept, removable): (Vec<&Package>, Vec<&Package>) =
                listed.iter().partition(|package| package.protected.is_some());
            if removable.is_empty() && kept.is_empty() {
                continue;
            }
            let ids: Vec<&str> = removable.iter().map(|package| package.id.as_str()).collect();
            let plan = if removable.is_empty() {
                RemovalPlan::unknown().blocked("every package listed is protected")
            } else {
                match finder.plan(&self.host, &removable.iter().map(|p| (*p).clone()).collect::<Vec<_>>()) {
                    Ok(plan) => checked(plan, &ids, &mine),
                    Err(error) => {
                        orphans.warnings.push(format!(
                            "could not plan the removal of {}'s orphans: {error}",
                            info.label
                        ));
                        continue;
                    }
                }
            };
            let mut packages: Vec<Orphan> = removable
                .iter()
                .map(|package| Orphan {
                    key: package.key(),
                    name: package.display_name().to_string(),
                    version: package.version.clone(),
                    size_bytes: package.size_bytes,
                })
                .collect();
            packages.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then(a.key.cmp(&b.key))
            });
            orphans.sets.push(OrphanSet {
                source: info.id.clone(),
                label: info.label.to_string(),
                by: found.by,
                packages,
                kept: kept
                    .iter()
                    .map(|package| Kept {
                        key: package.key(),
                        name: package.display_name().to_string(),
                        why: package.protected.clone().unwrap_or_default(),
                    })
                    .collect(),
                plan,
            });
        }
        orphans
    }

    /// Whether `reviewed` still describes the system (D37): the source's orphans, asked again from a fresh scan, are
    /// the same packages and removing them is the same plan (simulation included). `Err` says what changed.
    pub fn orphans_still_as_reviewed(&self, reviewed: &OrphanSet) -> Result<(), String> {
        let scan = self.read(&Selection::All, true, |_, _| {});
        let now = self.orphans(&scan);
        let Some(set) = now.sets.iter().find(|set| set.source == reviewed.source) else {
            return Err("the package manager lists no orphans now".into());
        };
        if set.packages != reviewed.packages {
            return Err("the packages it lists changed".into());
        }
        if set.plan != reviewed.plan {
            return Err("planning their removal again gives a different plan (what it would take changed)".into());
        }
        Ok(())
    }

    /// Removes `reviewed`'s orphans as its plan says and records the outcome in the history (D44). Steps run in order and
    /// stop at the first that fails, waiting in the operation queue while the tool's lock is held; `cancel` stops it
    /// before it starts. A blocked or empty plan is not carried out.
    pub fn remove_orphans(&self, reviewed: &OrphanSet, cancel: &Cancel, events: &(dyn Fn(Event) + Sync)) -> Recorded {
        let entry = HistoryEntry {
            at: 0,
            change: Change::Orphans,
            item: format!("orphans:{}", reviewed.source),
            title: format!("Orphaned dependencies of {}", reviewed.label),
            file: None,
            versions: Vec::new(),
            undoes: None,
            steps: Vec::new(),
            outcome: ChangeOutcome::NotDone,
        };
        let refusal = if !reviewed.plan.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", reviewed.plan.blockers.join("; ")))
        } else if reviewed.plan.steps.is_empty() {
            Some("the plan has no steps".to_string())
        } else {
            None
        };
        self.carry_plan(entry, &reviewed.plan, reviewed.source.as_str(), refusal, cancel, events)
    }
}

/// `plan`, blocked when the tool's simulation of removing `ids` takes a package the tool did not list (that is not
/// an orphan, so nobody reviewed it) or refuses. Whatever it would take that is protected is said so.
fn checked(mut plan: RemovalPlan, ids: &[&str], source_packages: &[Package]) -> RemovalPlan {
    let Some(simulation) = plan.simulation.clone() else {
        return plan;
    };
    for refusal in &simulation.refused {
        plan.blockers.push(format!("the package manager refuses: {refusal}"));
    }
    for extra in simulation.removes.iter().filter(|id| !ids.contains(&id.as_str())) {
        let name = source_packages
            .iter()
            .find(|package| &package.id == extra)
            .map_or(extra.as_str(), |package| package.display_name());
        match source_packages
            .iter()
            .find(|package| &package.id == extra)
            .and_then(|package| package.protected.as_ref())
        {
            Some(why) => plan
                .blockers
                .push(format!("it would also remove {name}, which is protected: {why}")),
            None => plan
                .blockers
                .push(format!("it would also remove {name}, which is not listed as an orphan")),
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helper::{HelperOperation, HelperReply};
    use crate::remove::Action;
    use crate::stub::{Stub, housekeeper, housekeeper_removing, package};
    use crate::testing::{FakeRunner, Fixture};

    fn dpkg(orphans: &[&'static str], also: &[&'static str]) -> Stub {
        let mut kernel = package("dpkg", "linux-image-running", None, &[]);
        kernel.protected = Some("the running kernel".into());
        let mut lib = package("dpkg", "libold", None, &[]);
        lib.size_bytes = Some(2_000);
        lib.version = Some("1.0".into());
        let mut tool = package("dpkg", "oldtool", None, &[]);
        tool.size_bytes = Some(500);
        Stub {
            id: "dpkg",
            packages: vec![lib, tool, kernel, package("dpkg", "vim", None, &[])],
            orphans: Some(orphans.to_vec()),
            orphans_also_take: also.to_vec(),
            ..Stub::default()
        }
    }

    fn orphans_of(stub: Stub) -> Orphans {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, "/usr/bin", vec![stub]);
        hk.orphans(&hk.scan(&Selection::All))
    }

    #[test]
    fn what_the_tool_lists_is_one_plan_with_its_simulation_and_a_protected_package_is_kept_out() {
        let orphans = orphans_of(dpkg(&["libold", "oldtool", "linux-image-running"], &[]));

        let [set] = &orphans.sets[..] else {
            panic!("one source has orphans: {orphans:?}")
        };
        let names: Vec<&str> = set.packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["libold", "oldtool"]);
        assert_eq!(set.bytes(), Some(2_500));
        assert_eq!(set.by, "the stub's autoremove");
        assert_eq!(
            set.kept,
            [Kept {
                key: "dpkg:linux-image-running".into(),
                name: "linux-image-running".into(),
                why: "the running kernel".into()
            }]
        );
        assert!(set.plan.blockers.is_empty(), "{:?}", set.plan.blockers);
        let [step] = &set.plan.steps[..] else {
            panic!("one step removes them all")
        };
        assert!(
            matches!(&step.action, Action::RemovePackages { packages, .. } if packages == &["libold", "oldtool"]),
            "{step:?}"
        );
    }

    #[test]
    fn a_plan_that_would_take_a_package_the_tool_did_not_list_is_blocked_and_says_which() {
        let orphans = orphans_of(dpkg(&["libold"], &["vim", "linux-image-running"]));
        let blockers = &orphans.sets[0].plan.blockers;
        assert_eq!(
            blockers,
            &[
                "it would also remove vim, which is not listed as an orphan",
                "it would also remove linux-image-running, which is protected: the running kernel",
            ]
        );
    }

    #[test]
    fn nothing_is_listed_when_the_tool_lists_none_or_cannot_say() {
        assert!(orphans_of(dpkg(&[], &[])).sets.is_empty());
        let mut cannot = dpkg(&[], &[]);
        cannot.orphans = None;
        assert!(orphans_of(cannot).sets.is_empty());
        let mut broken = dpkg(&["libold"], &[]);
        broken.broken = true;
        assert!(
            orphans_of(broken).sets.is_empty(),
            "a source that was not read says nothing"
        );
    }

    #[test]
    fn removing_runs_the_plan_through_the_helper_and_is_recorded_as_one_change() {
        let fixture = Fixture::new();
        let done = HelperReply::Done {
            command: vec!["stub".into(), "remove".into()],
            stdout: String::new(),
            stderr: String::new(),
        };
        let (hk, helper) = housekeeper_removing(
            &fixture,
            vec![dpkg(&["libold", "oldtool"], &[])],
            FakeRunner::new(),
            done,
        );
        let set = hk.orphans(&hk.scan(&Selection::All)).sets.remove(0);
        assert_eq!(hk.orphans_still_as_reviewed(&set), Ok(()));

        let recorded = hk.remove_orphans(&set, &Cancel::default(), &|_| {});

        assert_eq!(recorded.entry.change, Change::Orphans);
        assert_eq!(recorded.entry.item, "orphans:dpkg");
        assert_eq!(recorded.entry.title, "Orphaned dependencies of dpkg");
        assert_eq!(recorded.entry.outcome, ChangeOutcome::Done);
        assert_eq!(
            helper.asked.lock().unwrap()[0].operation,
            HelperOperation::RemovePackages {
                tool: "stub".into(),
                packages: vec!["libold".into(), "oldtool".into()]
            }
        );
    }

    #[test]
    fn a_blocked_plan_is_not_carried_out() {
        let fixture = Fixture::new();
        let done = HelperReply::Done {
            command: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
        };
        let (hk, helper) = housekeeper_removing(&fixture, vec![dpkg(&["libold"], &["vim"])], FakeRunner::new(), done);
        let set = hk.orphans(&hk.scan(&Selection::All)).sets.remove(0);

        let recorded = hk.remove_orphans(&set, &Cancel::default(), &|_| {});

        assert_eq!(recorded.entry.outcome, ChangeOutcome::NotDone);
        assert!(helper.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_review_is_stale_once_the_tool_lists_other_packages() {
        let fixture = Fixture::new();
        let before = housekeeper(&fixture, "/usr/bin", vec![dpkg(&["libold", "oldtool"], &[])]);
        let set = before.orphans(&before.scan(&Selection::All)).sets.remove(0);

        let after = housekeeper(&fixture, "/usr/bin", vec![dpkg(&["libold"], &[])]);
        assert_eq!(
            after.orphans_still_as_reviewed(&set),
            Err("the packages it lists changed".to_string())
        );
        let none = housekeeper(&fixture, "/usr/bin", vec![dpkg(&[], &[])]);
        assert!(none.orphans_still_as_reviewed(&set).is_err());
    }
}
