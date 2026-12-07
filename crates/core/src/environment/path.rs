//! Each shell's `PATH`, worked out from its startup files in order, and the running session's beside it (D64).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Location, Reader, Sets, Setting, is_secret};
use crate::host::Host;
use crate::source::SourceError;

/// One shell's `PATH` (or the menu apps'), worked out from its startup files in the order it reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellPath {
    pub reader: Reader,
    /// In order: a command runs from the first folder that has it.
    pub folders: Vec<PathFolder>,
    /// Lines that may also change it in a way only running them would tell; when there are any, `folders` is
    /// partial.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncertain: Vec<Uncertain>,
}

/// A folder of a worked-out `PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathFolder {
    pub folder: PathBuf,
    /// The line that puts it there; `None` for the `PATH` a login starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Location>,
    /// The line runs only under a condition.
    pub conditional: bool,
    /// It is a folder that exists.
    pub exists: bool,
    /// Where the same folder comes earlier in the list (its index), so this one never counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<usize>,
    /// The line itself runs under a condition, besides any its file was loaded under: `conditional` without this
    /// holds whenever its file is read.
    #[serde(skip)]
    pub(super) own_condition: bool,
}

/// A line that may change `PATH` in a way only running it would tell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uncertain {
    pub location: Location,
    pub why: Uncertainty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Uncertainty {
    /// It sets `PATH` to something only running it tells (`$(…)`, a variable no file sets).
    Computed,
    /// It is in a function, which changes `PATH` when it is called.
    Function,
    /// It runs a command that may set anything (`eval "$(pyenv init -)"`).
    Command,
}

/// The environment the running session has, beside what the files set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Housekeeper's own environment: what the terminal or the session that started it has, by name.
    pub here: Vec<SessionVariable>,
    /// What apps started from the menu get now, by name; `None` when the session manager could not tell.
    pub menu: Option<Vec<SessionVariable>>,
    /// Housekeeper's own `PATH`, in order.
    pub path: Vec<SessionFolder>,
    /// The menu apps' `PATH` now, in order.
    pub menu_path: Option<Vec<SessionFolder>>,
}

/// A variable of the running session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionVariable {
    pub name: String,
    /// `None` when its name says it holds a secret (D65).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// A startup file that was read sets it.
    pub from_files: bool,
}

/// A folder of the running session's `PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFolder {
    pub folder: PathBuf,
    /// It is a folder that exists.
    pub exists: bool,
    /// Where the same folder comes earlier in the list (its index), so this one never counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<usize>,
    /// The `PATH` worked out for a shell or for the menu apps has it.
    pub from_files: bool,
}

/// What a reader's line does to `PATH`, in the order the reader meets it.
pub(super) enum PathEvent {
    Change {
        before: Vec<PathBuf>,
        after: Vec<PathBuf>,
        replaces: bool,
        location: Location,
        conditional: bool,
        own_condition: bool,
    },
    Uncertain(Uncertain),
}

impl PathEvent {
    /// The event for a `PATH` setting found at `location` (`None`: computed), or for a line in a function; it runs
    /// under a condition of its own line (`own_condition`), or of its file's loading too (`conditional`).
    pub(super) fn of(
        sets: Option<&Sets>,
        location: &Location,
        (conditional, own_condition): (bool, bool),
        in_function: bool,
    ) -> Self {
        let uncertain = |why| {
            Self::Uncertain(Uncertain {
                location: location.clone(),
                why,
            })
        };
        match sets {
            _ if in_function => uncertain(Uncertainty::Function),
            Some(Sets::Path {
                before,
                after,
                replaces,
            }) => Self::Change {
                before: before.clone(),
                after: after.clone(),
                replaces: *replaces,
                location: location.clone(),
                conditional,
                own_condition,
            },
            _ => uncertain(Uncertainty::Computed),
        }
    }
}

