//! `housekeeper env set/unset`, `alias set/unset`, `path add/move/remove` and `undo`: the plan, for review.

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::history::Change;
use housekeeper_core::text::utc_timestamp;
use housekeeper_core::{EnvReview, Step, UndoReview};

use crate::env::tilde;
use crate::show::{labelled, step_text};

/// The change, the lines it writes, replaces or takes out file by file, and the plan; with `dry_run` it ends by
/// saying nothing was changed.
pub fn render_review(review: &EnvReview, dry_run: bool, home: &Path, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "{}", capitalized(&review.change.title()))?;
    let mut heading = None;
    for line in &review.lines {
        if heading != Some((&line.file, line.line)) {
            heading = Some((&line.file, line.line));
            let file = tilde(&line.file.to_string_lossy(), home);
            writeln!(out)?;
            match line.line {
                Some(number) => writeln!(out, "{file}:{number}")?,
                None => writeln!(out, "{file}")?,
            }
        }
        if let Some(old) = &line.old {
            writeln!(out, "  - {old}")?;
        }
        if let Some(new) = &line.new {
            writeln!(out, "  + {new}")?;
        }
    }
    writeln!(out)?;
    plan(&review.steps, &review.cautions, &review.blockers, out)?;
    dry(dry_run, out)
}

/// The change to undo, and the plan that puts its files back; with `dry_run` it ends by saying nothing was changed.
pub fn render_undo(review: &UndoReview, dry_run: bool, out: &mut impl Write) -> io::Result<()> {
    let entry = &review.entry;
    let what = match entry.change {
        Change::Undo => format!("undoing \"{}\"", entry.title),
        _ => entry.title.clone(),
    };
    writeln!(
        out,
        "Undo change {}, {what} ({} UTC)",
        review.number,
        utc_timestamp(entry.at)[..16].replace('T', " ")
    )?;
    writeln!(out)?;
    plan(&review.steps, &[], &review.blockers, out)?;
    dry(dry_run, out)
}

/// The steps, what to know and what blocks them.
fn plan(steps: &[Step], cautions: &[String], blockers: &[String], out: &mut impl Write) -> io::Result<()> {
    let lines: Vec<String> = steps
        .iter()
        .map(step_text)
        .chain(
            (!steps.is_empty())
                .then(|| "each step keeps a copy of its file first, which `housekeeper undo` puts back".into()),
        )
        .chain(cautions.iter().map(|caution| format!("note: {caution}")))
        .chain(blockers.iter().map(|blocker| format!("blocked: {blocker}")))
        .collect();
    if lines.is_empty() {
        return labelled(out, "Plan", "nothing to change");
    }
    for (n, text) in lines.iter().enumerate() {
        labelled(out, if n == 0 { "Plan" } else { "" }, text)?;
    }
    Ok(())
}

fn dry(dry_run: bool, out: &mut impl Write) -> io::Result<()> {
    if dry_run {
        writeln!(out)?;
        writeln!(out, "Nothing was changed: this is a dry run.")?;
    }
    Ok(())
}

/// `Set JAVA_HOME to /opt/jdk`.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
