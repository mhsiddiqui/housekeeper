//! Update plans (decision D58): how chosen updates would be installed, by the rules of each source's tool, so they can
//! be reviewed before anything changes. A plan only describes; nothing here installs anything.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::hold::read_holds;
use crate::inventory::{Housekeeper, Selection};
use crate::model::{Package, SourceInfo};
use crate::remove::{Action, Step, UpgradeTo};
use crate::source::{ScanContext, SourceError};
use crate::update::{OWN_ORIGIN, Update, UpdateCheck};

/// How one source's chosen updates would be installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePlan {
    /// The updates the plan was made for.
    pub updates: Vec<Update>,
    /// What would be done, in order.
    pub steps: Vec<Step>,
    /// Why the plan must not be carried out (the package manager refuses, it would remove a protected package).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<String>,
    /// What to know before going ahead (Arch updates the whole system, the tool simulates only as root).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cautions: Vec<String>,
    /// The change takes effect only after the computer restarts (image-based systems).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart: bool,
    /// What the package manager says the update takes; `None` when it was not asked or could not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<UpdateSimulation>,
    /// Files the steps download that are then installed through the install review (D61), each replacing an
    /// installed package: an app from a downloaded file updates that way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installs: Vec<InstallAfter>,
    /// Packages (`Package::id`s, as the root helper named them) the user allowed the update to remove after the helper
    /// refused it for them (D59): a tool that tells what an update takes only to root cannot show them in the plan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_removals: Vec<String>,
}

/// A downloaded file to install after an update's steps, in place of an installed package of the same source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallAfter {
    /// Where the steps put it (logical, absolute).
    pub file: PathBuf,
    /// The `Package::id` of what it replaces.
    pub replacing: String,
}

impl UpdatePlan {
    pub fn new(updates: &[Update], steps: Vec<Step>) -> Self {
        Self {
            updates: updates.to_vec(),
            steps,
            blockers: Vec::new(),
            cautions: Vec::new(),
            restart: false,
            simulation: None,
            installs: Vec::new(),
            allowed_removals: Vec::new(),
        }
    }

    /// Every package the update may remove: what its simulation showed, then what the user allowed. The root helper
    /// refuses an update that would remove anything else.
    pub fn removals(&self) -> Vec<String> {
        let mut removals = self
            .simulation
            .as_ref()
            .map(|simulation| simulation.removes.clone())
            .unwrap_or_default();
        for allowed in &self.allowed_removals {
            if !removals.contains(allowed) {
                removals.push(allowed.clone());
            }
        }
        removals
    }

    pub fn caution(mut self, caution: impl Into<String>) -> Self {
        self.cautions.push(caution.into());
        self
    }

    pub fn needs_restart(mut self) -> Self {
        self.restart = true;
        self
    }

    /// The plan with what its tool said the update takes, or, when the tool could not be asked, a caution saying why.
    pub fn simulated(mut self, simulation: Result<UpdateSimulation, SourceError>) -> Self {
        match simulation {
            Ok(simulation) => self.simulation = Some(simulation),
            Err(error) => self.cautions.push(format!(
                "the package manager could not be asked what the update takes: {}",
                error.reason()
            )),
        }
        self
    }
}

/// What an update would take, as the package manager tells.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSimulation {
    /// Who answered, for people: "`apt-get --simulate install --only-upgrade`".
    pub by: String,
    /// Installed packages that would be updated, by the names the tool gives them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upgrades: Vec<VersionChange>,
    /// Packages that would be newly installed with them (`from` is `None`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installs: Vec<VersionChange>,
    /// The `Package::id`s of the source's packages that would be removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removes: Vec<String>,
    /// Why the package manager would refuse, in its words; empty when it would go ahead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
}

impl UpdateSimulation {
    /// Every package it would install, updated or new, at the version it would install: what a whole-system update
    /// was reviewed to bring (D59).
    pub fn brings(&self) -> Vec<UpgradeTo> {
        self.upgrades
            .iter()
            .chain(&self.installs)
            .map(|change| UpgradeTo {
                package: change.package.clone(),
                version: change.to.clone(),
            })
            .collect()
    }
}

