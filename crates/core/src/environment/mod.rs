//! The user's environment (decision D62): the variables, `PATH` changes and aliases each shell and the apps started
//! from the menu get from their startup files, where each is set, who reads it, and the installed item or known tool
//! that added it.
//!
//! The files are read, never run. A line whose value only running it would tell (`$(…)`, a variable no file sets) is
//! listed as written and marked computed; one that runs only under a condition is marked conditional. A file another
//! loads by a name the files tell (`. "$HOME/.cargo/env"`) is read in its place. Values of variables that look like
//! secrets are never shown (D65). Each shell's `PATH` is worked out from the changes in the order it meets them, and
//! the running session's environment is read beside it (D64).

mod change;
mod fixes;
mod keyvalue;
mod lines;
mod path;
mod script;

pub use change::{EnvChange, EnvReview, Keyring, LineChange, OwnFiles, ProfileEntry, ProfileView, Profiles, Reach};
pub use fixes::{Finding, Suggestion, Suggestions};
pub use lines::LineUse;
pub(crate) use lines::StartupText;
pub use path::{PathFolder, Session, SessionFolder, SessionVariable, ShellPath, Uncertain, Uncertainty};

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::inventory::{Housekeeper, Scan, Selection, SourceStatus};
use crate::leftovers::{mentions, own_folder, written_forms};
use crate::model::Package;
use crate::platform::Platform;
use crate::who::Who;

use path::PathEvent;
use script::{Action, Dialect, Parsed, Piece, Word};

/// Version of the JSON document `housekeeper env --json` prints.
pub const ENVIRONMENT_SCHEMA: u32 = 1;

/// How many files deep loading is followed: `~/.profile` loading `~/.bashrc` loading `~/.cargo/env` is two.
const MAX_DEPTH: usize = 4;

/// Stands for what `PATH` held before, while a new value is worked out.
const OLD_PATH: &str = "\u{0}";

/// Who reads a startup file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reader {
    /// A login bash: a console or SSH login, `bash -l`.
    BashLogin,
    /// A bash that is interactive but not a login shell: a terminal window.
    BashInteractive,
    ZshLogin,
    ZshInteractive,
    /// A login `sh` (dash on Debian and Ubuntu).
    ShLogin,
    /// Every fish.
    Fish,
    /// Apps started from the application menu: the graphical session.
    Menu,
}

impl Reader {
    /// The shell's program; `None` for the menu.
    pub fn shell(self) -> Option<&'static str> {
        match self {
            Self::BashLogin | Self::BashInteractive => Some("bash"),
            Self::ZshLogin | Self::ZshInteractive => Some("zsh"),
            Self::ShLogin => Some("sh"),
            Self::Fish => Some("fish"),
            Self::Menu => None,
        }
    }
}

/// How a startup file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Syntax {
    /// POSIX shell, which bash and zsh share for the lines that set things.
    Sh,
    Fish,
    /// `NAME=value` lines whose values are kept as written (pam_env's `/etc/environment`).
    Assignments,
    /// `NAME=value` lines whose values may use `$NAME` and `${NAME:-default}` (systemd's `environment.d`).
    ExpandedAssignments,
}

/// A file a reader reads (logical path), and how it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupFile {
    pub path: PathBuf,
    pub syntax: Syntax,
}

/// One reader's startup files, in the order it reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupFiles {
    pub reader: Reader,
    pub files: Vec<StartupFile>,
}

/// A line of a file (1-based).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Location {
    pub file: PathBuf,
    pub line: usize,
}

/// What a line sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Sets {
    /// An environment variable; `value` is `None` when it is computed or a secret.
    Variable {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        /// Its name says it holds a secret (D65): its value is never shown.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        secret: bool,
    },
    /// A change to `PATH`: folders put before what it held and after it, or (`replaces`) instead of it. Both empty
    /// when the change is computed.
    Path {
        before: Vec<PathBuf>,
        after: Vec<PathBuf>,
        replaces: bool,
    },
    Alias {
        name: String,
        value: String,
    },
    /// A command that may set anything, which only running it would tell: `eval "$(…)"`, loading a file whose name
    /// only running something gives.
    Command,
}

impl Sets {
    /// Tells apart what one line sets.
    fn key(&self) -> String {
        match self {
            Self::Variable { name, .. } => format!("variable {name}"),
            Self::Path { .. } => "path".into(),
            Self::Alias { name, .. } => format!("alias {name}"),
            Self::Command => "command".into(),
        }
    }
}

/// One thing a startup file sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    #[serde(flatten)]
    pub sets: Sets,
    pub location: Location,
    /// The line as written, trimmed; `None` when the line sets a secret (D65).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Who reads it, in [`Reader`] order.
    pub seen_by: Vec<Reader>,
    /// Runs only under a condition (inside `if`, `case`, a loop or a function, after `&&` or `||`), or its file is
    /// loaded only under one, for every reader.
    pub conditional: bool,
    /// Only running the line would tell what it sets.
    pub computed: bool,
    /// The lines that load its file, when another file does (`. "$HOME/.cargo/env"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loaded_from: Vec<Location>,
    /// The installed item or known tool whose folder the line names, or whose file it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<AddedBy>,
}

/// Who added a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedBy {
    pub title: String,
    /// The item (`source:id`), when it is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Its folder, which the line names.
    pub folder: PathBuf,
}

