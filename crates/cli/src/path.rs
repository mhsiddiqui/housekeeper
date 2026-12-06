//! Text output of `housekeeper path` and `housekeeper which`.

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::{Environment, Location, Reader, Sets, ShellPath, Uncertainty, Which};

use crate::env::{added_by, location, readers, tilde, written};
use crate::table::Table;
use crate::who;

/// What a reader is called in headings.
pub fn reader_name(reader: Reader) -> &'static str {
    match reader {
        Reader::BashLogin => "a login bash",
        Reader::BashInteractive => "bash in a terminal",
        Reader::ZshLogin => "a login zsh",
        Reader::ZshInteractive => "zsh in a terminal",
        Reader::ShLogin => "a login sh",
        Reader::Fish => "fish",
        Reader::Menu => "apps started from the menu",
    }
}

/// The running `PATH` beside the one `shell` works out from its files: for the menu apps, what their session gives
/// them now; for a shell, Housekeeper's own (the terminal it runs in). Each folder of either names the line that adds
/// it and what to know about it.
pub fn render_path(environment: &Environment, shell: &ShellPath, home: &Path, out: &mut impl Write) -> io::Result<()> {
    let session = environment.session.as_ref();
    let (title, running) = if shell.reader == Reader::Menu {
        (
            "PATH apps started from the menu get now",
            session.and_then(|session| session.menu_path.as_deref()),
        )
    } else {
        (
            "PATH of this session (the terminal Housekeeper runs in)",
            session.map(|session| session.path.as_slice()),
        )
    };
    if let Some(running) = running {
        let mut table = Table::new(["#", "FOLDER", "SET IN", "NOTE", "ADDED BY"]);
        for (index, folder) in running.iter().enumerate() {
            let origin = environment
                .paths
                .iter()
                .filter(|path| path.reader == shell.reader)
                .chain(environment.paths.iter().filter(|path| path.reader != shell.reader))
                .flat_map(|path| &path.folders)
                .find(|worked| worked.folder == folder.folder);
            let notes = notes(&[
                (!folder.exists, "no such folder".into()),
                (folder.same_as.is_some(), repeat(folder.same_as)),
                (!folder.from_files, "added by no line read".into()),
                (origin.is_some_and(|o| o.conditional), "conditional".into()),
            ]);
            let from = origin.map(|o| o.from.as_ref());
            table.row([
                (index + 1).to_string(),
                tilde(&folder.folder.to_string_lossy(), home),
                set_in(from, home),
                notes,
                from.flatten().map(|at| added(environment, at)).unwrap_or_default(),
            ]);
        }
        writeln!(out, "{title}")?;
        out.write_all(&written(&table)?)?;
        writeln!(out)?;
    }

    let in_running = |folder: &Path| running.is_none_or(|running| running.iter().any(|r| r.folder == folder));
    let mut table = Table::new(["#", "FOLDER", "SET IN", "NOTE", "ADDED BY"]);
    for (index, folder) in shell.folders.iter().enumerate() {
        let notes = notes(&[
            (folder.conditional, "conditional".into()),
            (!folder.exists, "no such folder".into()),
            (folder.same_as.is_some(), repeat(folder.same_as)),
            (!in_running(&folder.folder), "not in this session".into()),
        ]);
        table.row([
            (index + 1).to_string(),
            tilde(&folder.folder.to_string_lossy(), home),
            set_in(Some(folder.from.as_ref()), home),
            notes,
            folder
                .from
                .as_ref()
                .map(|at| added(environment, at))
                .unwrap_or_default(),
        ]);
    }
    writeln!(
        out,
        "PATH of {}, worked out from its startup files",
        reader_name(shell.reader)
    )?;
    out.write_all(&written(&table)?)?;
    if !shell.uncertain.is_empty() {
        writeln!(out)?;
        writeln!(out, "These lines may change it too; only running them would tell how:")?;
        let mut table = Table::new(["SET IN", "LINE", "WHY"]);
        for uncertain in &shell.uncertain {
            let why = match uncertain.why {
                Uncertainty::Computed => "sets PATH to what only running it tells",
                Uncertainty::Function => "in a function, which changes PATH when called",
                Uncertainty::Command => "runs a command that may change anything",
            };
            let text = environment
                .settings
                .iter()
                .find(|setting| setting.location == uncertain.location)
                .and_then(|setting| setting.text.clone())
                .unwrap_or_default();
            table.row([location(&uncertain.location, home), text, why.to_string()]);
        }
        out.write_all(&written(&table)?)?;
    }
    Ok(())
}

/// Where a folder comes from (`None`: no worked-out `PATH` has it): a line, or the `PATH` a login starts with.
fn set_in(from: Option<Option<&Location>>, home: &Path) -> String {
    match from {
        Some(Some(at)) => location(at, home),
        Some(None) => "where a login starts".into(),
        None => String::new(),
    }
}

/// The notes that apply, comma-separated.
fn notes(notes: &[(bool, String)]) -> String {
    notes
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, note)| note.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `same folder as #3: never used`, for a folder that comes again (`same_as` counts from 0).
fn repeat(same_as: Option<usize>) -> String {
    same_as.map_or_else(String::new, |first| {
        format!("same folder as #{}: never used", first + 1)
    })
}

/// Who added the `PATH` change at `at`.
fn added(environment: &Environment, at: &Location) -> String {
    environment
        .settings
        .iter()
        .find(|setting| setting.location == *at && matches!(setting.sets, Sets::Path { .. }))
        .and_then(|setting| setting.added_by.as_ref())
        .map(added_by)
        .unwrap_or_default()
}

/// The aliases of the name, then the program that runs and the ones hidden behind it, as `who` shows them.
pub fn render_which(which: &Which, home: &Path, out: &mut impl Write) -> io::Result<()> {
    for alias in &which.aliases {
        if let Sets::Alias { value, .. } = &alias.sets {
            let condition = if alias.conditional { ", conditional" } else { "" };
            writeln!(
                out,
                "Alias:   {value}  (in {}; {}{condition})",
                readers(&alias.seen_by),
                location(&alias.location, home)
            )?;
        }
    }
    who::render(&which.programs, out)
}
