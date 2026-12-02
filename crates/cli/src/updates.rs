//! `housekeeper updates`: what can be updated, from every source that can tell (D57).

use std::io::{self, Write};

use housekeeper_core::history::unix_now;
use housekeeper_core::{CheckStatus, UpdateCheck};

use crate::count;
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

/// `just now`, `5 minutes ago`, `1 hour ago`, `3 days ago`.
fn ago(then: i64, now: i64) -> String {
    let seconds = (now - then).max(0);
    let (n, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    format!("{} ago", count(usize::try_from(n).unwrap_or(usize::MAX), unit))
}