/// A startup file that was read, how it is written, and who reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFile {
    pub path: PathBuf,
    pub syntax: Syntax,
    pub seen_by: Vec<Reader>,
}

/// What the startup files set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub schema: u32,
    /// In the order the readers meet them.
    pub settings: Vec<Setting>,
    pub files: Vec<ReadFile>,
    /// Each reader's `PATH`, worked out from the files (D64).
    pub paths: Vec<ShellPath>,
    /// What the running session has, beside it; `None` when only the files were read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    /// Files that could not be read, and sources that could not be read to name who added what.
    pub warnings: Vec<String>,
}

/// What runs for a command name: the aliases of that name, and every program of that name on the `PATH`, with who
/// installed it (D64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Which {
    pub command: String,
    /// Aliases (and fish abbreviations) of that name: a shell that has one runs it instead of a program.
    pub aliases: Vec<Setting>,
    /// Every program of that name on Housekeeper's own `PATH`, the one that runs first, and who installed each.
    pub programs: Who,
}

/// A folder a tool keeps itself in (a recipe's install folder, `~/.rustup`, and the folder its programs go,
/// `~/.cargo`), whether or not the tool is installed now, with its name and the ID its item has when it is (D62).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFolder {
    pub folder: PathBuf,
    pub title: String,
    pub id: String,
}

/// Whether a variable's name says it holds a secret (D65): it ends in `_KEY`, or holds `TOKEN`, `SECRET` or
/// `PASSWORD`.
pub fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.ends_with("_KEY") || ["TOKEN", "SECRET", "PASSWORD"].iter().any(|word| name.contains(word))
}

impl Housekeeper {
    /// Every variable, `PATH` change and alias the platform's startup files set (D62), with where, who reads it, and
    /// the installed item or known tool that added it; each reader's `PATH` worked out from them, and the running
    /// session's environment beside it (D64). Reads the files, every source (to name who added what) and what the
    /// session manager says the menu apps get; runs nothing else.
    pub fn environment(&self) -> Environment {
        let scan = self.read(&Selection::All, false, |_, _| {});
        let mut environment = self.environment_from(&scan);
        for report in &scan.sources {
            if let SourceStatus::Failed { error } = &report.status {
                environment.warnings.push(format!(
                    "could not read {}, so what it installed is not named: {error}",
                    report.info.label
                ));
            }
        }
        environment.session = Some(path::session(
            &self.host,
            self.platform.menu_environment(&self.host),
            &environment.settings,
            &environment.paths,
            &mut environment.warnings,
        ));
        environment
    }

    /// What runs for `command` (D64): its aliases in the startup files, and every program of that name on
    /// Housekeeper's own `PATH` with who installed it ([`who`](Self::who)). Reads every source once for both.
    pub fn which(&self, command: &str) -> Which {
        let scan = self.read(&Selection::All, false, |_, _| {});
        let environment = self.environment_from(&scan);
        let aliases = environment
            .settings
            .into_iter()
            .filter(|setting| matches!(&setting.sets, Sets::Alias { name, .. } if name == command))
            .collect();
        let mut programs = self.who_reading(command, Some(&scan));
        programs.warnings.extend(environment.warnings);
        Which {
            command: command.to_string(),
            aliases,
            programs,
        }
    }

    /// What the files set, who added it, and each reader's `PATH`; sources already read into `scan`.
    fn environment_from(&self, scan: &Scan) -> Environment {
        let mut environment = read(
            &self.host,
            &self.platform.login_path(&self.host),
            &self.platform.environment_files(&self.host),
        );
        let owners = owners(self.platform.as_ref(), &self.host, &scan.packages);
        let home = self.host.home();
        for setting in &mut environment.settings {
            setting.added_by = added_by(setting, &owners, home);
        }
        environment
    }
}

/// Reads each reader's startup files, in order, as `host` holds them, and works out each reader's `PATH` from `login`,
/// the one a login starts with.
pub(crate) fn read(host: &Host, login: &[PathBuf], readers: &[StartupFiles]) -> Environment {
    let mut walker = Walker {
        host,
        home: host.home().to_string_lossy().into_owned(),
        loaded: HashMap::new(),
        settings: Vec::new(),
        index: HashMap::new(),
        files: Vec::new(),
        warnings: Vec::new(),
    };
    let mut visits = Vec::new();
    for startup in readers {
        let mut visit = Visit {
            reader: startup.reader,
            vars: HashMap::new(),
            exported: HashSet::new(),
            allexport: false,
            read: HashSet::new(),
            pending: startup.files.iter().map(|file| host.canonical(&file.path)).collect(),
            path: Vec::new(),
        };
        for file in &startup.files {
            let own = host.canonical(&file.path);
            if let Some(at) = visit.pending.iter().position(|pending| *pending == own) {
                visit.pending.remove(at);
            }
            walker.file(&mut visit, &file.path, file.syntax, &Route::default(), 0);
        }
        visits.push((visit.reader, visit.path));
    }
    for setting in &mut walker.settings {
        setting.seen_by.sort();
    }
    for file in &mut walker.files {
        file.seen_by.sort();
    }
    Environment {
        schema: ENVIRONMENT_SCHEMA,
        settings: walker.settings,
        files: walker.files,
        paths: path::work_out(host, login, visits),
        session: None,
        warnings: walker.warnings,
    }
}