/// Each reader's `PATH`: a login (and the menu apps) starts from `login`, a terminal's shell from what the menu apps
/// get, since the session started it; then the reader's changes apply in order.
pub(super) fn work_out(host: &Host, login: &[PathBuf], visits: Vec<(Reader, Vec<PathEvent>)>) -> Vec<ShellPath> {
    let start: Vec<PathFolder> = login
        .iter()
        .map(|folder| PathFolder {
            folder: folder.clone(),
            from: None,
            conditional: false,
            exists: false,
            same_as: None,
            own_condition: false,
        })
        .collect();
    let menu = visits
        .iter()
        .find(|(reader, _)| *reader == Reader::Menu)
        .map(|(_, events)| apply(start.clone(), events).0);
    visits
        .into_iter()
        .map(|(reader, events)| {
            let begin = match (reader, &menu) {
                (Reader::BashInteractive | Reader::ZshInteractive, Some(menu)) => menu.clone(),
                _ => start.clone(),
            };
            let (mut folders, uncertain) = apply(begin, &events);
            let mut seen = HashMap::new();
            for (index, folder) in folders.iter_mut().enumerate() {
                folder.exists = host.is_dir(&folder.folder);
                folder.same_as = earlier(&mut seen, host.canonical(&folder.folder), index);
            }
            ShellPath {
                reader,
                folders,
                uncertain,
            }
        })
        .collect()
}

fn apply(mut folders: Vec<PathFolder>, events: &[PathEvent]) -> (Vec<PathFolder>, Vec<Uncertain>) {
    let mut uncertain = Vec::new();
    for event in events {
        match event {
            PathEvent::Change {
                before,
                after,
                replaces,
                location,
                conditional,
                own_condition,
            } => {
                let made = |list: &[PathBuf]| {
                    list.iter()
                        .map(|folder| PathFolder {
                            folder: folder.clone(),
                            from: Some(location.clone()),
                            conditional: *conditional,
                            exists: false,
                            same_as: None,
                            own_condition: *own_condition,
                        })
                        .collect::<Vec<_>>()
                };
                let old = if *replaces { Vec::new() } else { folders };
                folders = made(before).into_iter().chain(old).chain(made(after)).collect();
            }
            // Two commands on one line (`… || eval …`) are one line to look at.
            PathEvent::Uncertain(found) if uncertain.iter().any(|u: &Uncertain| u.location == found.location) => {}
            PathEvent::Uncertain(found) => uncertain.push(found.clone()),
        }
    }
    (folders, uncertain)
}

/// The index `folder` (canonical) first had, recording `index` when this is the first time.
fn earlier(seen: &mut HashMap<PathBuf, usize>, folder: PathBuf, index: usize) -> Option<usize> {
    match seen.entry(folder) {
        Entry::Occupied(first) => Some(*first.get()),
        Entry::Vacant(slot) => {
            slot.insert(index);
            None
        }
    }
}

/// The lines whose copy of the folder `real` (canonical) comes, in every worked-out `PATH` that has it, after an
/// earlier copy that is there whenever it is: one no condition guards, or one from the same file whose own line has
/// no condition (a file is read once, so both hang on its loading). Taking it out of them leaves each `PATH` finding
/// the same programs.
pub(super) fn repeats(paths: &[ShellPath], host: &Host, real: &Path) -> Vec<Location> {
    let mut lines: Vec<(&Location, bool)> = Vec::new();
    for path in paths {
        for folder in &path.folders {
            let Some(from) = &folder.from else {
                continue;
            };
            if host.canonical(&folder.folder) != real {
                continue;
            }
            let repeat = folder
                .same_as
                .and_then(|first| path.folders.get(first))
                .is_some_and(|first| {
                    !first.conditional
                        || (!first.own_condition && first.from.as_ref().is_some_and(|f| f.file == from.file))
                });
            match lines.iter_mut().find(|(line, _)| *line == from) {
                Some((_, every)) => *every &= repeat,
                None => lines.push((from, repeat)),
            }
        }
    }
    lines
        .into_iter()
        .filter(|(_, every)| *every)
        .map(|(line, _)| line.clone())
        .collect()
}

