//! `housekeeper updates`: what can be updated, from every source that can tell (D57); `housekeeper update`: how
//! chosen updates would be installed (D58), before installing them (D59); and `housekeeper notes`: what is new in one
//! (D61).

use std::io::{self, Write};

use housekeeper_core::history::unix_now;
use housekeeper_core::{CheckStatus, NotesLookup, Update, UpdateCheck, UpdatePlan, UpdateReview, VersionChange};

use crate::count;
use crate::inspect::some;
use crate::show::step_text;
use crate::table::Table;

/// The updates as a table on `out`, or a sentence when there are none; on `err`, how each source's check went, how
/// old the repository data it compared against is, and `checked` (how long ago the check was made) when it is not new.
pub fn render(check: &UpdateCheck, stored: bool, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
    let now = unix_now();
    if check.updates.is_empty() {
        writeln!(out, "No updates found.")?;
    } else {
        let mut table = Table::new(["NAME", "INSTALLED", "AVAILABLE", "SOURCE", "FROM", "NOTE"]);
        for update in &check.updates {
            table.row([
                update.name.clone(),
                update.installed.clone().unwrap_or_default(),
                update.version.clone(),
                update.source.to_string(),
                update.origin.clone().unwrap_or_default(),
                if update.security { "security fix" } else { "" }.to_string(),
            ]);
        }
        table.write(out)?;
    }

    writeln!(err)?;
    for report in &check.sources {
        let label = &report.info.label;
        match &report.status {
            CheckStatus::Ok {
                updates,
                data_from,
                warnings,
            } => {
                let data = match data_from {
                    Some(at) => format!("repository data from {}", ago(*at, now)),
                    None => "repository data of unknown age".to_string(),
                };
                writeln!(err, "{label}: {}, against {data}.", count(*updates, "update"))?;
                for warning in warnings {
                    writeln!(err, "warning: {label}: {warning}")?;
                }
            }
            CheckStatus::Failed { error } => writeln!(err, "warning: could not check {label}: {error}")?,
        }
    }
    if check.sources.is_empty() {
        writeln!(err, "No source on this system can tell about updates yet.")?;
    }
    match check.updates.iter().filter(|update| update.security).count() {
        0 => {}
        1 => writeln!(err, "1 update fixes a security problem.")?,
        n => writeln!(err, "{n} updates fix security problems.")?,
    }
    if stored {
        writeln!(
            err,
            "Checked {}; `housekeeper updates` checks again.",
            ago(check.checked_at, now)
        )?;
    }
    for warning in &check.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// Each source's plan: the updates it is for, its steps, what the package manager says it takes, then what to know and
/// what blocks it. Problems with the check and the planning go to `err`. A dry run ends by saying nothing was changed.
pub fn render_plans(
    review: &UpdateReview,
    dry_run: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<()> {
    for (n, planned) in review.plans.iter().enumerate() {
        if n > 0 {
            writeln!(out)?;
        }
        let plan = &planned.plan;
        writeln!(out, "{}: {}", planned.info.label, count(plan.updates.len(), "update"))?;
        let mut table = Table::new(["  NAME", "INSTALLED", "AVAILABLE", "NOTE"]);
        for update in &plan.updates {
            table.row([
                format!("  {}", update.name),
                update.installed.clone().unwrap_or_default(),
                update.version.clone(),
                if update.security { "security fix" } else { "" }.to_string(),
            ]);
        }
        table.write(out)?;
        for line in plan_lines(plan) {
            writeln!(out, "  {line}")?;
        }
    }
    for report in &review.check.sources {
        let label = &report.info.label;
        match &report.status {
            CheckStatus::Ok { warnings, .. } => {
                for warning in warnings {
                    writeln!(err, "warning: {label}: {warning}")?;
                }
            }
            CheckStatus::Failed { error } => writeln!(err, "warning: could not check {label}: {error}")?,
        }
    }
    for warning in review.check.warnings.iter().chain(&review.warnings) {
        writeln!(err, "warning: {warning}")?;
    }
    for item in &review.unmatched {
        writeln!(err, "{item}: no update found")?;
    }
    if review.plans.is_empty() && review.unmatched.is_empty() {
        writeln!(out, "No updates to plan.")?;
    }
    if dry_run {
        writeln!(out)?;
        writeln!(out, "Nothing was changed: this is a dry run.")?;
    }
    Ok(())
}

/// The update `query` named and its release notes on `out`; on `err`, why there are none, which updates the query
/// names, or that none has that name.
pub fn render_notes(found: &NotesLookup, query: &str, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
    match found {
        NotesLookup::Update { update, notes, error } => {
            writeln!(out, "{}", heading(update))?;
            match (notes, error) {
                (Some(notes), _) => writeln!(out, "From {}:\n\n{}", notes.from, notes.text)?,
                (None, Some(error)) => writeln!(err, "housekeeper: could not read what is new: {error}")?,
                (None, None) => writeln!(
                    err,
                    "housekeeper: no release notes for this update where {} keeps them.",
                    update.source
                )?,
            }
        }
        NotesLookup::Several { updates } => {
            writeln!(
                err,
                "housekeeper: \"{query}\" names several updates; name one by `source:id`:"
            )?;
            for update in updates {
                writeln!(err, "  {}:{}  {}", update.source, update.id, heading(update))?;
            }
        }
        NotesLookup::None => writeln!(
            err,
            "housekeeper: no update named \"{query}\" in the last check; `housekeeper updates` checks again."
        )?,
    }
    Ok(())
}

/// `name installed → available (source)`.
fn heading(update: &Update) -> String {
    let installed = update
        .installed
        .as_deref()
        .map(|v| format!("{v} → "))
        .unwrap_or_default();
    format!("{} {installed}{} ({})", update.name, update.version, update.source)
}

/// The steps, then what the package manager says, then whether a restart is needed, what to know and what blocks it.
fn plan_lines(plan: &UpdatePlan) -> Vec<String> {
    let mut lines: Vec<String> = plan.steps.iter().map(step_text).collect();
    lines.extend(plan.installs.iter().map(|after| {
        format!(
            "then: install {} in place of {}, after showing its plan",
            after.file.display(),
            after.replacing
        )
    }));
    // A refusal is listed with the blockers.
    if let Some(simulation) = plan.simulation.as_ref().filter(|s| s.refused.is_empty()) {
        lines.push(format!("checked with {}:", simulation.by));
        if simulation.upgrades.is_empty() && simulation.installs.is_empty() && simulation.removes.is_empty() {
            lines.push("  nothing would change".into());
        }
        let named = |changes: &[VersionChange]| changes.iter().map(ToString::to_string).collect::<Vec<_>>();
        if !simulation.upgrades.is_empty() {
            lines.push(format!("  updates {}", some(&named(&simulation.upgrades), "package")));
        }
        if !simulation.installs.is_empty() {
            lines.push(format!("  installs {}", some(&named(&simulation.installs), "package")));
        }
        if !simulation.removes.is_empty() {
            lines.push(format!("  removes {}", some(&simulation.removes, "package")));
        }
    }
    if plan.restart {
        lines.push("takes effect after a restart".into());
    }
    lines.extend(plan.cautions.iter().map(|caution| format!("note: {caution}")));
    lines.extend(plan.blockers.iter().map(|blocker| format!("blocked: {blocker}")));
    lines
}

/// `just now`, `5 minutes ago`, `1 hour ago`, `3 days ago`.
pub fn ago(then: i64, now: i64) -> String {
    let seconds = (now - then).max(0);
    let (n, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    format!("{} ago", count(usize::try_from(n).unwrap_or(usize::MAX), unit))
}