/// One package's version before and after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionChange {
    pub package: String,
    /// The version installed before; `None` for a package new to the system, or when the tool does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub to: String,
}

impl VersionChange {
    pub fn new(package: impl Into<String>, from: Option<String>, to: impl Into<String>) -> Self {
        Self {
            package: package.into(),
            from,
            to: to.into(),
        }
    }
}

impl std::fmt::Display for VersionChange {
    /// `name old → new`, or `name new` without an old version.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.from {
            Some(from) => write!(f, "{} {from} → {}", self.package, self.to),
            None => write!(f, "{} {}", self.package, self.to),
        }
    }
}

/// Which updates to plan.
pub enum UpdateChoice<'a> {
    /// Every update of the sources whose tools keep holds (`Updater::in_update_all`, D58).
    All,
    /// The updates of these items: `source:id`, an id, or a name.
    Only(&'a [String]),
}

/// One source's plan, with the source it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePlan {
    #[serde(flatten)]
    pub info: SourceInfo,
    pub plan: UpdatePlan,
}

/// Updates planned for review, from a fresh check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReview {
    /// The check the plans were made from; it is stored as the last check too.
    pub check: UpdateCheck,
    /// In platform order, one per source with chosen updates.
    pub plans: Vec<SourcePlan>,
    /// Items asked for that have no update in the check.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmatched: Vec<String>,
    /// Problems that left a source without a plan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Housekeeper {
    /// Checks for updates, then plans the chosen ones, one plan per source, each by its own updater (D58). A plan whose
    /// simulation says the package manager refuses, or would remove a protected package, is blocked; protection never
    /// blocks updating a package itself. A held package (D60) is left out of "all", like its tool does, and blocks the
    /// plan when named, until it is released.
    pub fn plan_updates(&self, choice: &UpdateChoice<'_>) -> UpdateReview {
        self.plan_updates_allowing(choice, &[])
    }

    /// [`plan_updates`](Self::plan_updates), allowing each plan carried out by the root helper to remove the packages
    /// `removals` names (`Package::id`s), which the helper reported when it refused the update before (D59). Removing
    /// a protected package still blocks a plan.
    pub fn plan_updates_allowing(&self, choice: &UpdateChoice<'_>, removals: &[String]) -> UpdateReview {
        let check = match choice {
            UpdateChoice::Only(queries) if self.are_only_own_updates(queries) => self.own_check_in_last(),
            _ => None,
        };
        self.plan_from(check.unwrap_or_else(|| self.check_updates()), choice, removals)
    }

    /// Whether every one of `queries` names Housekeeper's own update in the stored last check (and there is one): then
    /// checking Housekeeper's releases is enough, and no package manager needs to be asked (D76).
    fn are_only_own_updates(&self, queries: &[String]) -> bool {
        let Some(check) = self.last_update_check() else {
            return false;
        };
        !queries.is_empty()
            && queries.iter().all(|query| {
                check
                    .updates
                    .iter()
                    .any(|update| names(update, query) && update.origin.as_deref() == Some(OWN_ORIGIN))
            })
    }

    /// Checks Housekeeper's own releases and gives the stored last check with that result in it.
    fn own_check_in_last(&self) -> Option<UpdateCheck> {
        self.check_own_update();
        self.last_update_check()
    }

    /// [`plan_updates_allowing`](Self::plan_updates_allowing) from `check`.
    fn plan_from(&self, check: UpdateCheck, choice: &UpdateChoice<'_>, removals: &[String]) -> UpdateReview {
        let all = self.platform.sources();
        let mut unmatched = Vec::new();
        let chosen: Vec<&Update> = match choice {
            UpdateChoice::All => check
                .updates
                .iter()
                .filter(|update| {
                    all.iter().any(|source| {
                        source.info().id == update.source && source.updater().is_some_and(|u| u.in_update_all())
                    })
                })
                .collect(),
            UpdateChoice::Only(queries) => {
                let mut chosen: Vec<&Update> = Vec::new();
                for query in *queries {
                    let found: Vec<&Update> = check.updates.iter().filter(|update| names(update, query)).collect();
                    if found.is_empty() {
                        unmatched.push(query.clone());
                    }
                    for update in found {
                        if !chosen.contains(&update) {
                            chosen.push(update);
                        }
                    }
                }
                chosen
            }
        };

        let mut plans = Vec::new();
        let mut warnings = Vec::new();
        for source in all {
            let info = source.info();
            let mut updates: Vec<Update> = chosen
                .iter()
                .filter(|update| update.source == info.id)
                .map(|update| (*update).clone())
                .collect();
            let Some(updater) = source.updater().filter(|_| !updates.is_empty()) else {
                continue;
            };
            let context = ScanContext::new(all);
            let mut installed = match source.inventory(&self.host, &context) {
                Ok(installed) => installed,
                Err(e) => {
                    warnings.push(format!("could not read {}: {e}", info.label));
                    continue;
                }
            };
            if let Err(e) = read_holds(source.as_ref(), &self.host, &mut installed) {
                warnings.push(format!("could not read which {} are held: {}", info.label, e.reason()));
            }
            let held = |update: &Update| {
                installed
                    .iter()
                    .find(|package| package.id == update.id)
                    .and_then(|package| package.held.clone())
            };
            let mut held_named = Vec::new();
            for update in &updates {
                if let Some(how) = held(update) {
                    match choice {
                        UpdateChoice::All => {
                            warnings.push(format!("{} is held ({how}), so it is left out", update.name))
                        }
                        UpdateChoice::Only(_) => held_named.push(format!(
                            "{} is held ({how}); `housekeeper unhold {}:{}` releases it",
                            update.name, update.source, update.id
                        )),
                    }
                }
            }
            if matches!(choice, UpdateChoice::All) {
                updates.retain(|update| held(update).is_none());
                if updates.is_empty() {
                    continue;
                }
            }
            // Housekeeper's own release is fetched and installed from its file (D76); the rest is the tool's.
            let (own, tool_updates): (Vec<Update>, Vec<Update>) = updates
                .iter()
                .cloned()
                .partition(|update| update.origin.as_deref() == Some(OWN_ORIGIN));
            let mut plan = if tool_updates.is_empty() {
                UpdatePlan::new(&[], Vec::new())
            } else {
                match updater.plan(&self.host, &installed, &tool_updates) {
                    Ok(plan) => plan,
                    Err(e) => {
                        warnings.push(format!("could not plan the updates of {}: {e}", info.label));
                        continue;
                    }
                }
            };
            for update in &own {
                let planned = installed
                    .iter()
                    .find(|package| package.id == update.id)
                    .ok_or_else(|| format!("{} is not installed any more", update.name))
                    .and_then(|package| {
                        self.platform
                            .plan_own_update(&self.host, package, update)
                            .map_err(|e| e.reason())
                    });
                match planned {
                    Ok(mut own_plan) => {
                        plan.updates.append(&mut own_plan.updates);
                        plan.steps.append(&mut own_plan.steps);
                        plan.installs.append(&mut own_plan.installs);
                        plan.blockers.append(&mut own_plan.blockers);
                        plan.cautions.append(&mut own_plan.cautions);
                    }
                    Err(reason) => {
                        plan.updates.push(update.clone());
                        plan.blockers.push(format!("{}: {reason}", update.name));
                    }
                }
            }
            if plan.updates.is_empty() {
                continue;
            }
            plan.blockers.extend(held_named);
            if let Some(simulation) = &plan.simulation {
                let blockers = blockers(simulation, &installed);
                plan.blockers.extend(blockers);
            }
            let by_helper = plan.steps.iter().any(|step| {
                matches!(
                    step.action,
                    Action::UpgradePackages { .. } | Action::UpgradeSystem { .. }
                )
            });
            if by_helper && !removals.is_empty() {
                plan.allowed_removals = removals.to_vec();
                plan.cautions.push(format!(
                    "you allowed the update to remove {}, as the root helper said it would",
                    removals.join(", ")
                ));
                plan.blockers.extend(
                    installed
                        .iter()
                        .filter(|package| removals.contains(&package.id))
                        .filter_map(|package| {
                            let why = package.protected.as_ref()?;
                            Some(format!(
                                "it would remove {}, which is protected: {why}",
                                package.display_name()
                            ))
                        }),
                );
            }
            plans.push(SourcePlan { info, plan });
        }
        // Most tools leave a held package out of their own update lists, so a name without an update may be held.
        if !unmatched.is_empty() {
            let scan = self.scan(&Selection::All);
            for query in &unmatched {
                let held = scan.packages.iter().find_map(|package| {
                    let named =
                        package.key() == *query || package.id == *query || package.name.eq_ignore_ascii_case(query);
                    package.held.as_ref().filter(|_| named).map(|how| (package.key(), how))
                });
                if let Some((key, how)) = held {
                    warnings.push(format!(
                        "{query} is held ({how}), so its tool lists no update for it; `housekeeper unhold {key}` \
                         releases it"
                    ));
                }
            }
        }
        UpdateReview {
            check,
            plans,
            unmatched,
            warnings,
        }
    }

    /// Whether `reviewed` still describes the system (D37, D59): checking and planning the same updates again, with
    /// the same removals allowed, gives the same plans, the package manager's answers included. Only the sources of
    /// its plans are checked again, and that check is not stored. `Err` says what changed.
    pub fn updates_still_as_reviewed(&self, reviewed: &UpdateReview) -> Result<(), String> {
        let keys: Vec<String> = reviewed
            .plans
            .iter()
            .flat_map(|planned| &planned.plan.updates)
            .map(|update| format!("{}:{}", update.source, update.id))
            .collect();
        let mut allowed: Vec<String> = Vec::new();
        for removal in reviewed.plans.iter().flat_map(|planned| &planned.plan.allowed_removals) {
            if !allowed.contains(removal) {
                allowed.push(removal.clone());
            }
        }
        let only_own = !keys.is_empty()
            && reviewed
                .plans
                .iter()
                .flat_map(|planned| &planned.plan.updates)
                .all(|update| update.origin.as_deref() == Some(OWN_ORIGIN));
        let check = only_own.then(|| self.own_check_in_last()).flatten().unwrap_or_else(|| {
            self.check_sources(|info| reviewed.plans.iter().any(|planned| planned.info.id == info.id))
        });
        let now = self.plan_from(check, &UpdateChoice::Only(&keys), &allowed);
        if let Some(gone) = now.unmatched.first() {
            return Err(format!("{gone} has no update any more"));
        }
        for planned in &reviewed.plans {
            let label = &planned.info.label;
            let Some(again) = now.plans.iter().find(|again| again.info.id == planned.info.id) else {
                return Err(format!("{label} could not be planned again"));
            };
            let (then, plan) = (&planned.plan, &again.plan);
            if plan.updates != then.updates {
                return Err(format!("the updates of {label} changed"));
            }
            if plan.steps != then.steps
                || plan.simulation != then.simulation
                || plan.blockers != then.blockers
                || plan.allowed_removals != then.allowed_removals
            {
                return Err(format!(
                    "planning the updates of {label} again gives a different plan (what they take changed)"
                ));
            }
        }
        Ok(())
    }
}

