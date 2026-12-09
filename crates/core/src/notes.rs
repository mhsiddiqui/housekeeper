//! What's new before updating (decision D61): an update's release notes, from where its source keeps them, as plain
//! text that front ends show as it is (D9).

use serde::{Deserialize, Serialize};

use crate::inventory::Housekeeper;
use crate::source::ScanContext;
use crate::update::{OWN_ORIGIN, ReleaseNotes, Update};
use crate::update_plan::names;

/// Most characters of release notes kept; longer ones are cut, saying so.
pub const NOTES_LIMIT: usize = 64 * 1024;

/// What `Housekeeper::release_notes` found for a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "found", rename_all = "kebab-case")]
pub enum NotesLookup {
    /// The one update the query names, and its notes; neither notes nor an error when its source keeps none.
    Update {
        update: Update,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes: Option<ReleaseNotes>,
        /// Why the notes could not be read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// The query names several updates; pick one by `source:id`.
    Several { updates: Vec<Update> },
    /// No update has that name.
    None,
}

impl Housekeeper {
    /// What is new in the update `query` names (`source:id`, its id, or its name ignoring case): the last check's
    /// update (a fresh check when there was none), with the notes its source keeps (D61). The text is made plain:
    /// control characters, which a terminal would act on, are dropped, and it is cut at [`NOTES_LIMIT`].
    pub fn release_notes(&self, query: &str) -> NotesLookup {
        let check = self.last_update_check().unwrap_or_else(|| self.check_updates());
        let mut found: Vec<Update> = check
            .updates
            .into_iter()
            .filter(|update| names(update, query))
            .collect();
        if found.len() > 1 {
            return NotesLookup::Several { updates: found };
        }
        let Some(update) = found.pop() else {
            return NotesLookup::None;
        };
        let all = self.platform.sources();
        let notes = if update.origin.as_deref() == Some(OWN_ORIGIN) {
            self.platform.own_notes(&self.host, &update).map_err(|e| e.reason())
        } else {
            match all.iter().find(|source| source.info().id == update.source) {
                None => Err(format!("{} is not a source of this system", update.source)),
                Some(source) => match source.updater() {
                    None => Ok(None),
                    Some(updater) => source
                        .inventory(&self.host, &ScanContext::new(all))
                        .and_then(
                            |installed| match installed.iter().find(|package| package.id == update.id) {
                                Some(package) => updater.notes(&self.host, package, &update),
                                None => Ok(None),
                            },
                        )
                        .map_err(|e| e.reason()),
                },
            }
        };
        let (notes, error) = match notes {
            Ok(notes) => (
                notes.map(|notes| ReleaseNotes {
                    from: notes.from,
                    text: plain(&notes.text),
                }),
                None,
            ),
            Err(error) => (None, Some(error)),
        };
        NotesLookup::Update { update, notes, error }
    }
}

/// `text` without control characters but line breaks and tabs, without trailing spaces and surrounding blank lines,
/// and cut at [`NOTES_LIMIT`] characters.
fn plain(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let lines: Vec<&str> = cleaned.lines().map(str::trim_end).collect();
    let text = lines.join("\n").trim_matches('\n').to_string();
    if text.chars().count() <= NOTES_LIMIT {
        return text;
    }
    let cut: String = text.chars().take(NOTES_LIMIT).collect();
    format!("{cut}\n…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Package;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::Fixture;
    use crate::update::Checked;

    #[test]
    fn notes_lose_what_a_terminal_would_act_on_and_long_ones_are_cut() {
        assert_eq!(
            plain("\n\nFixed \u{1b}[31mred\u{1b}[0m text\r\n\tand a bell\u{7}   \n\n"),
            "Fixed [31mred[0m text\n\tand a bell"
        );
        let long = "x".repeat(NOTES_LIMIT + 10);
        assert!(plain(&long).ends_with("x\n…"));
        assert_eq!(plain(&long).chars().count(), NOTES_LIMIT + 2);
    }

    #[test]
    fn a_name_finds_its_update_and_a_source_without_notes_has_none() {
        let fixture = Fixture::new();
        let tool: Package = package("stub", "tool", None, &[]);
        let stub = Stub {
            id: "stub",
            updates: Some(Checked {
                updates: vec![Update::of(&tool, "2.0")],
                ..Checked::default()
            }),
            packages: vec![tool],
            ..Stub::default()
        };
        let hk = housekeeper(&fixture, "/usr/bin", vec![stub]);
        match hk.release_notes("Tool") {
            NotesLookup::Update { update, notes, error } => {
                assert_eq!(update.version, "2.0");
                assert_eq!((notes, error), (None, None));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(hk.release_notes("nothing"), NotesLookup::None);
    }
}