/// What `text`, written in `syntax`, sets.
fn parse_as(text: &str, syntax: Syntax) -> Parsed {
    match syntax {
        Syntax::Sh => script::parse(text, Dialect::Sh),
        Syntax::Fish => script::parse(text, Dialect::Fish),
        Syntax::Assignments => keyvalue::parse(text, false),
        Syntax::ExpandedAssignments => keyvalue::parse(text, true),
    }
}

/// A file as it was read: what it sets, and its lines.
struct Loaded {
    parsed: Parsed,
    lines: Vec<String>,
}

/// How a file was reached: under a condition, from a line of another file.
#[derive(Debug, Default, Clone)]
struct Route {
    conditional: bool,
    from: Option<Location>,
}

/// One reader going through its files.
struct Visit {
    reader: Reader,
    /// Variables set so far: their value, or `None` when only running the files would tell.
    vars: HashMap<String, Option<String>>,
    exported: HashSet<String>,
    /// Between `set -a` and `set +a`.
    allexport: bool,
    /// Files this reader read already (real paths): a file loaded twice, or loading itself, is read once.
    read: HashSet<PathBuf>,
    /// This reader's own files it has not reached yet (real paths). One that another file loads before then is read
    /// at its own turn, as the shell reads it, not under that file's conditions: openSUSE's `/etc/bash.bashrc` loads
    /// `/etc/profile`, which loads `~/.bashrc` when the shell is bash, before bash reads `~/.bashrc` itself.
    pending: Vec<PathBuf>,
    /// What its lines do to `PATH`, in order.
    path: Vec<PathEvent>,
}

struct Walker<'a> {
    host: &'a Host,
    home: String,
    /// Every file read so far, by real path and syntax; `None` when it is missing or could not be read.
    loaded: HashMap<(PathBuf, Syntax), Option<Rc<Loaded>>>,
    settings: Vec<Setting>,
    /// Where each setting is in `settings`, by its line and what it sets.
    index: HashMap<(Location, String), usize>,
    files: Vec<ReadFile>,
    warnings: Vec<String>,
}

impl Walker<'_> {
    fn load(&mut self, path: &Path, syntax: Syntax) -> Option<Rc<Loaded>> {
        let key = (path.to_path_buf(), syntax);
        if let Some(loaded) = self.loaded.get(&key) {
            return loaded.clone();
        }
        let loaded = match self.host.read_optional(path) {
            Ok(Some(text)) => {
                let parsed = parse_as(&text, syntax);
                let lines = text.lines().map(|line| line.trim().to_string()).collect();
                Some(Rc::new(Loaded { parsed, lines }))
            }
            Ok(None) => None,
            Err(error) => {
                self.warnings
                    .push(format!("could not read {}: {error}", path.display()));
                None
            }
        };
        self.loaded.insert(key, loaded.clone());
        loaded
    }

    fn file(&mut self, visit: &mut Visit, path: &Path, syntax: Syntax, route: &Route, depth: usize) {
        let path = self.host.canonical(path);
        if depth > 0 && visit.pending.contains(&path) {
            return;
        }
        if !visit.read.insert(path.clone()) {
            return;
        }
        let Some(loaded) = self.load(&path, syntax) else {
            return;
        };
        match self.files.iter_mut().find(|file| file.path == path) {
            Some(file) if !file.seen_by.contains(&visit.reader) => file.seen_by.push(visit.reader),
            Some(_) => {}
            None => self.files.push(ReadFile {
                path: path.clone(),
                syntax,
                seen_by: vec![visit.reader],
            }),
        }
        for statement in &loaded.parsed.statements {
            let shell = visit.reader.shell();
            if statement
                .guards
                .iter()
                .any(|guard| (shell == Some(guard.shell)) != guard.holds)
            {
                continue;
            }
            let found = Found {
                location: Location {
                    file: path.clone(),
                    line: statement.line,
                },
                text: (!loaded.parsed.secret_lines.contains(&statement.line))
                    .then(|| loaded.lines.get(statement.line - 1).cloned())
                    .flatten(),
                conditional: statement.conditional || route.conditional,
                own_condition: statement.conditional,
                from: route.from.clone(),
            };
            match &statement.action {
                Action::Set { name, value, export } => {
                    let resolved = visit.resolve_list(&self.home, name, value);
                    let runs_now = !statement.in_function;
                    if *export && runs_now {
                        visit.exported.insert(name.clone());
                    }
                    let exported = *export
                        || visit.allexport
                        || loaded.parsed.exported.contains(name)
                        || visit.exported.contains(name)
                        || self.host.var(name).is_some();
                    if name == "PATH" {
                        let sets = resolved.as_deref().and_then(path_change);
                        self.change_path(visit, found.clone(), sets, statement.in_function);
                    } else {
                        if exported {
                            let secret = is_secret(name);
                            let computed = resolved.is_none();
                            let sets = Sets::Variable {
                                name: name.clone(),
                                value: resolved.clone().filter(|_| !secret),
                                secret,
                            };
                            self.record_as(visit.reader, found.clone(), sets, computed);
                        }
                        // A file's own lines run one after another whatever loaded it; only a condition around the
                        // line itself leaves the value unknown afterwards.
                        if runs_now {
                            visit
                                .vars
                                .insert(name.clone(), resolved.filter(|_| !statement.conditional));
                        }
                    }
                }
                Action::Export(name) if !statement.in_function => {
                    visit.exported.insert(name.clone());
                }
                Action::Export(_) => {}
                Action::AddPath { folders, append } => {
                    let folders: Option<Vec<PathBuf>> = folders
                        .iter()
                        .map(|folder| visit.resolve(&self.home, folder, false).map(PathBuf::from))
                        .collect();
                    let sets = folders.map(|folders| Sets::Path {
                        before: if *append { Vec::new() } else { folders.clone() },
                        after: if *append { folders } else { Vec::new() },
                        replaces: false,
                    });
                    self.change_path(visit, found, sets, statement.in_function);
                }
                Action::Alias { name, value } => {
                    let sets = Sets::Alias {
                        name: name.clone(),
                        value: value.clone(),
                    };
                    self.record_as(visit.reader, found, sets, false);
                }
                // A function that loads a file or runs `eval` does so only when called.
                Action::Source(_) | Action::Unknown if statement.in_function => {}
                Action::Source(word) => match visit.resolve(&self.home, word, false) {
                    Some(target) if target.starts_with('/') => {
                        if depth < MAX_DEPTH {
                            let route = Route {
                                conditional: found.conditional,
                                from: Some(found.location),
                            };
                            self.file(visit, Path::new(&target), syntax, &route, depth + 1);
                        }
                    }
                    _ => self.command(visit, found),
                },
                Action::AllExport(on) if !statement.in_function => visit.allexport = *on,
                Action::AllExport(_) => {}
                Action::Unknown => self.command(visit, found),
            }
        }
    }

    /// A `PATH` change, or a computed one (`None`): recorded, and applied to the `PATH` the reader works out unless it
    /// is in a function, which only a call would run.
    fn change_path(&mut self, visit: &mut Visit, found: Found, sets: Option<Sets>, in_function: bool) {
        visit.path.push(PathEvent::of(
            sets.as_ref(),
            &found.location,
            (found.conditional, found.own_condition),
            in_function,
        ));
        let computed = sets.is_none();
        let sets = sets.unwrap_or(Sets::Path {
            before: Vec::new(),
            after: Vec::new(),
            replaces: false,
        });
        self.record_as(visit.reader, found, sets, computed);
    }

    /// A command only running would explain, which may change `PATH` too.
    fn command(&mut self, visit: &mut Visit, found: Found) {
        visit.path.push(PathEvent::Uncertain(Uncertain {
            location: found.location.clone(),
            why: Uncertainty::Command,
        }));
        self.record_as(visit.reader, found, Sets::Command, true);
    }

    fn record_as(&mut self, reader: Reader, found: Found, sets: Sets, computed: bool) {
        let key = (found.location.clone(), sets.key());
        if let Some(&at) = self.index.get(&key) {
            let setting = &mut self.settings[at];
            if !setting.seen_by.contains(&reader) {
                setting.seen_by.push(reader);
            }
            setting.conditional &= found.conditional;
            if let Some(from) = found.from {
                if !setting.loaded_from.contains(&from) {
                    setting.loaded_from.push(from);
                }
            }
            return;
        }
        self.index.insert(key, self.settings.len());
        self.settings.push(Setting {
            sets,
            location: found.location,
            text: found.text,
            seen_by: vec![reader],
            conditional: found.conditional,
            computed,
            loaded_from: found.from.into_iter().collect(),
            added_by: None,
        });
    }
}

