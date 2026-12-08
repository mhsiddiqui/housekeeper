//! `housekeeper env set/unset/fix`, `alias set/unset`, `path add/move/remove` and `undo`: the plan, for review.

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::history::Change;
use housekeeper_core::text::utc_timestamp;
use housekeeper_core::{Action, EnvReview, Finding, Step, Suggestion, UndoReview};

use crate::env::tilde;
use crate::show::{labelled, step_text};

/// The suggested fixes, each with its ID, what it found, the lines and the change that fixes it.
pub fn render_suggestions(suggestions: &[Suggestion], home: &Path, out: &mut impl Write) -> io::Result<()> {
    if suggestions.is_empty() {
        return writeln!(out, "No suggested fixes: nothing the startup files set looks amiss.");
    }
    for suggestion in suggestions {
        render_finding(suggestion, home, out)?;
        let fix = capitalized(&suggestion.review.change.title());
        if suggestion.review.blockers.is_empty() {
            labelled(out, "Fix", &fix)?;
        } else {
            let why = suggestion.review.blockers.join("; ");
            labelled(out, "Fix", &format!("{fix} (cannot be made now: {why})"))?;
        }
        writeln!(out)?;
    }
    writeln!(
        out,
        "`housekeeper env fix ID` shows a fix's plan and asks before changing anything."
    )
}

/// A suggested fix's ID, what it found, and the lines it is about.
pub fn render_finding(suggestion: &Suggestion, home: &Path, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "{}", suggestion.id)?;
    labelled(out, "Found", &found(&suggestion.finding, home))?;
    let lines: Vec<String> = suggestion
        .lines
        .iter()
        .map(|line| format!("{}:{}", tilde(&line.file.to_string_lossy(), home), line.line))
        .collect();
    labelled(out, "Lines", &lines.join(", "))
}

/// What a finding is, in words.
fn found(finding: &Finding, home: &Path) -> String {
    let folder = |folder: &Path| tilde(&folder.to_string_lossy(), home);
    match finding {
        Finding::BashOnly { name, alias } => format!(
            "only bash gets {}{name}; zsh, your shell, does not read the lines that set it",
            if *alias { "the alias " } else { "" }
        ),
        Finding::MenuLacks { name } => format!(
            "apps started from the menu (an IDE, an editor) do not get {name}, which development tools look for; \
             only shells set it"
        ),
        Finding::LibraryPath => "LD_LIBRARY_PATH is set for every program: each loads libraries from its folders \
                                 before the system's, which can break programs built for other versions; setting it \
                                 only for the program that needs it is safer"
            .into(),
        Finding::Repeated { folder: f } => format!(
            "{} is put on PATH again where an earlier copy already is, so it never counts",
            folder(f)
        ),
        Finding::Missing { folder: f, file: false } => format!("{} is on PATH but does not exist", folder(f)),
        Finding::Missing { folder: f, file: true } => {
            format!("{} is on PATH but is a file: PATH holds folders", folder(f))
        }
        Finding::Hides { name, program, runs } => format!(
            "the alias {name} hides {}: typing {name} runs {runs} instead (scripts still run the program)",
            program.display()
        ),
        Finding::Obsolete { name, command } => format!(
            "the alias {name} runs {command}, which GNU grep calls obsolescent (newer versions warn each time); `grep \
             {}` does the same",
            if command == "fgrep" { "-F" } else { "-E" }
        ),
        Finding::PlainSecret { name } => format!(
            "{name} looks like a secret and is written in plain text, where any program that reads the file, and any \
             copy of it, has it; the keyring keeps it encrypted"
        ),
    }
}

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
pub(crate) fn plan(steps: &[Step], cautions: &[String], blockers: &[String], out: &mut impl Write) -> io::Result<()> {
    let copies = steps.iter().any(|step| {
        matches!(
            step.action,
            Action::ReplaceFile { .. }
                | Action::EditLine { .. }
                | Action::AppendText { .. }
                | Action::RestoreFile { .. }
        )
    });
    let lines: Vec<String> = steps
        .iter()
        .map(step_text)
        .chain(copies.then(|| {
            "each step that changes a file keeps a copy of it first, which `housekeeper undo` puts back".into()
        }))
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

pub(crate) fn dry(dry_run: bool, out: &mut impl Write) -> io::Result<()> {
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