/// The session's environment: Housekeeper's own, and what the session manager says the menu apps get (`menu`), each
/// variable marked when a startup file sets it, each `PATH` folder when a worked-out `PATH` has it.
pub(super) fn session(
    host: &Host,
    menu: Option<Result<Vec<(String, String)>, SourceError>>,
    settings: &[Setting],
    paths: &[ShellPath],
    warnings: &mut Vec<String>,
) -> Session {
    let set: HashSet<&str> = settings
        .iter()
        .filter_map(|setting| match &setting.sets {
            Sets::Variable { name, .. } => Some(name.as_str()),
            Sets::Path { .. } => Some("PATH"),
            _ => None,
        })
        .collect();
    let variables = |vars: Vec<(String, String)>| {
        let mut vars: Vec<SessionVariable> = vars
            .into_iter()
            .map(|(name, value)| {
                let secret = is_secret(&name);
                SessionVariable {
                    from_files: set.contains(name.as_str()),
                    value: (!secret).then_some(value),
                    secret,
                    name,
                }
            })
            .collect();
        vars.sort_by(|a, b| a.name.cmp(&b.name));
        vars
    };
    let worked_out: HashSet<PathBuf> = paths
        .iter()
        .flat_map(|path| &path.folders)
        .map(|folder| host.canonical(&folder.folder))
        .collect();
    let folders = |value: &str| {
        let mut seen = HashMap::new();
        value
            .split(':')
            .filter(|folder| !folder.is_empty())
            .enumerate()
            .map(|(index, folder)| {
                let canonical = host.canonical(folder);
                SessionFolder {
                    folder: PathBuf::from(folder),
                    exists: host.is_dir(folder),
                    from_files: worked_out.contains(&canonical),
                    same_as: earlier(&mut seen, canonical, index),
                }
            })
            .collect::<Vec<_>>()
    };
    let menu = match menu {
        None => None,
        Some(Ok(vars)) => Some(vars),
        Some(Err(error)) => {
            warnings.push(format!("could not tell what apps started from the menu get: {error}"));
            None
        }
    };
    let menu_path = menu.as_ref().map(|vars| {
        vars.iter()
            .find(|(name, _)| name == "PATH")
            .map(|(_, value)| folders(value))
            .unwrap_or_default()
    });
    Session {
        here: variables(
            host.vars()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        ),
        menu: menu.map(variables),
        path: folders(host.var("PATH").unwrap_or_default()),
        menu_path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeRunner, Fixture};

    #[test]
    fn the_sessions_folders_and_variables_are_marked_against_the_files_and_secrets_hidden() {
        let fixture = Fixture::new();
        fixture.dir("/usr/bin").dir("/home/user/odd");
        let host = fixture.host_with_vars(
            FakeRunner::new(),
            &[
                ("PATH", "/usr/bin:/home/user/odd:/gone:/usr/bin"),
                ("EDITOR", "vim"),
                ("GH_TOKEN", "ghp_x"),
            ],
        );
        let paths = [ShellPath {
            reader: Reader::BashInteractive,
            folders: vec![PathFolder {
                folder: PathBuf::from("/usr/bin"),
                from: None,
                conditional: false,
                exists: true,
                same_as: None,
                own_condition: false,
            }],
            uncertain: Vec::new(),
        }];
        let editor = Setting {
            sets: Sets::Variable {
                name: "EDITOR".into(),
                value: Some("vim".into()),
                secret: false,
            },
            location: Location {
                file: PathBuf::from("/home/user/.bashrc"),
                line: 1,
            },
            text: None,
            seen_by: vec![Reader::BashInteractive],
            conditional: false,
            computed: false,
            loaded_from: Vec::new(),
            added_by: None,
        };
        let menu = Some(Ok(vec![
            ("PATH".to_string(), "/gone".to_string()),
            ("API_KEY".to_string(), "k".to_string()),
        ]));
        let mut warnings = Vec::new();
        let session = session(&host, menu, &[editor], &paths, &mut warnings);

        let folders: Vec<(&str, bool, Option<usize>, bool)> = session
            .path
            .iter()
            .map(|f| (f.folder.to_str().unwrap(), f.exists, f.same_as, f.from_files))
            .collect();
        assert_eq!(
            folders,
            [
                ("/usr/bin", true, None, true),
                ("/home/user/odd", true, None, false),
                ("/gone", false, None, false),
                ("/usr/bin", true, Some(0), true),
            ]
        );
        let here: Vec<(&str, Option<&str>, bool)> = session
            .here
            .iter()
            .map(|v| (v.name.as_str(), v.value.as_deref(), v.from_files))
            .collect();
        assert_eq!(
            here,
            [
                ("EDITOR", Some("vim"), true),
                ("GH_TOKEN", None, false),
                ("HOME", Some("/home/user"), false),
                ("PATH", Some("/usr/bin:/home/user/odd:/gone:/usr/bin"), false),
            ]
        );
        let menu = session.menu.unwrap();
        assert_eq!(
            (menu[0].name.as_str(), menu[0].value.as_deref(), menu[0].secret),
            ("API_KEY", None, true)
        );
        assert_eq!(session.menu_path.map(|path| path.len()), Some(1));
        assert!(warnings.is_empty());
    }
}