/// A statement as one reader met it.
#[derive(Clone)]
struct Found {
    location: Location,
    text: Option<String>,
    conditional: bool,
    /// The line itself runs under a condition, besides any its file was loaded under.
    own_condition: bool,
    from: Option<Location>,
}

impl Visit {
    /// What `name` holds as far as the files tell; `$PATH` stands for what it held before when `old_path` is set.
    fn var(&self, home: &str, name: &str, old_path: bool) -> Option<String> {
        if name == "PATH" {
            return old_path.then(|| OLD_PATH.to_string());
        }
        match self.vars.get(name) {
            Some(value) => value.clone(),
            None if name == "HOME" => Some(home.to_string()),
            None => None,
        }
    }

    /// The word's value, or `None` when only running the files would tell.
    fn resolve(&self, home: &str, word: &Word, old_path: bool) -> Option<String> {
        let mut out = String::new();
        for piece in word {
            match piece {
                Piece::Text(text) | Piece::Quoted(text) => out.push_str(text),
                Piece::Home => out.push_str(home),
                Piece::Var(name) => out.push_str(&self.var(home, name, old_path)?),
                Piece::Default { name, word, alt } => {
                    let value = self.var(home, name, old_path)?;
                    if *alt == value.is_empty() {
                        out.push_str(&value);
                    } else {
                        out.push_str(&self.resolve(home, word, old_path)?);
                    }
                }
                Piece::Computed(_) => return None,
            }
        }
        Some(out)
    }

    /// A value made of words (a fish list has several): joined with `:` for `PATH`-like variables, with spaces for
    /// the rest.
    fn resolve_list(&self, home: &str, name: &str, words: &[Word]) -> Option<String> {
        let path = name == "PATH";
        let parts: Option<Vec<String>> = words.iter().map(|word| self.resolve(home, word, path)).collect();
        let separator = if name.ends_with("PATH") { ":" } else { " " };
        parts.map(|parts| parts.join(separator))
    }
}