/// Whether `query` names `update`: `source:id`, its id, or its name ignoring case.
pub(crate) fn names(update: &Update, query: &str) -> bool {
    query == format!("{}:{}", update.source, update.id) || query == update.id || update.name.eq_ignore_ascii_case(query)
}

/// Why `simulation` blocks its plan: the package manager refuses, or it would remove a protected package of
/// `installed`.
fn blockers(simulation: &UpdateSimulation, installed: &[Package]) -> Vec<String> {
    let refusals = simulation
        .refused
        .iter()
        .map(|refusal| format!("the package manager refuses: {refusal}"));
    let protected = installed
        .iter()
        .filter(|package| simulation.removes.contains(&package.id))
        .filter_map(|package| {
            let why = package.protected.as_ref()?;
            Some(format!(
                "it would remove {}, which is protected: {why}",
                package.display_name()
            ))
        });
    refusals.chain(protected).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remove::UpgradeTo;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::Fixture;
    use crate::update::Checked;

    fn stub(id: &'static str, names: &[&str], all: bool, simulation: Option<UpdateSimulation>) -> Stub {
        let packages: Vec<Package> = names
            .iter()
            .map(|name| {
                let mut package = package(id, name, None, &[]);
                if *name == "libc6" {
                    package.protected = Some("dpkg marks it Essential".into());
                }
                package
            })
            .collect();
        let updates = packages
            .iter()
            .filter(|package| package.name != "libc6")
            .map(|package| Update::of(package, "2.0"))
            .collect();
        Stub {
            id,
            packages,
            updates: Some(Checked {
                updates,
                ..Checked::default()
            }),
            in_update_all: all,
            update_simulation: simulation,
            ..Stub::default()
        }
    }

    fn planned(review: &UpdateReview) -> Vec<(&str, Vec<&str>)> {
        review
            .plans
            .iter()
            .map(|p| {
                let names = p.plan.updates.iter().map(|u| u.name.as_str()).collect();
                (p.info.id.as_str(), names)
            })
            .collect()
    }

    #[test]
    fn all_takes_the_sources_that_keep_holds_and_named_items_any_source() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                stub("apt", &["curl", "vim"], true, None),
                stub("npm", &["typescript"], false, None),
            ],
        );
        let all = hk.plan_updates(&UpdateChoice::All);
        assert_eq!(planned(&all), [("apt", vec!["curl", "vim"])]);

        let asked = [
            "typescript".to_string(),
            "npm:typescript".to_string(),
            "nothing-here".to_string(),
        ];
        let only = hk.plan_updates(&UpdateChoice::Only(&asked));
        assert_eq!(
            planned(&only),
            [("npm", vec!["typescript"])],
            "an item named twice is planned once"
        );
        assert_eq!(only.unmatched, ["nothing-here"]);
        assert_eq!(only.plans[0].plan.steps.len(), 1);
    }

    #[test]
    fn housekeepers_own_release_is_planned_beside_the_tools_updates_as_one_plan_of_its_source() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![stub("apt", &["curl", "housekeeper"], true, None)],
        );
        // The source's own check offers housekeeper 2.0; the release (9.9) is not asked about it twice.
        let check = hk.check_updates();
        let origins: Vec<_> = check
            .updates
            .iter()
            .map(|u| (u.name.as_str(), u.origin.as_deref()))
            .collect();
        assert_eq!(origins, [("curl", None), ("housekeeper", None)]);

        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![Stub {
                id: "apt",
                updates: Some(Checked {
                    updates: vec![Update::of(&package("apt", "curl", None, &[]), "2.0")],
                    ..Checked::default()
                }),
                packages: vec![
                    package("apt", "curl", None, &[]),
                    package("apt", "housekeeper", None, &[]),
                ],
                in_update_all: true,
                ..Stub::default()
            }],
        );
        let all = hk.plan_updates(&UpdateChoice::All);
        assert_eq!(
            planned(&all),
            [("apt", vec!["curl", "housekeeper"])],
            "one plan for the source"
        );
        let plan = &all.plans[0].plan;
        assert_eq!(plan.installs.len(), 1);
        assert_eq!(plan.installs[0].replacing, "housekeeper");
        assert!(
            plan.steps
                .iter()
                .any(|step| matches!(step.action, Action::Download { .. }))
        );

        let only = hk.plan_updates(&UpdateChoice::Only(&["housekeeper".to_string()]));
        assert_eq!(planned(&only), [("apt", vec!["housekeeper"])]);
        assert_eq!(
            only.plans[0].plan.steps.len(),
            1,
            "only the download: the tool is not asked"
        );
        assert_eq!(hk.updates_still_as_reviewed(&only), Ok(()));
    }

    /// A source holding `curl` (with an update from its tool) and `housekeeper` (with a release newer than it).
    fn holding_housekeeper() -> Stub {
        Stub {
            id: "apt",
            updates: Some(Checked {
                updates: vec![Update::of(&package("apt", "curl", None, &[]), "2.0")],
                ..Checked::default()
            }),
            packages: vec![package("apt", "curl", None, &[]), {
                let mut own = package("apt", "housekeeper", None, &[]);
                own.version = Some("1.0".into());
                own
            }],
            in_update_all: true,
            ..Stub::default()
        }
    }

    #[test]
    fn checking_housekeeper_alone_finds_its_release_and_changes_nothing_else_in_the_last_check() {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, "/usr/bin", vec![holding_housekeeper()]);

        let alone = hk.check_own_update();
        assert!(alone.found, "{alone:?}");
        assert_eq!(alone.installed.as_deref(), Some("1.0"));
        assert_eq!(alone.update.as_ref().map(|u| u.version.as_str()), Some("9.9"));
        assert_eq!(alone.error, None);
        assert_eq!(
            hk.last_update_check(),
            None,
            "a check of one package says nothing about the rest"
        );

        // A stored full check that lists another update the sources would not offer now, and an older Housekeeper entry.
        let mut stored = hk.check_updates();
        stored
            .updates
            .push(Update::of(&package("apt", "zzz-not-offered-now", None, &[]), "3.0"));
        for update in &mut stored.updates {
            if update.origin.as_deref() == Some(OWN_ORIGIN) {
                update.version = "8.0".into();
            }
        }
        hk.store_check(&stored).unwrap();
        hk.check_own_update();
        let after = hk.last_update_check().unwrap();
        let versions: Vec<_> = after
            .updates
            .iter()
            .map(|u| (u.name.as_str(), u.version.as_str()))
            .collect();
        assert!(
            versions.contains(&("zzz-not-offered-now", "3.0")),
            "the others are left as they were: {versions:?}"
        );
        assert!(
            versions.contains(&("housekeeper", "9.9")),
            "its own entry is brought up to date: {versions:?}"
        );
        assert!(!versions.contains(&("housekeeper", "8.0")), "{versions:?}");
        assert_eq!(after.checked_at, stored.checked_at, "the full check keeps its time");
    }

    #[test]
    fn a_housekeeper_that_is_in_no_source_that_holds_it_cannot_be_compared() {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, "/usr/bin", vec![stub("apt", &["curl"], true, None)]);
        let alone = hk.check_own_update();
        assert!(!alone.found, "{alone:?}");
        assert_eq!((alone.installed, alone.update, alone.error), (None, None, None));
    }

    #[test]
    fn updating_housekeeper_checks_its_release_without_asking_the_package_managers() {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, "/usr/bin", vec![holding_housekeeper()]);
        let mut stored = hk.check_updates();
        // Something a full check would drop (the source's tool offers no update for it), so that a full check is seen.
        stored
            .updates
            .push(Update::of(&package("apt", "zzz-not-offered-now", None, &[]), "3.0"));
        hk.store_check(&stored).unwrap();

        let only = hk.plan_updates(&UpdateChoice::Only(&["housekeeper".to_string()]));
        assert_eq!(planned(&only), [("apt", vec!["housekeeper"])]);
        assert!(
            hk.last_update_check()
                .unwrap()
                .updates
                .iter()
                .any(|u| u.name == "zzz-not-offered-now"),
            "no full check was made"
        );
        assert_eq!(hk.updates_still_as_reviewed(&only), Ok(()));

        // Something else named with it needs the tools: that is a full check.
        let both = hk.plan_updates(&UpdateChoice::Only(&["housekeeper".to_string(), "curl".to_string()]));
        assert_eq!(planned(&both), [("apt", vec!["curl", "housekeeper"])]);
        assert!(
            !hk.last_update_check()
                .unwrap()
                .updates
                .iter()
                .any(|u| u.name == "zzz-not-offered-now"),
            "a full check replaced the stored one"
        );
    }

    #[test]
    fn checking_a_review_again_asks_only_its_sources_and_keeps_the_last_full_check() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![
                stub("apt", &["curl"], true, None),
                stub("npm", &["typescript"], false, None),
            ],
        );
        let review = hk.plan_updates(&UpdateChoice::All);
        let full = hk.last_update_check().unwrap();
        assert_eq!(full.sources.len(), 2);
        assert_eq!(hk.updates_still_as_reviewed(&review), Ok(()));
        assert_eq!(
            hk.last_update_check(),
            Some(full),
            "the second check is not stored over the full one"
        );
        assert_eq!(hk.updaters().len(), 2);
        assert!(hk.updaters()[0].in_update_all && !hk.updaters()[1].in_update_all);
    }

    #[test]
    fn removals_the_user_allows_reach_plans_through_the_helper_but_never_a_protected_package() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![stub("apt", &["curl", "libc6", "libcurl-mini4"], true, None)],
        );
        let allowed = ["libcurl-mini4".to_string()];
        let review = hk.plan_updates_allowing(&UpdateChoice::All, &allowed);
        let plan = &review.plans[0].plan;
        assert_eq!(plan.allowed_removals, allowed);
        assert_eq!(plan.removals(), allowed, "the helper is told it may remove them");
        assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
        assert!(
            plan.cautions
                .iter()
                .any(|caution| caution.contains("you allowed the update to remove libcurl-mini4"))
        );
        assert_eq!(
            hk.updates_still_as_reviewed(&review),
            Ok(()),
            "checked again with the same removals"
        );

        let protected = hk.plan_updates_allowing(&UpdateChoice::All, &["libc6".to_string()]);
        assert_eq!(
            protected.plans[0].plan.blockers,
            ["it would remove libc6, which is protected: dpkg marks it Essential"]
        );
    }

    #[test]
    fn a_held_package_is_left_out_of_all_and_blocks_the_plan_when_named() {
        let fixture = Fixture::new();
        // The stub's check lists no update for libc6, as apt lists none for a package it holds.
        let mut apt = stub("apt", &["curl", "vim", "libc6"], true, None);
        apt.held = Some(vec![("vim", "held with apt-mark"), ("libc6", "held with apt-mark")]);
        let hk = housekeeper(&fixture, "/usr/bin", vec![apt]);

        let all = hk.plan_updates(&UpdateChoice::All);
        assert_eq!(planned(&all), [("apt", vec!["curl"])]);
        assert!(all.plans[0].plan.blockers.is_empty());
        assert_eq!(all.warnings, ["vim is held (held with apt-mark), so it is left out"]);

        let named = hk.plan_updates(&UpdateChoice::Only(&["vim".to_string()]));
        assert_eq!(
            named.plans[0].plan.blockers,
            ["vim is held (held with apt-mark); `housekeeper unhold apt:vim` releases it"]
        );

        let unlisted = hk.plan_updates(&UpdateChoice::Only(&["libc6".to_string()]));
        assert_eq!(unlisted.unmatched, ["libc6"]);
        assert_eq!(
            unlisted.warnings,
            [
                "libc6 is held (held with apt-mark), so its tool lists no update for it; `housekeeper unhold apt:libc6` \
              releases it"
            ]
        );
    }

    #[test]
    fn a_simulation_that_removes_a_protected_package_or_is_refused_blocks_the_plan() {
        let fixture = Fixture::new();
        let simulation = UpdateSimulation {
            by: "stub".into(),
            upgrades: vec![VersionChange::new("curl", Some("1.0".into()), "2.0")],
            removes: vec!["libc6".into()],
            refused: vec!["held broken packages".into()],
            ..UpdateSimulation::default()
        };
        let hk = housekeeper(
            &fixture,
            "/usr/bin",
            vec![stub("apt", &["curl", "libc6"], true, Some(simulation.clone()))],
        );
        let review = hk.plan_updates(&UpdateChoice::All);
        let plan = &review.plans[0].plan;
        assert_eq!(
            plan.blockers,
            [
                "the package manager refuses: held broken packages",
                "it would remove libc6, which is protected: dpkg marks it Essential",
            ]
        );
        assert_eq!(plan.simulation.as_ref(), Some(&simulation));
        assert_eq!(
            plan.steps[0],
            Step::upgrade_packages(
                "stub",
                vec![UpgradeTo {
                    package: "curl".into(),
                    version: "2.0".into()
                }],
                vec!["upgrade".into(), "curl".into()]
            )
        );
    }
}