/// The folders a new `PATH` value (`OLD_PATH` standing for the old one) puts before and after the old one, or instead
/// of it; `None` when it names the old value twice or inside a folder.
fn path_change(value: &str) -> Option<Sets> {
    let parts: Vec<&str> = value.split(':').filter(|part| !part.is_empty()).collect();
    if parts.iter().any(|part| *part != OLD_PATH && part.contains(OLD_PATH)) {
        return None;
    }
    let folders = |parts: &[&str]| parts.iter().map(PathBuf::from).collect::<Vec<_>>();
    let olds: Vec<usize> = (0..parts.len()).filter(|i| parts[*i] == OLD_PATH).collect();
    match olds.as_slice() {
        [] => Some(Sets::Path {
            before: folders(&parts),
            after: Vec::new(),
            replaces: true,
        }),
        [at] => Some(Sets::Path {
            before: folders(&parts[..*at]),
            after: folders(&parts[at + 1..]),
            replaces: false,
        }),
        _ => None,
    }
}

/// A folder lines may name, and who it belongs to.
struct Owner {
    folder: PathBuf,
    title: String,
    item: Option<String>,
}

/// The installed items with a folder of their own in the home folder (D36), and the folders the sources' known tools
/// keep themselves in, the most specific folder first.
fn owners(platform: &dyn Platform, host: &Host, installed: &[Package]) -> Vec<Owner> {
    let home = host.home();
    let install_roots: Vec<PathBuf> = platform
        .sources()
        .iter()
        .flat_map(|source| source.install_roots(host))
        .collect();
    let mut owners: Vec<Owner> = installed
        .iter()
        .filter_map(|package| {
            own_folder(home, package, installed, &install_roots).map(|folder| Owner {
                folder: folder.to_path_buf(),
                title: package.display_name().to_string(),
                item: Some(package.key()),
            })
        })
        .collect();
    for source in platform.sources() {
        let id = source.info().id;
        for tool in source.tool_folders(host) {
            if tool.folder.parent().is_none() || home.starts_with(&tool.folder) {
                continue;
            }
            let package = installed
                .iter()
                .find(|package| package.source == id && package.id == tool.id);
            owners.push(Owner {
                folder: tool.folder,
                title: package.map_or(tool.title, |package| package.display_name().to_string()),
                item: package.map(Package::key),
            });
        }
    }
    owners.sort_by(|a, b| {
        b.folder
            .components()
            .count()
            .cmp(&a.folder.components().count())
            .then_with(|| b.item.is_some().cmp(&a.item.is_some()))
    });
    owners
}

/// The owner whose folder the setting's values name, whose folder holds its file, or whose folder its line names.
fn added_by(setting: &Setting, owners: &[Owner], home: &Path) -> Option<AddedBy> {
    let named: Vec<PathBuf> = match &setting.sets {
        Sets::Variable { value: Some(value), .. } => value
            .split(':')
            .filter(|part| part.starts_with('/'))
            .map(PathBuf::from)
            .collect(),
        Sets::Path { before, after, .. } => before.iter().chain(after).cloned().collect(),
        _ => Vec::new(),
    };
    let owner = owners
        .iter()
        .find(|owner| {
            named.iter().any(|path| path.starts_with(&owner.folder)) || setting.location.file.starts_with(&owner.folder)
        })
        .or_else(|| {
            let text = setting.text.as_deref()?;
            owners.iter().find(|owner| {
                written_forms(&owner.folder, home)
                    .iter()
                    .any(|form| mentions(text, form))
            })
        })?;
    Some(AddedBy {
        title: owner.title.clone(),
        item: owner.item.clone(),
        folder: owner.folder.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub::{Stub, housekeeper_reading, package};
    use crate::testing::{FakeRunner, Fixture, HOME};

    fn home(path: &str) -> String {
        format!("{HOME}/{path}")
    }

    fn files(reader: Reader, files: &[(&str, Syntax)]) -> StartupFiles {
        StartupFiles {
            reader,
            files: files
                .iter()
                .map(|(path, syntax)| StartupFile {
                    path: PathBuf::from(path),
                    syntax: *syntax,
                })
                .collect(),
        }
    }

    fn variable(environment: &Environment, name: &str) -> Setting {
        environment
            .settings
            .iter()
            .find(|s| matches!(&s.sets, Sets::Variable { name: n, .. } if n == name))
            .cloned()
            .unwrap_or_else(|| panic!("no {name} in {:#?}", environment.settings))
    }

    /// A `PATH` change: where (`file:line`), before, after, conditional, computed.
    type PathRow = (String, Vec<PathBuf>, Vec<PathBuf>, bool, bool);

    fn paths(environment: &Environment) -> Vec<PathRow> {
        environment
            .settings
            .iter()
            .filter_map(|s| match &s.sets {
                Sets::Path { before, after, .. } => Some((
                    format!("{}:{}", s.location.file.display(), s.location.line),
                    before.clone(),
                    after.clone(),
                    s.conditional,
                    s.computed,
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn login_and_terminal_shells_get_what_their_files_and_the_files_they_load_set() {
        let fixture = Fixture::new();
        fixture
            .file(
                &home(".profile"),
                "if [ -n \"$BASH_VERSION\" ]; then\n    if [ -f \"$HOME/.bashrc\" ]; then\n\t. \"$HOME/.bashrc\"\n    fi\nfi\n\
                 if [ -d \"$HOME/bin\" ] ; then\n    PATH=\"$HOME/bin:$PATH\"\nfi\n\
                 . \"$HOME/.cargo/env\"\n",
            )
            .file(
                &home(".bashrc"),
                "export JAVA_HOME=/opt/jdk\nexport PATH=\"$JAVA_HOME/bin:$PATH\"\nexport PATH=$PATH:/usr/local/go/bin\n\
                 . \"$HOME/.cargo/env\"\nexport LS_COLORS=$(dircolors -b)\n",
            )
            .file(
                &home(".cargo/env"),
                "case \":${PATH}:\" in\n    *:\"$HOME/.cargo/bin\":*)\n        ;;\n    *)\n        export PATH=\"$HOME/.cargo/bin:$PATH\"\n        ;;\nesac\n",
            );
        let host = fixture.host(FakeRunner::new());
        let environment = read(
            &host,
            &[],
            &[
                files(Reader::BashLogin, &[(home(".profile").as_str(), Syntax::Sh)]),
                files(Reader::BashInteractive, &[(home(".bashrc").as_str(), Syntax::Sh)]),
                files(Reader::ShLogin, &[(home(".profile").as_str(), Syntax::Sh)]),
            ],
        );

        let java = variable(&environment, "JAVA_HOME");
        assert_eq!(
            (java.seen_by.as_slice(), java.conditional),
            ([Reader::BashLogin, Reader::BashInteractive].as_slice(), false),
            "sh skips .bashrc, which .profile loads only in bash; the terminal reads it without a condition"
        );
        assert_eq!(
            java.loaded_from,
            [Location {
                file: home(".profile").into(),
                line: 3
            }]
        );
        let cargo_bin = PathBuf::from(home(".cargo/bin"));
        assert_eq!(
            paths(&environment),
            [
                (
                    home(".bashrc:2"),
                    vec![PathBuf::from("/opt/jdk/bin")],
                    vec![],
                    false,
                    false
                ),
                (
                    home(".bashrc:3"),
                    vec![],
                    vec![PathBuf::from("/usr/local/go/bin")],
                    false,
                    false
                ),
                (home(".cargo/env:5"), vec![cargo_bin], vec![], true, false),
                (
                    home(".profile:7"),
                    vec![PathBuf::from(home("bin"))],
                    vec![],
                    true,
                    false
                ),
            ]
        );
        let cargo = environment
            .settings
            .iter()
            .find(|s| s.location.file == Path::new(&home(".cargo/env")))
            .map(|s| s.seen_by.clone());
        assert_eq!(
            cargo,
            Some(vec![Reader::BashLogin, Reader::BashInteractive, Reader::ShLogin]),
            "loaded from .profile (every login shell) and from .bashrc"
        );
        let colors = variable(&environment, "LS_COLORS");
        assert_eq!(
            (colors.computed, colors.sets.clone()),
            (
                true,
                Sets::Variable {
                    name: "LS_COLORS".into(),
                    value: None,
                    secret: false
                }
            )
        );
        assert_eq!(colors.text.as_deref(), Some("export LS_COLORS=$(dircolors -b)"));
    }

    #[test]
    fn a_shells_own_file_loaded_early_under_a_condition_is_read_at_its_turn_without_one() {
        // openSUSE: bash in a terminal reads /etc/bash.bashrc, which loads /etc/profile, which loads ~/.bashrc when
        // the shell is bash; bash then reads ~/.bashrc itself.
        let fixture = Fixture::new();
        fixture
            .file(
                "/etc/bash.bashrc",
                "test -z \"$PROFILEREAD\" && . /etc/profile\nPATH=/usr/bin\n",
            )
            .file(
                "/etc/profile",
                "if test \"$is\" = bash ; then\n  test -r $HOME/.bashrc && . $HOME/.bashrc\nfi\n",
            )
            .file(&home(".bashrc"), "export EDITOR=vim\nexport PATH=\"$HOME/bin:$PATH\"\n");
        let host = fixture.host(FakeRunner::new());
        let environment = read(
            &host,
            &[],
            &[files(
                Reader::BashInteractive,
                &[("/etc/bash.bashrc", Syntax::Sh), (home(".bashrc").as_str(), Syntax::Sh)],
            )],
        );

        let editor = variable(&environment, "EDITOR");
        assert_eq!((editor.conditional, editor.loaded_from), (false, Vec::new()));
        // Its PATH change comes after /etc/bash.bashrc's, as bash runs them.
        let folders: Vec<&Path> = environment.paths[0]
            .folders
            .iter()
            .map(|folder| folder.folder.as_path())
            .collect();
        assert_eq!(folders, [Path::new(&home("bin")), Path::new("/usr/bin")]);
    }

    #[test]
    fn secrets_are_never_shown_and_shell_variables_are_not_the_environment() {
        let fixture = Fixture::new();
        fixture.file(
            &home(".bashrc"),
            "export GITHUB_TOKEN=ghp_abc PAGER=less\nHISTSIZE=1000\nEDITOR=vim\nexport EDITOR\nDB_PASSWORD=hunter2; export DB_PASSWORD\n",
        );
        let host = fixture.host(FakeRunner::new());
        let environment = read(
            &host,
            &[],
            &[files(
                Reader::BashInteractive,
                &[(home(".bashrc").as_str(), Syntax::Sh)],
            )],
        );
        let token = variable(&environment, "GITHUB_TOKEN");
        assert_eq!(
            (token.sets.clone(), token.text.clone()),
            (
                Sets::Variable {
                    name: "GITHUB_TOKEN".into(),
                    value: None,
                    secret: true
                },
                None
            )
        );
        assert_eq!(
            variable(&environment, "PAGER").text,
            None,
            "its line holds the token too"
        );
        let json = serde_json::to_string(&environment).unwrap();
        assert!(!json.contains("ghp_abc") && !json.contains("hunter2"), "{json}");
        assert!(
            !environment
                .settings
                .iter()
                .any(|s| matches!(&s.sets, Sets::Variable { name, .. } if name == "HISTSIZE")),
            "HISTSIZE is never exported"
        );
        assert_eq!(
            variable(&environment, "EDITOR").sets,
            Sets::Variable {
                name: "EDITOR".into(),
                value: Some("vim".into()),
                secret: false
            },
            "exported on the next line"
        );
    }

    #[test]
    fn menu_apps_get_pam_env_and_environment_d_with_overrides_and_expansion() {
        let fixture = Fixture::new();
        fixture
            .file("/etc/environment", "PATH=\"/usr/local/bin:/usr/bin:/bin\"\n")
            .file(
                "/usr/lib/environment.d/990-snapd.conf",
                "PATH=$PATH:/snap/bin\nXDG_DATA_DIRS=${XDG_DATA_DIRS:-/usr/share}:/var/lib/snapd/desktop\n",
            )
            .file(&home(".config/environment.d/10-java.conf"), "JAVA_HOME=$HOME/jdk\n")
            .symlink("/usr/lib/environment.d/99-environment.conf", "/etc/environment");
        let host = fixture.host(FakeRunner::new());
        let environment = read(
            &host,
            &[],
            &[files(
                Reader::Menu,
                &[
                    ("/etc/environment", Syntax::Assignments),
                    (
                        home(".config/environment.d/10-java.conf").as_str(),
                        Syntax::ExpandedAssignments,
                    ),
                    (
                        "/usr/lib/environment.d/99-environment.conf",
                        Syntax::ExpandedAssignments,
                    ),
                    ("/usr/lib/environment.d/990-snapd.conf", Syntax::ExpandedAssignments),
                ],
            )],
        );
        assert_eq!(
            paths(&environment),
            [
                (
                    "/etc/environment:1".to_string(),
                    ["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from).to_vec(),
                    vec![],
                    false,
                    false
                ),
                (
                    "/usr/lib/environment.d/990-snapd.conf:1".to_string(),
                    vec![],
                    vec![PathBuf::from("/snap/bin")],
                    false,
                    false
                ),
            ],
            "the symlink to /etc/environment is the same file, read once"
        );
        assert_eq!(
            variable(&environment, "JAVA_HOME").sets,
            Sets::Variable {
                name: "JAVA_HOME".into(),
                value: Some(home("jdk")),
                secret: false
            }
        );
        assert!(
            variable(&environment, "XDG_DATA_DIRS").computed,
            "no file sets XDG_DATA_DIRS before"
        );
    }

    #[test]
    fn lines_naming_an_items_own_folder_or_a_tools_are_theirs() {
        let fixture = Fixture::new();
        fixture
            .file(
                &home(".bashrc"),
                "export NVM_DIR=\"$HOME/.nvm\"\n[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"\n\
                 . \"$HOME/.cargo/env\"\nexport PATH=\"$HOME/.local/bin:$PATH\"\neval \"$(/home/linuxbrew/.linuxbrew/bin/brew shellenv)\"\n",
            )
            .file(&home(".nvm/nvm.sh"), "nvm_use() {\n  export PATH=\"$NVM_DIR/versions/node/v22/bin:$PATH\"\n}\n")
            .file(&home(".cargo/env"), "export PATH=\"$HOME/.cargo/bin:$PATH\"\n");
        let nvm = home(".nvm");
        let hk = housekeeper_reading(
            &fixture,
            vec![
                Stub {
                    id: "manual",
                    packages: vec![package("manual", "installer/nvm", Some(&nvm), &[])],
                    tools: vec![
                        (home(".rustup"), "rustup", "installer/rustup"),
                        (home(".cargo"), "rustup", "installer/rustup"),
                        ("/home/linuxbrew/.linuxbrew".into(), "Homebrew", "installer/homebrew"),
                    ],
                    ..Stub::default()
                },
                Stub {
                    id: "pipx",
                    roots: vec!["/home/user/.local/bin"],
                    ..Stub::default()
                },
            ],
            vec![files(
                Reader::BashInteractive,
                &[(home(".bashrc").as_str(), Syntax::Sh)],
            )],
        );
        let environment = hk.environment();
        type Added = Option<(String, Option<String>)>;
        let added: Vec<(usize, Added)> = environment
            .settings
            .iter()
            .map(|s| {
                (
                    s.location.line,
                    s.added_by.as_ref().map(|by| (by.title.clone(), by.item.clone())),
                )
            })
            .collect();
        let nvm_item = Some(("installer/nvm".to_string(), Some("manual:installer/nvm".to_string())));
        assert_eq!(
            added,
            [
                (1, nvm_item.clone()),
                (2, nvm_item),
                (1, Some(("rustup".to_string(), None))),
                (4, None),
                (5, Some(("Homebrew".to_string(), None))),
            ],
            "NVM_DIR and nvm.sh's line name ~/.nvm; ~/.cargo/env is rustup's (not installed); ~/.local/bin is shared"
        );
    }

    #[test]
    fn each_shells_path_follows_its_files_in_order_and_terminals_start_from_the_menu_apps() {
        let fixture = Fixture::new();
        fixture
            .dir("/usr/bin")
            .dir("/bin")
            .dir(&home("bin"))
            .file("/etc/environment", "PATH=\"/usr/local/bin:/usr/bin:/bin\"\n")
            .file("/etc/environment.d/50-opt.conf", "PATH=$PATH:/opt/menu/bin\n")
            .file(&home(".profile"), "PATH=\"$HOME/bin:$PATH\"\n. \"$HOME/.cargo/env\"\n")
            .file(
                &home(".cargo/env"),
                "case \":$PATH:\" in *:\"$HOME/.cargo/bin\":*) ;; *) export PATH=\"$HOME/.cargo/bin:$PATH\" ;; esac\n",
            )
            .file(
                &home(".bashrc"),
                "export PATH=$PATH:/usr/bin\neval \"$(pyenv init -)\"\nuse_node() { export PATH=/node/bin:$PATH; }\n",
            );
        let host = fixture.host(FakeRunner::new());
        let environment = read(
            &host,
            &[PathBuf::from("/usr/bin")],
            &[
                files(
                    Reader::BashLogin,
                    &[
                        ("/etc/environment", Syntax::Assignments),
                        (home(".profile").as_str(), Syntax::Sh),
                    ],
                ),
                files(Reader::BashInteractive, &[(home(".bashrc").as_str(), Syntax::Sh)]),
                files(
                    Reader::Menu,
                    &[
                        ("/etc/environment", Syntax::Assignments),
                        ("/etc/environment.d/50-opt.conf", Syntax::ExpandedAssignments),
                    ],
                ),
            ],
        );
        let path = |reader: Reader| {
            let path = environment.paths.iter().find(|p| p.reader == reader).unwrap();
            let folders: Vec<String> = path
                .folders
                .iter()
                .map(|f| {
                    let from = f
                        .from
                        .as_ref()
                        .map_or("start".to_string(), |at| format!("{}:{}", at.file.display(), at.line));
                    let flags = [(f.conditional, " if"), (!f.exists, " missing")]
                        .iter()
                        .filter(|(on, _)| *on)
                        .map(|(_, word)| *word)
                        .collect::<String>();
                    let again = f.same_as.map(|first| format!(" again #{first}")).unwrap_or_default();
                    format!("{} {from}{flags}{again}", f.folder.display())
                })
                .collect();
            let uncertain: Vec<(usize, Uncertainty)> =
                path.uncertain.iter().map(|u| (u.location.line, u.why)).collect();
            (folders, uncertain)
        };
        assert_eq!(
            path(Reader::BashLogin),
            (
                vec![
                    format!("{HOME}/.cargo/bin {HOME}/.cargo/env:1 if missing"),
                    format!("{HOME}/bin {HOME}/.profile:1"),
                    "/usr/local/bin /etc/environment:1 missing".to_string(),
                    "/usr/bin /etc/environment:1".to_string(),
                    "/bin /etc/environment:1".to_string(),
                ],
                vec![]
            )
        );
        assert_eq!(
            path(Reader::BashInteractive),
            (
                vec![
                    "/usr/local/bin /etc/environment:1 missing".to_string(),
                    "/usr/bin /etc/environment:1".to_string(),
                    "/bin /etc/environment:1".to_string(),
                    "/opt/menu/bin /etc/environment.d/50-opt.conf:1 missing".to_string(),
                    format!("/usr/bin {HOME}/.bashrc:1 again #1"),
                ],
                vec![(2, Uncertainty::Command), (3, Uncertainty::Function)]
            ),
            "a terminal starts from what the menu apps get; eval and the function may change it more"
        );
    }

    #[test]
    fn which_names_the_alias_and_every_program_with_who_installed_it() {
        let fixture = Fixture::new();
        fixture
            .executable("/usr/bin/ls", "")
            .file(&home(".bashrc"), "alias ls='ls --color=auto'\nalias ll='ls -l'\n");
        let hk = housekeeper_reading(
            &fixture,
            vec![Stub {
                id: "dpkg",
                packages: vec![package("dpkg", "coreutils", None, &[])],
                files: vec![("/usr/bin/ls", "coreutils")],
                ..Stub::default()
            }],
            vec![files(
                Reader::BashInteractive,
                &[(home(".bashrc").as_str(), Syntax::Sh)],
            )],
        );
        let which = hk.which("ls");
        let aliases: Vec<&Sets> = which.aliases.iter().map(|s| &s.sets).collect();
        assert_eq!(
            aliases,
            [&Sets::Alias {
                name: "ls".into(),
                value: "ls --color=auto".into()
            }]
        );
        let found: Vec<(PathBuf, Option<String>)> = which
            .programs
            .found
            .iter()
            .map(|f| {
                (
                    f.path.clone(),
                    f.owner
                        .as_ref()
                        .and_then(|o| o.package.as_ref())
                        .map(|p| p.name.clone()),
                )
            })
            .collect();
        assert_eq!(found, [(PathBuf::from("/usr/bin/ls"), Some("coreutils".to_string()))]);
        let nothing = hk.which("no-such-command");
        assert!(nothing.aliases.is_empty() && nothing.programs.found.is_empty());
    }
}
