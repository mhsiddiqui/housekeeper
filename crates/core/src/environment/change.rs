//! Changing the environment (decision D63): setting and unsetting a variable or an alias, and putting a folder on
//! `PATH`, moving it or taking it off, each as a plan the user reviews.
//!
//! What is new goes into files Housekeeper owns and writes whole from its record of its entries (`environment.json` in
//! its state): one in POSIX shell for bash and zsh, which a line added once to `~/.bashrc` and `.zshrc` loads, fish's
//! own, and one for the apps started from the menu. A line the user or an installer wrote changes only when it is the
//! entry being changed and sets that one thing plainly; the step that changes it refuses when the line no longer reads
//! as the plan showed. Every step runs as the user and keeps a copy of the file first, so the change can be undone
//! (`crate::undo`). Nothing outside the home folder is written. A secret's value goes into the system keyring, never
//! into a file, and Housekeeper's files read it from there (D65).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};

use super::path::repeats;
use super::script::{self, Piece};
use super::{Environment, Location, Reader, Sets, Setting, Syntax, is_secret, parse_as, read};
use crate::host::{Host, sha256_of};
use crate::inventory::Housekeeper;
use crate::remove::{Action, Actor, SecretValue, Step};

mod profiles;

pub use profiles::{ProfileEntry, ProfileView, Profiles};

/// Version of Housekeeper's record of its entries: 2 once it holds profiles, which an older Housekeeper would lose.
const RECORD_SCHEMA: u32 = 2;

/// The first line of each file Housekeeper writes from its entries.
const HEADER: &str = "# Written by Housekeeper from what you set with `housekeeper env`, `alias` and `path`. It \
                      writes this file whole: change these with it, not here.";

/// The comment above the line that loads the shells' file.
const LOADER_COMMENT: &str = "# Added by Housekeeper: loads the variables, aliases and PATH folders you set with it.";

/// Where Housekeeper writes its environment entries (D63), as the platform names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFiles {
    /// For bash and zsh, in POSIX shell; each of `loaders` loads it.
    pub shells: PathBuf,
    /// Fish's own, which every fish reads; `None` when fish is not installed.
    pub fish: Option<PathBuf>,
    /// For the apps started from the menu: `NAME=value` lines that may use `${NAME}`; `None` when the session reads
    /// no such file.
    pub menu: Option<PathBuf>,
    /// The startup files of the shells installed that get a line loading `shells`: `~/.bashrc`, zsh's `.zshrc`.
    pub loaders: Vec<PathBuf>,
}

/// Keeping a variable's value in the system keyring instead of a startup file (D65).
pub trait Keyring: Send + Sync {
    /// Why the keyring cannot keep a value now (its command is not installed); `None` when it can.
    fn missing(&self, host: &Host) -> Option<String>;

    /// The command that keeps the value it reads on its standard input as `name`'s, replacing one kept before.
    fn store(&self, name: &str) -> Vec<String>;

    /// The command that prints `name`'s value, which the shells' startup files run; it fails when none is kept.
    fn lookup(&self, name: &str) -> Vec<String>;
}

/// Who gets an entry of Housekeeper's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    /// The shells and the apps started from the menu.
    Everywhere,
    Shells,
    /// The apps started from the menu.
    Menu,
}

impl Reach {
    fn shells(self) -> bool {
        self != Self::Menu
    }

    fn menu(self) -> bool {
        self != Self::Shells
    }

    /// Who gets the entry once it also reaches `other`.
    fn with(self, other: Self) -> Self {
        if self == other { self } else { Self::Everywhere }
    }
}

/// A change to the environment, as the user asks for it (D63).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum EnvChange {
    /// Sets a variable. Each plain line that sets it gets the new value; when none does, or `reach` is given,
    /// Housekeeper's own entry sets it for `reach` (everywhere when not given).
    SetVariable {
        name: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reach: Option<Reach>,
        /// Sets it in this profile instead: only Housekeeper's own entry of the profile, which is written to the files
        /// while the profile is the active one (D81).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Takes a variable out of every startup file Housekeeper may change.
    UnsetVariable {
        name: String,
        /// Out of this profile alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Sets an alias (a fish abbreviation in fish), like a variable, for the shells.
    SetAlias {
        name: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    UnsetAlias {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Puts a folder at the front of `PATH`, or at its `end`. A plain line that puts only that folder there is changed
    /// in place; otherwise Housekeeper's own entry does it, for `reach`. `moves` also takes the folder out of the
    /// other lines that put it on `PATH`, so it is only where asked.
    AddPath {
        folder: PathBuf,
        end: bool,
        moves: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reach: Option<Reach>,
        /// Puts it on `PATH` in this profile only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Takes a folder off `PATH`: out of every startup file Housekeeper may change.
    RemovePath {
        folder: PathBuf,
        /// Out of this profile alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Takes a folder out of the lines that put it on `PATH` only where an earlier copy already is, in every shell
    /// that reads them, so no shell's `PATH` loses it (D64).
    DropRepeats {
        folder: PathBuf,
    },
    /// Gives the shells, or the apps started from the menu (`reach`), a variable (an alias when `alias`, for the
    /// shells) with the value the shells' startup files give it: Housekeeper's own entry sets it, and those lines
    /// stay (D64).
    Share {
        name: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alias: bool,
        reach: Reach,
    },
    /// Moves a secret the user's lines write in plain text into the keyring (D65): its value is kept there, those
    /// lines are taken out, and Housekeeper's own entry reads it from the keyring for the shells.
    MoveToKeyring {
        name: String,
    },
    /// Makes a profile: a named set of variables, aliases and `PATH` folders that Housekeeper writes to the files
    /// only while it is the active one (D81). `from` starts it with a copy of another profile's entries, secrets
    /// left out.
    CreateProfile {
        name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
    },
    /// Deletes a profile with its entries; the files go back to the default when it was the active one.
    DeleteProfile {
        name: String,
    },
    RenameProfile {
        from: String,
        to: String,
    },
    /// Makes a profile the active one, or with `None` goes back to the default, which is what the files say without
    /// any profile.
    UseProfile {
        name: Option<String>,
    },
}

impl EnvChange {
    /// What it changes, for the history: `variable:JAVA_HOME`, `alias:ll`, `path:/opt/go/bin`.
    pub fn item(&self) -> String {
        let thing = match self {
            Self::SetVariable { name, .. } | Self::UnsetVariable { name, .. } | Self::MoveToKeyring { name } => {
                format!("variable:{name}")
            }
            Self::SetAlias { name, .. } | Self::UnsetAlias { name, .. } => format!("alias:{name}"),
            Self::Share { name, alias: true, .. } => format!("alias:{name}"),
            Self::Share { name, .. } => format!("variable:{name}"),
            Self::AddPath { folder, .. } | Self::RemovePath { folder, .. } | Self::DropRepeats { folder } => {
                format!("path:{}", folder.display())
            }
            Self::CreateProfile { name, .. } | Self::DeleteProfile { name } => return format!("profile:{name}"),
            Self::RenameProfile { from, .. } => return format!("profile:{from}"),
            Self::UseProfile { name } => return format!("profile:{}", name.as_deref().unwrap_or("default")),
        };
        match self.profile() {
            Some(profile) => format!("profile:{profile}/{thing}"),
            None => thing,
        }
    }

    /// The profile it changes an entry of, when it does.
    pub fn profile(&self) -> Option<&str> {
        match self {
            Self::SetVariable { profile, .. }
            | Self::UnsetVariable { profile, .. }
            | Self::SetAlias { profile, .. }
            | Self::UnsetAlias { profile, .. }
            | Self::AddPath { profile, .. }
            | Self::RemovePath { profile, .. } => profile.as_deref(),
            _ => None,
        }
    }

    /// The change in words: `set JAVA_HOME to /opt/jdk`, `put /opt/go/bin at the end of PATH`.
    pub fn title(&self) -> String {
        let title = match self {
            Self::SetVariable { name, .. } if is_secret(name) => format!("set {name}"),
            Self::SetVariable { name, value, .. } => format!("set {name} to {value}"),
            Self::UnsetVariable { name, .. } => format!("unset {name}"),
            Self::SetAlias { name, value, .. } => format!("set the alias {name} to {value}"),
            Self::UnsetAlias { name, .. } => format!("unset the alias {name}"),
            Self::AddPath { folder, end, moves, .. } => format!(
                "{} {} {} of PATH",
                if *moves { "move" } else { "put" },
                folder.display(),
                match (*moves, *end) {
                    (true, true) => "to the end",
                    (true, false) => "to the front",
                    (false, true) => "at the end",
                    (false, false) => "at the front",
                }
            ),
            Self::RemovePath { folder, .. } => format!("take {} off PATH", folder.display()),
            Self::DropRepeats { folder } => format!("take the repeats of {} off PATH", folder.display()),
            Self::Share { name, alias, reach } => format!(
                "give {} {}{name}",
                match reach {
                    Reach::Everywhere => "every shell and the apps started from the menu",
                    Reach::Shells => "every shell",
                    Reach::Menu => "the apps started from the menu",
                },
                if *alias { "the alias " } else { "" }
            ),
            Self::MoveToKeyring { name } => format!("move {name} into the keyring"),
            Self::CreateProfile { name, from: None, .. } => format!("make the profile {name}"),
            Self::CreateProfile {
                name, from: Some(from), ..
            } => format!("make the profile {name} from {from}"),
            Self::DeleteProfile { name } => format!("delete the profile {name}"),
            Self::RenameProfile { from, to } => format!("rename the profile {from} to {to}"),
            Self::UseProfile { name: Some(name) } => format!("use the profile {name}"),
            Self::UseProfile { name: None } => "go back to the default".to_string(),
        };
        match self.profile() {
            Some(profile) => format!("{title} in the profile {profile}"),
            None => title,
        }
    }
}

/// A line a change writes, replaces or removes, for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineChange {
    pub file: PathBuf,
    /// The line's number in the file now; `None` in a file Housekeeper writes whole, and for a line added at the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The line as it is now; `None` for a new line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    /// The line as it will be; `None` for a line taken out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
}

/// A change to the environment, planned for review (D63).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnvReview {
    /// As JSON, without the value when it sets a secret (D65).
    #[serde(serialize_with = "without_secret")]
    pub change: EnvChange,
    /// What the files will say differently; a line that sets a secret is shown without its value.
    pub lines: Vec<LineChange>,
    /// Each run as the user, each that changes a file keeping a copy of it first.
    pub steps: Vec<Step>,
    pub blockers: Vec<String>,
    pub cautions: Vec<String>,
}

impl EnvReview {
    /// Why it cannot be carried out: the plan is blocked, or has nothing to do.
    pub fn refusal(&self) -> Option<String> {
        if !self.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", self.blockers.join("; ")))
        } else if self.steps.is_empty() {
            Some("there is nothing to change".into())
        } else {
            None
        }
    }
}

/// `change`, with `secret: true` in place of the value when it sets a secret (D65).
fn without_secret<S: Serializer>(change: &EnvChange, serializer: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct SetSecret<'a> {
        kind: &'static str,
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        reach: Option<Reach>,
        #[serde(skip_serializing_if = "Option::is_none")]
        profile: Option<&'a str>,
        secret: bool,
    }
    match change {
        EnvChange::SetVariable {
            name, reach, profile, ..
        } if is_secret(name) => SetSecret {
            kind: "set-variable",
            name,
            reach: *reach,
            profile: profile.as_deref(),
            secret: true,
        }
        .serialize(serializer),
        _ => change.serialize(serializer),
    }
}

/// One of Housekeeper's entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum Entry {
    Variable {
        name: String,
        value: String,
        reach: Reach,
    },
    /// A variable whose value the keyring keeps (D65), for the shells. The keyring files it under `key` when that is
    /// given (a profile's secret, D81), else under `name`.
    Secret {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    Alias {
        name: String,
        value: String,
    },
    Path {
        folder: PathBuf,
        end: bool,
        reach: Reach,
    },
}

/// Housekeeper's record of its entries and of the files it wrote from them (D63).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    schema: u32,
    /// The default entries: written to the files whichever profile is active.
    #[serde(default)]
    entries: Vec<Entry>,
    /// Each file written from them, with its SHA-256 checksum as written.
    #[serde(default)]
    written: BTreeMap<PathBuf, String>,
    /// The profiles (D81); only the active one's entries are written to the files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    profiles: Vec<Profile>,
    /// The name of the active profile; `None`: the default alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active: Option<String>,
}

/// A named set of entries, written to the files while it is the active profile (D81).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Profile {
    /// What the keyring files its secrets under, so renaming the profile loses none: `profile-<id>:<NAME>`.
    id: u32,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    #[serde(default)]
    entries: Vec<Entry>,
}

fn record_file(host: &Host) -> PathBuf {
    host.state_home().join("housekeeper").join("environment.json")
}

/// Housekeeper's record of its entries, and its file's text (`None`: there is none yet).
fn load_record(host: &Host) -> Result<(Record, Option<String>), String> {
    let path = record_file(host);
    let text = host.read_optional(&path).map_err(|e| e.to_string())?;
    let record = match &text {
        Some(text) => serde_json::from_str::<Record>(text).map_err(|e| {
            format!(
                "Housekeeper's record of its entries, {}, cannot be read: {e}",
                path.display()
            )
        })?,
        None => Record::default(),
    };
    if record.schema > RECORD_SCHEMA {
        return Err(format!(
            "Housekeeper's record of its entries, {}, was written by a newer Housekeeper",
            path.display()
        ));
    }
    Ok((record, text))
}

impl Housekeeper {
    /// How `change` would be made (D63), from the startup files as they are now: the lines it writes, replaces or
    /// removes, the steps (each run as the user), what blocks it and what to know. Reads only.
    pub fn plan_environment_change(&self, change: EnvChange) -> EnvReview {
        let login = self.platform.login_path(&self.host);
        let environment = read(&self.host, &login, &self.platform.environment_files(&self.host));
        self.plan_change_in(change, login, environment)
    }

    /// How `change` would be made to the startup files as `environment` read them, `login` being the `PATH` a login
    /// starts with.
    pub(super) fn plan_change_in(&self, change: EnvChange, login: Vec<PathBuf>, environment: Environment) -> EnvReview {
        let mut review = EnvReview {
            change,
            lines: Vec::new(),
            steps: Vec::new(),
            blockers: Vec::new(),
            cautions: Vec::new(),
        };
        let Some(files) = self.platform.own_environment(&self.host) else {
            review
                .blockers
                .push("this system has no files Housekeeper can keep environment entries in".into());
            return review;
        };
        let (record, record_text) = match load_record(&self.host) {
            Ok(loaded) => loaded,
            Err(why) => {
                review.blockers.push(why);
                return review;
            }
        };
        let own = own_paths(&self.host, &files);
        let change = review.change.clone();
        let mut planner = Planner {
            host: &self.host,
            files: &files,
            keyring: self.platform.keyring(),
            home: self.host.canonical(self.host.home()),
            own,
            login,
            environment,
            entries: record.entries.clone(),
            profiles: record.profiles.clone(),
            active: record.active.clone(),
            edits: Vec::new(),
            store: None,
            review,
        };
        planner.apply(&change);
        planner.finish(&record, record_text.as_deref())
    }

    /// Whether `reviewed` still describes the startup files (D37): planning the change again gives the same plan.
    /// `Err` says what changed.
    pub fn environment_still_as_reviewed(&self, reviewed: &EnvReview) -> Result<(), String> {
        let now = self.plan_environment_change(reviewed.change.clone());
        if now.steps != reviewed.steps || now.blockers != reviewed.blockers {
            return Err("planning it again gives a different plan (a startup file changed)".into());
        }
        Ok(())
    }
}

/// A line of the user's that sets one thing plainly, so it can change in place.
struct Line {
    location: Location,
    /// Trimmed, as the step checks it; for a line that sets a secret, as the plan shows it: without the value.
    text: String,
    /// As written.
    raw: String,
    syntax: Syntax,
    /// For a line that sets a secret: the checksum of the line, trimmed, which the step checks instead of `text`.
    sha256: Option<String>,
}

/// A line of the user's to replace (`with`) or take out.
struct Edit {
    location: Location,
    text: String,
    with: Option<String>,
    syntax: Syntax,
    sha256: Option<String>,
}

struct Planner<'a> {
    host: &'a Host,
    files: &'a OwnFiles,
    keyring: Option<&'a dyn Keyring>,
    /// The home folder with its symlinks resolved, as the startup files' paths are.
    home: PathBuf,
    /// Housekeeper's files with their symlinks resolved: their lines are its entries, not the user's.
    own: Vec<PathBuf>,
    /// The `PATH` a login starts with.
    login: Vec<PathBuf>,
    environment: Environment,
    entries: Vec<Entry>,
    /// The profiles and the name of the active one (D81).
    profiles: Vec<Profile>,
    active: Option<String>,
    edits: Vec<Edit>,
    /// The step that keeps a secret's value in the keyring, which comes first.
    store: Option<Step>,
    review: EnvReview,
}

impl<'a> Planner<'a> {
    fn apply(&mut self, change: &EnvChange) {
        if let Some(profile) = change.profile() {
            return self.apply_in_profile(profile, change);
        }
        match change {
            EnvChange::SetVariable { name, value, reach, .. } => self.set_variable(name, value, *reach),
            EnvChange::UnsetVariable { name, .. } => self.unset_variable(name),
            EnvChange::SetAlias { name, value, .. } => self.set_alias(name, value),
            EnvChange::UnsetAlias { name, .. } => self.unset_alias(name),
            EnvChange::AddPath {
                folder,
                end,
                moves,
                reach,
                ..
            } => self.add_path(folder, *end, *moves, *reach),
            EnvChange::RemovePath { folder, .. } => self.remove_path(folder),
            EnvChange::DropRepeats { folder } => self.drop_repeats(folder),
            EnvChange::Share { name, alias, reach } => self.share(name, *alias, *reach),
            EnvChange::MoveToKeyring { name } => self.move_to_keyring(name),
            EnvChange::CreateProfile { .. }
            | EnvChange::DeleteProfile { .. }
            | EnvChange::RenameProfile { .. }
            | EnvChange::UseProfile { .. } => self.apply_to_profiles(change),
        }
    }

    fn block(&mut self, why: impl Into<String>) {
        self.review.blockers.push(why.into());
    }

    fn caution(&mut self, what: impl Into<String>) {
        self.review.cautions.push(what.into());
    }

    fn set_variable(&mut self, name: &str, value: &str, reach: Option<Reach>) {
        if !self.variable_name(name, "set") {
            return;
        }
        if value.contains(['\n', '\0']) {
            return self.block("the value holds a line break");
        }
        if is_secret(name) {
            return self.set_secret(name, value, reach);
        }
        let mut set_by_user = false;
        for setting in self.user_settings(|sets| matches!(sets, Sets::Variable { name: n, .. } if n == name)) {
            if matches!(&setting.sets, Sets::Variable { value: Some(v), .. } if v == value) {
                set_by_user = true;
                continue;
            }
            let line = self
                .line(&setting)
                .and_then(|line| match with_value(&line, name, value) {
                    Some(with) => Ok((line, with)),
                    None => Err("Housekeeper cannot write this value in this kind of line".to_string()),
                });
            match line {
                Ok((line, with)) => {
                    self.replace(line, with);
                    set_by_user = true;
                }
                Err(why) => self.caution(format!("{} also sets {name} and stays as it is: {why}", at(&setting))),
            }
        }
        let own = self
            .entries
            .iter_mut()
            .find(|entry| matches!(entry, Entry::Variable { name: n, .. } if n == name));
        let reach = match own {
            Some(Entry::Variable {
                value: own_value,
                reach: own_reach,
                ..
            }) => {
                *own_value = value.to_string();
                *own_reach = reach.map_or(*own_reach, |reach| own_reach.with(reach));
                Some(*own_reach)
            }
            _ if reach.is_some() || !set_by_user => {
                let reach = reach.unwrap_or(Reach::Everywhere);
                self.entries.push(Entry::Variable {
                    name: name.to_string(),
                    value: value.to_string(),
                    reach,
                });
                Some(reach)
            }
            _ => None,
        };
        if reach.is_some_and(Reach::menu) {
            if self.files.menu.is_none() {
                self.caution("this system has no file for the apps started from the menu, so only shells get it");
            } else if menu_value(value).is_none() {
                self.caution(
                    "the apps started from the menu do not get it: their file cannot hold a value with `$` or a \
                     backquote",
                );
            }
        }
    }

    /// Keeps a secret's value in the keyring and takes out the user's lines that set it (D65): Housekeeper's own entry
    /// reads it from the keyring, for the shells only.
    fn set_secret(&mut self, name: &str, value: &str, reach: Option<Reach>) {
        if reach == Some(Reach::Menu) {
            return self
                .block("the apps started from the menu cannot get a secret: their file cannot read the keyring");
        }
        let Some(keyring) = self.usable_keyring() else {
            return;
        };
        for setting in self.user_settings(|sets| matches!(sets, Sets::Variable { name: n, .. } if n == name)) {
            match self.line(&setting) {
                Ok(line) => self.take_out(line),
                Err(why) => self.caution(format!("{} also sets {name} and stays as it is: {why}", at(&setting))),
            }
        }
        self.keep_in_keyring(keyring, name, value);
        if reach == Some(Reach::Everywhere) {
            self.caution("the apps started from the menu do not get it: their file cannot read the keyring");
        }
    }

    /// Takes the secret `name` out of the lines of the user's that write it in plain text, keeping the value they give
    /// in the keyring (D65). Every such line in the home folder must set it plainly, to the same value.
    fn move_to_keyring(&mut self, name: &str) {
        if !script::is_name(name) {
            return self.block(format!("{name} is not a variable's name"));
        }
        if !is_secret(name) {
            return self.block(format!(
                "{name}'s name does not say it holds a secret; only secrets are kept in the keyring"
            ));
        }
        let Some(keyring) = self.usable_keyring() else {
            return;
        };
        let mut kept: Option<(String, String)> = None;
        for setting in self.user_settings(|sets| matches!(sets, Sets::Variable { name: n, .. } if n == name)) {
            let line = match self.line(&setting) {
                Ok(line) => line,
                Err(why) if !setting.location.file.starts_with(&self.home) => {
                    self.caution(format!("{} also sets {name} and stays as it is: {why}", at(&setting)));
                    continue;
                }
                Err(why) => {
                    return self.block(format!(
                        "{} sets {name}, and Housekeeper cannot take it out: {why}",
                        at(&setting)
                    ));
                }
            };
            let Some(value) = plain_value_of(&line, &self.host.home().to_string_lossy()) else {
                return self.block(format!(
                    "{} sets {name} from other variables, which only running the files would tell",
                    at(&setting)
                ));
            };
            match &kept {
                Some((first, earlier)) if *first != value => {
                    return self.block(format!("{earlier} and {} set {name} to different values", at(&setting)));
                }
                Some(_) => {}
                None => kept = Some((value, at(&setting))),
            }
            self.take_out(line);
        }
        match kept {
            Some((value, _)) => self.keep_in_keyring(keyring, name, &value),
            None => self.block(format!("no line of yours sets {name}")),
        }
    }

    /// The keyring, when it can keep a value now; otherwise the plan is blocked, saying why.
    fn usable_keyring(&mut self) -> Option<&'a dyn Keyring> {
        let Some(keyring) = self.keyring else {
            self.block("this system has no keyring Housekeeper can keep secrets in");
            return None;
        };
        match keyring.missing(self.host) {
            Some(why) => {
                self.block(why);
                None
            }
            None => Some(keyring),
        }
    }

    /// Housekeeper's entry that reads `name` from the keyring, and the step that keeps `value` there.
    fn keep_in_keyring(&mut self, keyring: &dyn Keyring, name: &str, value: &str) {
        self.entries
            .retain(|entry| !matches!(entry, Entry::Variable { name: n, .. } if n == name));
        if !self
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::Secret { name: n, key: None } if n == name))
        {
            self.entries.push(Entry::Secret {
                name: name.to_string(),
                key: None,
            });
        }
        self.store = Some(user_step(Action::StoreSecret {
            name: name.to_string(),
            argv: keyring.store(name),
            value: SecretValue::new(value),
        }));
        self.caution(
            "the value goes into the keyring, never into a file; a shell reads it from there as it starts, so one \
             started where the keyring is locked or cannot be reached (an SSH login, often) does not get it",
        );
    }

    fn unset_variable(&mut self, name: &str) {
        if !self.variable_name(name, "remove") {
            return;
        }
        let settings = self.user_settings(|sets| matches!(sets, Sets::Variable { name: n, .. } if n == name));
        let before = self.entries.len();
        let kept_secret = self
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::Secret { name: n, key: None } if n == name));
        self.entries.retain(|entry| match entry {
            Entry::Variable { name: n, .. } | Entry::Secret { name: n, .. } => n != name,
            _ => true,
        });
        let mut removed = self.entries.len() != before;
        if kept_secret {
            self.caution(
                "its value stays in the keyring, so undoing this gives it back; a passwords app can delete it",
            );
        }
        for setting in &settings {
            match self.line(setting) {
                Ok(line) => {
                    self.take_out(line);
                    removed = true;
                }
                Err(why) => self.caution(format!("{} also sets {name} and stays as it is: {why}", at(setting))),
            }
        }
        if !removed {
            self.block(if settings.is_empty() {
                format!("no startup file sets {name}")
            } else {
                format!("only lines Housekeeper does not change set {name}")
            });
        }
    }

    /// Whether `name` can be a variable's: `PATH` changes with `housekeeper path`.
    fn variable_name(&mut self, name: &str, doing: &str) -> bool {
        if !script::is_name(name) {
            self.block(format!("{name} is not a variable's name"));
            false
        } else if name == "PATH" {
            self.block(format!(
                "PATH is not {doing} whole: `housekeeper path` puts folders on it and takes them off"
            ));
            false
        } else {
            true
        }
    }

    fn set_alias(&mut self, name: &str, value: &str) {
        if !alias_name(name) {
            return self.block(format!("{name} is not an alias's name"));
        }
        if value.contains(['\n', '\0']) {
            return self.block("the value holds a line break");
        }
        let mut set_by_user = false;
        for setting in self.user_settings(|sets| matches!(sets, Sets::Alias { name: n, .. } if n == name)) {
            if matches!(&setting.sets, Sets::Alias { value: v, .. } if v == value) {
                set_by_user = true;
                continue;
            }
            let line = self
                .line(&setting)
                .and_then(|line| match with_value(&line, name, value) {
                    Some(with) => Ok((line, with)),
                    None => Err("Housekeeper cannot write this value in this kind of line".to_string()),
                });
            match line {
                Ok((line, with)) => {
                    self.replace(line, with);
                    set_by_user = true;
                }
                Err(why) => self.caution(format!(
                    "{} also sets the alias {name} and stays as it is: {why}",
                    at(&setting)
                )),
            }
        }
        let own = self
            .entries
            .iter_mut()
            .find(|entry| matches!(entry, Entry::Alias { name: n, .. } if n == name));
        match own {
            Some(Entry::Alias { value: own_value, .. }) => *own_value = value.to_string(),
            _ if !set_by_user => self.entries.push(Entry::Alias {
                name: name.to_string(),
                value: value.to_string(),
            }),
            _ => {}
        }
    }

    fn unset_alias(&mut self, name: &str) {
        let settings = self.user_settings(|sets| matches!(sets, Sets::Alias { name: n, .. } if n == name));
        let before = self.entries.len();
        self.entries
            .retain(|entry| !matches!(entry, Entry::Alias { name: n, .. } if n == name));
        let mut removed = self.entries.len() != before;
        for setting in &settings {
            match self.line(setting) {
                Ok(line) => {
                    self.take_out(line);
                    removed = true;
                }
                Err(why) => self.caution(format!(
                    "{} also sets the alias {name} and stays as it is: {why}",
                    at(setting)
                )),
            }
        }
        if !removed {
            self.block(if settings.is_empty() {
                format!("no startup file sets the alias {name}")
            } else {
                format!("only lines Housekeeper does not change set the alias {name}")
            });
        }
    }

    fn add_path(&mut self, folder: &Path, end: bool, moves: bool, reach: Option<Reach>) {
        if !self.path_folder(folder) {
            return;
        }
        if !self.host.is_dir(folder) {
            self.caution(format!(
                "{} is not a folder that exists; shells skip it until it does",
                folder.display()
            ));
        }
        let real = self.host.canonical(folder);
        let lines = self.path_lines(&real);
        let own = self
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::Path { folder: f, .. } if self.host.canonical(f) == real));
        let on_path = !lines.is_empty()
            || own.is_some()
            || self
                .environment
                .paths
                .iter()
                .flat_map(|path| &path.folders)
                .any(|found| self.host.canonical(&found.folder) == real);
        if moves && !on_path {
            return self.block(format!(
                "{} is not on PATH: `housekeeper path add` puts it there",
                folder.display()
            ));
        }
        // The line that puts it where asked, when a plain line of the user's does.
        let mut kept = None;
        match own {
            Some(at) => {
                // Last in the file, so it is the last to change `PATH` and ends up first, or last.
                let own_reach = match self.entries.remove(at) {
                    Entry::Path { reach, .. } => reach,
                    _ => Reach::Everywhere,
                };
                self.entries.push(Entry::Path {
                    folder: folder.to_path_buf(),
                    end,
                    reach: reach.map_or(own_reach, |reach| own_reach.with(reach)),
                });
            }
            None => {
                if reach.is_none() {
                    kept = self.keep_line(&lines, &real, end);
                }
                if kept.is_none() {
                    self.entries.push(Entry::Path {
                        folder: folder.to_path_buf(),
                        end,
                        reach: reach.unwrap_or(Reach::Everywhere),
                    });
                }
            }
        }
        for setting in lines.iter().filter(|setting| Some(&setting.location) != kept.as_ref()) {
            if moves {
                self.take_folder_out(setting, &real);
            } else {
                self.caution(format!("{} also puts it on PATH", at(setting)));
            }
        }
        if (moves || end) && self.login.iter().any(|login| self.host.canonical(login) == real) {
            self.caution("it is also on the PATH every login starts with, which Housekeeper does not change");
        }
    }

    /// The plain line of the user's that puts only `real` on `PATH`, moved to the front or the `end` when it is not
    /// there already; `None` when there is none that can be.
    fn keep_line(&mut self, lines: &[Setting], real: &Path, end: bool) -> Option<Location> {
        for setting in lines {
            let Sets::Path { before, after, .. } = &setting.sets else {
                continue;
            };
            if !only(&setting.sets, self.host, real) {
                continue;
            }
            let Ok(line) = self.line(setting) else {
                continue;
            };
            let location = line.location.clone();
            if after.is_empty() == !end {
                return Some(location);
            }
            let folders: Vec<PathBuf> = before.iter().chain(after).cloned().collect();
            let (before, after) = if end {
                (Vec::new(), folders)
            } else {
                (folders, Vec::new())
            };
            if let Some(with) = self.with_folders(&line, &before, &after) {
                self.replace(line, with);
                return Some(location);
            }
        }
        None
    }

    fn remove_path(&mut self, folder: &Path) {
        if !self.path_folder(folder) {
            return;
        }
        let real = self.host.canonical(folder);
        let before = self.entries.len();
        let host = self.host;
        self.entries
            .retain(|entry| !matches!(entry, Entry::Path { folder: f, .. } if host.canonical(f) == real));
        let mut removed = self.entries.len() != before;
        let lines = self.path_lines(&real);
        for setting in &lines {
            removed |= self.take_folder_out(setting, &real);
        }
        let login = self.login.iter().any(|login| self.host.canonical(login) == real);
        if login {
            self.caution("it is also on the PATH every login starts with, which Housekeeper does not change");
        }
        if !removed {
            self.block(if lines.is_empty() && !login {
                format!("no startup file puts {} on PATH", folder.display())
            } else {
                format!(
                    "only lines Housekeeper does not change put {} on PATH",
                    folder.display()
                )
            });
        }
    }

    fn drop_repeats(&mut self, folder: &Path) {
        if !self.path_folder(folder) {
            return;
        }
        let real = self.host.canonical(folder);
        let repeats = repeats(&self.environment.paths, self.host, &real);
        let lines: Vec<Setting> = self
            .path_lines(&real)
            .into_iter()
            .filter(|setting| repeats.contains(&setting.location))
            .collect();
        let mut removed = false;
        for setting in &lines {
            removed |= self.take_folder_out(setting, &real);
        }
        if !removed {
            self.block(if lines.is_empty() {
                format!(
                    "no line of yours puts {} on PATH again where an earlier copy already is",
                    folder.display()
                )
            } else {
                format!(
                    "only lines Housekeeper does not change put {} on PATH again",
                    folder.display()
                )
            });
        }
    }

    fn share(&mut self, name: &str, alias: bool, reach: Reach) {
        if alias {
            if !alias_name(name) {
                return self.block(format!("{name} is not an alias's name"));
            }
            if reach != Reach::Shells {
                return self.block("an alias is for shells only");
            }
        } else {
            if !self.variable_name(name, "shared") {
                return;
            }
            if is_secret(name) {
                return self.block(format!(
                    "{name}'s name says it holds a secret, and Housekeeper does not write secrets to startup files (D65)"
                ));
            }
        }
        let value = match shared_value(&self.environment.settings, name, alias) {
            Ok(value) => value,
            Err(why) => return self.block(why),
        };
        if reach.menu() {
            if self.files.menu.is_none() {
                return self.block("this system has no file for the apps started from the menu");
            }
            if menu_value(&value).is_none() {
                return self.block("the apps started from the menu cannot get a value with `$` or a backquote");
            }
        }
        let command = if alias { "alias set" } else { "env set" };
        let own = self.entries.iter_mut().find(|entry| match entry {
            Entry::Variable { name: n, .. } => !alias && n == name,
            Entry::Alias { name: n, .. } => alias && n == name,
            Entry::Secret { .. } | Entry::Path { .. } => false,
        });
        match own {
            Some(Entry::Variable {
                value: own_value,
                reach: own_reach,
                ..
            }) if *own_value == value => *own_reach = own_reach.with(reach),
            Some(Entry::Alias { value: own_value, .. }) if *own_value == value => {}
            Some(_) => {
                return self.block(format!(
                    "Housekeeper's own entry gives it another value; `housekeeper {command}` changes it"
                ));
            }
            None if alias => self.entries.push(Entry::Alias {
                name: name.to_string(),
                value,
            }),
            None => self.entries.push(Entry::Variable {
                name: name.to_string(),
                value,
                reach,
            }),
        }
        self.caution(format!(
            "the lines that set it now stay as they are; `housekeeper {command}` changes them and Housekeeper's entry \
             together"
        ));
    }

    /// Whether `folder` can go on `PATH`.
    fn path_folder(&mut self, folder: &Path) -> bool {
        let text = folder.to_string_lossy();
        if !folder.is_absolute() {
            self.block(format!("{} is not an absolute path", folder.display()));
            false
        } else if text.contains([':', '\n', '\0']) {
            self.block("a folder whose name holds `:` or a line break cannot go on PATH");
            false
        } else {
            true
        }
    }

    /// The user's lines that put `real` on `PATH`.
    fn path_lines(&self, real: &Path) -> Vec<Setting> {
        self.user_settings(|sets| match sets {
            Sets::Path { before, after, .. } => before
                .iter()
                .chain(after)
                .any(|folder| self.host.canonical(folder) == *real),
            _ => false,
        })
    }

    /// Takes `real` out of the line `setting`: the line goes when it puts only that folder on `PATH`, else it is
    /// written again without it. A line that cannot be changed stays, with a caution. Whether it was taken out.
    fn take_folder_out(&mut self, setting: &Setting, real: &Path) -> bool {
        let line = match self.line(setting) {
            Ok(line) => line,
            Err(why) => {
                self.caution(format!(
                    "{} also puts it on PATH and stays as it is: {why}",
                    at(setting)
                ));
                return false;
            }
        };
        let Sets::Path {
            before,
            after,
            replaces,
        } = &setting.sets
        else {
            return false;
        };
        if only(&setting.sets, self.host, real) {
            self.take_out(line);
            return true;
        }
        let other = |folders: &[PathBuf]| -> Vec<PathBuf> {
            folders
                .iter()
                .filter(|folder| self.host.canonical(folder) != real)
                .cloned()
                .collect()
        };
        let with = if *replaces {
            None
        } else {
            self.with_folders(&line, &other(before), &other(after))
        };
        match with {
            Some(with) => {
                self.replace(line, with);
                true
            }
            None => {
                self.caution(format!(
                    "{} also puts it on PATH and stays as it is: Housekeeper cannot write this kind of line again \
                     without it",
                    at(setting)
                ));
                false
            }
        }
    }

    /// The settings of the user's lines (not Housekeeper's) whose `Sets` is `wanted`.
    fn user_settings(&self, wanted: impl Fn(&Sets) -> bool) -> Vec<Setting> {
        self.environment
            .settings
            .iter()
            .filter(|setting| !self.own.contains(&setting.location.file) && wanted(&setting.sets))
            .cloned()
            .collect()
    }

    /// The line `setting` is on, when it sets that one thing plainly and Housekeeper may change it; `Err` says why
    /// not.
    fn line(&self, setting: &Setting) -> Result<Line, String> {
        let location = &setting.location;
        if !location.file.starts_with(&self.home) {
            return Err("it is outside your home folder, where Housekeeper never writes".into());
        }
        if setting.computed {
            return Err("only running it would tell what it sets".into());
        }
        if setting.conditional {
            return Err("it runs only under a condition".into());
        }
        let syntax = self
            .environment
            .files
            .iter()
            .find(|file| file.path == location.file)
            .map(|file| file.syntax)
            .ok_or_else(|| "its file was not read".to_string())?;
        let changed = || "it changed while Housekeeper read it".to_string();
        let raw = self
            .host
            .read_optional(&location.file)
            .ok()
            .flatten()
            .and_then(|file| {
                let index = location.line.checked_sub(1)?;
                file.lines().nth(index).map(str::to_string)
            })
            // The reader does not keep a line that sets a secret (D65): what it sets is checked below instead.
            .filter(|raw| setting.text.as_ref().is_none_or(|text| raw.trim() == text))
            .ok_or_else(changed)?;
        if raw.trim_end().ends_with('\\') {
            return Err("it goes on over the next line".into());
        }
        let parsed = parse_as(&raw, syntax);
        let [statement] = parsed.statements.as_slice() else {
            return Err("it does something else on the same line".into());
        };
        let (text, sha256) = match (&setting.text, &statement.action, &setting.sets) {
            (Some(text), _, _) => (text.clone(), None),
            (None, script::Action::Set { name, .. }, Sets::Variable { name: secret, .. }) if name == secret => {
                let trimmed = raw.trim();
                (without_value(trimmed, name), Some(sha256_of(trimmed.as_bytes())))
            }
            (None, _, _) => return Err(changed()),
        };
        Ok(Line {
            location: location.clone(),
            text,
            raw,
            syntax,
            sha256,
        })
    }

    fn replace(&mut self, line: Line, with: String) {
        if with.trim() != line.text {
            self.edit(line, Some(with));
        }
    }

    fn take_out(&mut self, line: Line) {
        self.edit(line, None);
    }

    fn edit(&mut self, line: Line, with: Option<String>) {
        if self.edits.iter().all(|edit| edit.location != line.location) {
            self.edits.push(Edit {
                location: line.location,
                text: line.text,
                with,
                syntax: line.syntax,
                sha256: line.sha256,
            });
        }
    }

    /// `line`, a plain `PATH=` line, written again to put `before` ahead of what `PATH` held and `after` behind it;
    /// `None` when its value names other variables (which would be lost), or it is not a kind of line Housekeeper
    /// writes.
    fn with_folders(&self, line: &Line, before: &[PathBuf], after: &[PathBuf]) -> Option<String> {
        let parsed = parse_as(&line.raw, line.syntax);
        let [statement] = parsed.statements.as_slice() else {
            return None;
        };
        let script::Action::Set { name, value, .. } = &statement.action else {
            return None;
        };
        let plain = value.iter().flatten().all(|piece| match piece {
            Piece::Text(_) | Piece::Quoted(_) | Piece::Home => true,
            Piece::Var(name) => name == "PATH" || name == "HOME",
            _ => false,
        });
        if name != "PATH" || !plain {
            return None;
        }
        let prefix = &line.raw[..assigned(&line.raw, "PATH")?];
        match line.syntax {
            Syntax::Sh => {
                let parts: Vec<String> = before
                    .iter()
                    .map(|folder| sh_folder(self.host, folder))
                    .chain(std::iter::once("$PATH".to_string()))
                    .chain(after.iter().map(|folder| sh_folder(self.host, folder)))
                    .collect();
                Some(format!("{prefix}\"{}\"", parts.join(":")))
            }
            Syntax::ExpandedAssignments => {
                let folder =
                    |folder: &PathBuf| Some(folder.to_string_lossy().into_owned()).filter(|text| plain_value(text));
                let parts: Option<Vec<String>> = before
                    .iter()
                    .map(folder)
                    .chain(std::iter::once(Some("${PATH}".to_string())))
                    .chain(after.iter().map(folder))
                    .collect();
                parts.map(|parts| format!("{prefix}{}", parts.join(":")))
            }
            Syntax::Fish | Syntax::Assignments => None,
        }
    }

    /// The plan: the steps for the lines changed in place, Housekeeper's files written again from its entries, the
    /// line that loads its shells' file, then its record.
    fn finish(mut self, record: &Record, record_text: Option<&str>) -> EnvReview {
        let (host, files) = (self.host, self.files);
        // The value goes into the keyring before any line that holds it comes out.
        let mut steps: Vec<Step> = self.store.take().into_iter().collect();
        let mut lines = Vec::new();
        let (mut shells, mut menu) = (false, false);
        self.edits
            .sort_by(|a, b| (&a.location.file, b.location.line).cmp(&(&b.location.file, a.location.line)));
        for edit in &self.edits {
            match edit.syntax {
                Syntax::Sh | Syntax::Fish => shells = true,
                Syntax::Assignments | Syntax::ExpandedAssignments => menu = true,
            }
            lines.push(LineChange {
                file: edit.location.file.clone(),
                line: Some(edit.location.line),
                old: Some(edit.text.clone()),
                new: edit.with.clone(),
            });
            steps.push(user_step(Action::EditLine {
                path: edit.location.file.clone(),
                line: edit.location.line,
                text: edit.text.clone(),
                with: edit.with.clone(),
                sha256: edit.sha256.clone(),
            }));
        }
        let mut written = record.written.clone();
        let effective = self.effective_entries();
        let rendered = [
            (Some(&files.shells), render_shells(host, self.keyring, &effective), true),
            (files.fish.as_ref(), render_fish(self.keyring, &effective), true),
            (files.menu.as_ref(), render_menu(&effective), false),
        ];
        let mut writes_shells = false;
        for (path, new, for_shells) in rendered {
            let Some(path) = path else {
                continue;
            };
            let now = match host.read_optional(path) {
                Ok(now) => now,
                Err(e) => {
                    self.block(e.to_string());
                    continue;
                }
            };
            let sha256 = now.as_deref().map(|text| sha256_of(text.as_bytes()));
            if sha256.is_some() && sha256.as_ref() != record.written.get(path) {
                self.block(format!(
                    "{} is not as Housekeeper last wrote it (it changed, or Housekeeper did not write it); \
                     Housekeeper writes it whole, so move what you added to it into your own startup files first",
                    path.display()
                ));
            }
            if now.as_deref() == Some(new.as_str()) || (now.is_none() && new.lines().count() == 1) {
                if now.is_none() {
                    written.remove(path);
                }
                continue;
            }
            if path == &files.shells {
                writes_shells = true;
            }
            if for_shells {
                shells = true;
            } else {
                menu = true;
            }
            diff(path, now.as_deref().unwrap_or_default(), &new, &mut lines);
            written.insert(path.clone(), sha256_of(new.as_bytes()));
            steps.push(user_step(Action::ReplaceFile {
                path: path.clone(),
                contents: new,
                sha256,
            }));
        }
        let has_shell_entries = render_shells(host, self.keyring, &effective).lines().count() > 1;
        if has_shell_entries {
            let file = format!("\"{}\"", sh_folder(host, &files.shells));
            let command = format!("[ -f {file} ] && . {file}");
            for loader in &files.loaders {
                let path = host.canonical(loader);
                let now = match host.read_optional(&path) {
                    Ok(now) => now.unwrap_or_default(),
                    Err(e) => {
                        self.block(e.to_string());
                        continue;
                    }
                };
                if now.lines().any(|line| line.trim() == command) {
                    continue;
                }
                let gap = if now.is_empty() {
                    ""
                } else if now.ends_with('\n') {
                    "\n"
                } else {
                    "\n\n"
                };
                for new in [LOADER_COMMENT, command.as_str()] {
                    lines.push(LineChange {
                        file: path.clone(),
                        line: None,
                        old: None,
                        new: Some(new.to_string()),
                    });
                }
                shells = true;
                steps.push(user_step(Action::AppendText {
                    path,
                    text: format!("{gap}{LOADER_COMMENT}\n{command}\n"),
                }));
            }
        }
        let new_record = Record {
            schema: if self.profiles.is_empty() && self.active.is_none() {
                1
            } else {
                RECORD_SCHEMA
            },
            entries: self.entries.clone(),
            written,
            profiles: self.profiles.clone(),
            active: self.active.clone(),
        };
        if new_record.entries != record.entries
            || new_record.written != record.written
            || new_record.profiles != record.profiles
            || new_record.active != record.active
        {
            match serde_json::to_string_pretty(&new_record) {
                Ok(json) => steps.push(user_step(Action::ReplaceFile {
                    path: record_file(host),
                    contents: format!("{json}\n"),
                    sha256: record_text.map(|text| sha256_of(text.as_bytes())),
                })),
                Err(e) => self.block(e.to_string()),
            }
        }
        if writes_shells && has_shell_entries {
            self.login_cautions();
        }
        if shells {
            self.caution("shells started from now on get it; those open now keep what they have");
        }
        if menu {
            self.caution("the apps started from the menu get it once you log out and back in");
        }
        // Undo puts files back; what the keyring keeps stays.
        if steps.len() > 1 && matches!(steps.first().map(|step| &step.action), Some(Action::StoreSecret { .. })) {
            self.caution("undoing this change puts the files back as they were; the keyring keeps the value");
        }
        self.review.lines = lines;
        self.review.steps = steps;
        self.review
    }

    /// A caution for each login shell that does not read a file that loads Housekeeper's shells' file.
    fn login_cautions(&mut self) {
        let loaders: Vec<PathBuf> = self
            .files
            .loaders
            .iter()
            .map(|path| self.host.canonical(path))
            .collect();
        let mut cautions = Vec::new();
        for (reader, name) in [(Reader::BashLogin, "a login bash"), (Reader::ZshLogin, "a login zsh")] {
            let read: Vec<&PathBuf> = self
                .environment
                .files
                .iter()
                .filter(|file| file.seen_by.contains(&reader))
                .map(|file| &file.path)
                .collect();
            if !read.is_empty() && !read.iter().any(|path| loaders.contains(path)) {
                cautions.push(format!(
                    "{name} (a console or SSH login) does not read {}, so it does not get these unless its own \
                     startup file loads it",
                    loaders
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(" or ")
                ));
            }
        }
        self.review.cautions.extend(cautions);
    }
}

fn user_step(action: Action) -> Step {
    Step {
        by: Actor::User,
        action,
    }
}

/// `file:line`.
fn at(setting: &Setting) -> String {
    format!("{}:{}", setting.location.file.display(), setting.location.line)
}

/// Housekeeper's own files, with their symlinks resolved as the startup files' paths are.
pub(super) fn own_paths(host: &Host, files: &OwnFiles) -> Vec<PathBuf> {
    std::iter::once(&files.shells)
        .chain(&files.fish)
        .chain(&files.menu)
        .map(|path| host.canonical(path))
        .collect()
}

/// The value the shells' startup files give `name` (an alias when `alias`): every line a shell reads that sets it
/// must set it plainly, and to the same value. `Err` says why there is none to share.
pub(super) fn shared_value(settings: &[Setting], name: &str, alias: bool) -> Result<String, String> {
    let what = if alias {
        format!("the alias {name}")
    } else {
        name.to_string()
    };
    let mut shared: Option<(&str, &Setting)> = None;
    for setting in settings
        .iter()
        .filter(|setting| setting.seen_by.iter().any(|reader| reader.shell().is_some()))
    {
        let value = match &setting.sets {
            Sets::Variable { name: n, value, .. } if !alias && n == name => value.as_deref(),
            Sets::Alias { name: n, value } if alias && n == name => Some(value.as_str()),
            _ => continue,
        };
        let Some(value) = value.filter(|_| !setting.conditional && !setting.computed) else {
            return Err(format!(
                "{} sets {what} only under a condition, or to what only running it tells",
                at(setting)
            ));
        };
        match shared {
            Some((first, earlier)) if first != value => {
                return Err(format!(
                    "{} and {} set {what} to different values",
                    at(earlier),
                    at(setting)
                ));
            }
            Some(_) => {}
            None => shared = Some((value, setting)),
        }
    }
    shared
        .map(|(value, _)| value.to_string())
        .ok_or_else(|| format!("no shell's startup file sets {what}"))
}

/// Whether the `PATH` change puts only `real` there, before or after what it held.
fn only(sets: &Sets, host: &Host, real: &Path) -> bool {
    match sets {
        Sets::Path {
            before,
            after,
            replaces: false,
        } => match (before.as_slice(), after.as_slice()) {
            ([folder], []) | ([], [folder]) => host.canonical(folder) == real,
            _ => false,
        },
        _ => false,
    }
}

/// Whether `name` can be an alias's.
fn alias_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| c.is_alphanumeric() || "_-.+:@%,^".contains(c))
}

/// Where the value of `name=` starts in `raw`, when `name` starts a word there.
fn assigned(raw: &str, name: &str) -> Option<usize> {
    let pattern = format!("{name}=");
    raw.match_indices(&pattern)
        .find(|(at, _)| raw[..*at].chars().next_back().is_none_or(char::is_whitespace))
        .map(|(at, _)| at + pattern.len())
}

/// Where the word `name` ends in `raw`, when it stands alone there: `set -gx NAME …`, `abbr --add NAME …`.
fn named(raw: &str, name: &str) -> Option<usize> {
    raw.match_indices(name)
        .find(|(at, _)| {
            raw[..*at].chars().next_back().is_some_and(char::is_whitespace)
                && raw[at + name.len()..].chars().next().is_some_and(char::is_whitespace)
        })
        .map(|(at, _)| at + name.len())
}

/// A line that sets a secret, as a plan shows it: up to where the value starts, then `…` (D65).
fn without_value(line: &str, name: &str) -> String {
    match (assigned(line, name), named(line, name)) {
        (Some(at), _) => format!("{}…", &line[..at]),
        (None, Some(at)) => format!("{} …", &line[..at]),
        (None, None) => format!("{name}=…"),
    }
}

/// The value the plain line `line` gives the variable it sets, `home` standing for `~`; `None` when the value names
/// another variable or runs a command.
fn plain_value_of(line: &Line, home: &str) -> Option<String> {
    let parsed = parse_as(&line.raw, line.syntax);
    let [statement] = parsed.statements.as_slice() else {
        return None;
    };
    let script::Action::Set { value, .. } = &statement.action else {
        return None;
    };
    let words: Option<Vec<String>> = value
        .iter()
        .map(|word| {
            word.iter()
                .map(|piece| match piece {
                    Piece::Text(text) | Piece::Quoted(text) => Some(text.as_str()),
                    Piece::Home => Some(home),
                    _ => None,
                })
                .collect()
        })
        .collect();
    words.map(|words| words.join(" "))
}

/// `line` with its value replaced by `value`, what comes before the value kept as written; `None` when Housekeeper
/// cannot write the value in that kind of line.
fn with_value(line: &Line, name: &str, value: &str) -> Option<String> {
    let raw = &line.raw;
    match line.syntax {
        Syntax::Sh => assigned(raw, name).map(|at| format!("{}{}", &raw[..at], single_quoted(value))),
        Syntax::Fish => match assigned(raw, name) {
            Some(at) => Some(format!("{}{}", &raw[..at], fish_quoted(value))),
            None => named(raw, name).map(|at| format!("{} {}", &raw[..at], fish_quoted(value))),
        },
        Syntax::ExpandedAssignments => {
            let at = assigned(raw, name)?;
            menu_value(value).map(|value| format!("{}{value}", &raw[..at]))
        }
        Syntax::Assignments => None,
    }
}

/// `'text'` in POSIX shell.
fn single_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// `text` for inside double quotes in POSIX shell, where nothing of it then expands.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '"' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A folder for inside double quotes in POSIX shell, with `$HOME` for the home folder.
fn sh_folder(host: &Host, folder: &Path) -> String {
    let text = folder.to_string_lossy();
    let home = host.home().to_string_lossy();
    match text.strip_prefix(home.as_ref()).filter(|rest| rest.starts_with('/')) {
        Some(rest) => format!("$HOME{}", escaped(rest)),
        None => escaped(&text),
    }
}

/// `'text'` in fish.
fn fish_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Whether a value needs no quotes in an `environment.d` file.
fn plain_value(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-:+,@%=".contains(c))
}

/// `text` as an `environment.d` file's value; `None` when it holds `$` or a backquote, which that file would expand,
/// or a line break.
fn menu_value(text: &str) -> Option<String> {
    if text.contains(['$', '`', '\n']) {
        None
    } else if plain_value(text) {
        Some(text.to_string())
    } else {
        Some(format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
    }
}

/// `argv` as a command line, each word that needs it quoted with `quoted`.
fn command_line(argv: &[String], quoted: fn(&str) -> String) -> String {
    argv.iter()
        .map(|arg| if plain_value(arg) { arg.clone() } else { quoted(arg) })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The shells' file: `export NAME='value'`, a secret read from the keyring, `alias NAME='value'`,
/// `export PATH="/folder:$PATH"`.
fn render_shells(host: &Host, keyring: Option<&dyn Keyring>, entries: &[Entry]) -> String {
    let mut out = format!("{HEADER}\n");
    for entry in entries {
        match entry {
            Entry::Variable { name, value, reach } if reach.shells() => {
                out.push_str(&format!("export {name}={}\n", single_quoted(value)));
            }
            // Exported only when the keyring gives a value, so a locked one leaves no empty variable behind.
            Entry::Secret { name, key } => {
                if let Some(keyring) = keyring {
                    let lookup = command_line(&keyring.lookup(key.as_deref().unwrap_or(name)), single_quoted);
                    out.push_str(&format!(
                        "{name}=\"$({lookup} 2>/dev/null)\" && export {name} || unset {name}\n"
                    ));
                }
            }
            Entry::Alias { name, value } => out.push_str(&format!("alias {name}={}\n", single_quoted(value))),
            Entry::Path { folder, end, reach } if reach.shells() => {
                let f = sh_folder(host, folder);
                out.push_str(&if *end {
                    format!("export PATH=\"$PATH:{f}\"\n")
                } else {
                    format!("export PATH=\"{f}:$PATH\"\n")
                });
            }
            _ => {}
        }
    }
    out
}

/// Fish's file: `set -gx NAME 'value'`, a secret read from the keyring, `abbr --add NAME 'value'`,
/// `fish_add_path --global --move '/folder'`.
fn render_fish(keyring: Option<&dyn Keyring>, entries: &[Entry]) -> String {
    let mut out = format!("{HEADER}\n");
    for entry in entries {
        match entry {
            Entry::Variable { name, value, reach } if reach.shells() => {
                out.push_str(&format!("set -gx {name} {}\n", fish_quoted(value)));
            }
            // `set` passes on the status of the command it ran.
            Entry::Secret { name, key } => {
                if let Some(keyring) = keyring {
                    let lookup = command_line(&keyring.lookup(key.as_deref().unwrap_or(name)), fish_quoted);
                    out.push_str(&format!("set -gx {name} ({lookup} 2>/dev/null); or set -e {name}\n"));
                }
            }
            Entry::Alias { name, value } => out.push_str(&format!("abbr --add {name} {}\n", fish_quoted(value))),
            Entry::Path { folder, end, reach } if reach.shells() => out.push_str(&format!(
                "fish_add_path --global --move{} {}\n",
                if *end { " --append" } else { "" },
                fish_quoted(&folder.to_string_lossy())
            )),
            _ => {}
        }
    }
    out
}

/// The menu apps' file: `NAME=value`, `PATH=/folder:${PATH}`; a value it cannot hold is left out.
fn render_menu(entries: &[Entry]) -> String {
    let mut out = format!("{HEADER}\n");
    for entry in entries {
        match entry {
            Entry::Variable { name, value, reach } if reach.menu() => {
                if let Some(value) = menu_value(value) {
                    out.push_str(&format!("{name}={value}\n"));
                }
            }
            Entry::Path { folder, end, reach } if reach.menu() => {
                let text = folder.to_string_lossy();
                if plain_value(&text) {
                    out.push_str(&if *end {
                        format!("PATH=${{PATH}}:{text}\n")
                    } else {
                        format!("PATH={text}:${{PATH}}\n")
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// The lines `now` has that `new` does not, then the ones `new` adds, the header left out.
fn diff(file: &Path, now: &str, new: &str, out: &mut Vec<LineChange>) {
    let old: Vec<&str> = now.lines().filter(|line| *line != HEADER).collect();
    let new: Vec<&str> = new.lines().filter(|line| *line != HEADER).collect();
    let change = |old: Option<&str>, new: Option<&str>| LineChange {
        file: file.to_path_buf(),
        line: None,
        old: old.map(str::to_string),
        new: new.map(str::to_string),
    };
    out.extend(
        old.iter()
            .filter(|line| !new.contains(*line))
            .map(|line| change(Some(*line), None)),
    );
    out.extend(
        new.iter()
            .filter(|line| !old.contains(*line))
            .map(|line| change(None, Some(*line))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{ChangeOutcome, StepOutcome};
    use crate::queue::Cancel;
    use crate::stub::{housekeeper_reading, housekeeper_reading_running};
    use crate::testing::{FakeRunner, Fixture, HOME};
    use crate::{StartupFile, StartupFiles};

    fn home(path: &str) -> PathBuf {
        Path::new(HOME).join(path)
    }

    /// An interactive bash reading `~/.bashrc`, and the menu apps reading Housekeeper's `environment.d` file.
    fn readers() -> Vec<StartupFiles> {
        vec![
            StartupFiles {
                reader: Reader::BashInteractive,
                files: vec![StartupFile {
                    path: home(".bashrc"),
                    syntax: Syntax::Sh,
                }],
            },
            StartupFiles {
                reader: Reader::Menu,
                files: vec![StartupFile {
                    path: home(".config/environment.d/60-housekeeper.conf"),
                    syntax: Syntax::ExpandedAssignments,
                }],
            },
        ]
    }

    fn read(hk: &Housekeeper, path: &str) -> Option<String> {
        hk.host.read_optional(home(path)).unwrap()
    }

    fn set(name: &str, value: &str) -> EnvChange {
        EnvChange::SetVariable {
            name: name.into(),
            value: value.into(),
            reach: None,
            profile: None,
        }
    }

    fn kinds(review: &EnvReview) -> Vec<(&'static str, PathBuf)> {
        review
            .steps
            .iter()
            .map(|step| match &step.action {
                Action::ReplaceFile { path, .. } => ("replace", path.clone()),
                Action::EditLine { path, .. } => ("edit", path.clone()),
                Action::AppendText { path, .. } => ("append", path.clone()),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn carry(hk: &Housekeeper, review: &EnvReview) -> ChangeOutcome {
        hk.change_environment(review, &Cancel::default(), &|_| {}).entry.outcome
    }

    #[test]
    fn a_new_variable_goes_into_housekeepers_files_which_bashrc_loads_and_undoing_it_takes_it_back() {
        let fixture = Fixture::new();
        fixture.file(&home(".bashrc").to_string_lossy(), "alias ls='ls --color'");
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());

        let review = hk.plan_environment_change(set("JAVA_HOME", "/opt/jdk 21"));
        assert_eq!(review.blockers, Vec::<String>::new());
        let state = Path::new(HOME).join(".local/state/housekeeper/environment.json");
        assert_eq!(
            kinds(&review),
            [
                ("replace", home(".config/housekeeper/env.sh")),
                ("replace", home(".config/environment.d/60-housekeeper.conf")),
                ("append", home(".bashrc")),
                ("replace", state),
            ]
        );
        assert_eq!(carry(&hk, &review), ChangeOutcome::Done);

        assert_eq!(
            read(&hk, ".config/housekeeper/env.sh").unwrap(),
            format!("{HEADER}\nexport JAVA_HOME='/opt/jdk 21'\n")
        );
        assert_eq!(
            read(&hk, ".config/environment.d/60-housekeeper.conf").unwrap(),
            format!("{HEADER}\nJAVA_HOME=\"/opt/jdk 21\"\n")
        );
        assert_eq!(
            read(&hk, ".bashrc").unwrap(),
            format!(
                "alias ls='ls --color'\n\n{LOADER_COMMENT}\n\
                 [ -f \"$HOME/.config/housekeeper/env.sh\" ] && . \"$HOME/.config/housekeeper/env.sh\"\n"
            )
        );
        // Both readers now get it, and the loading line is not a condition on it.
        let environment = hk.environment();
        let found: Vec<(Vec<Reader>, Option<String>, bool)> = environment
            .settings
            .iter()
            .filter_map(|setting| match &setting.sets {
                Sets::Variable { name, value, .. } if name == "JAVA_HOME" => {
                    Some((setting.seen_by.clone(), value.clone(), setting.conditional))
                }
                _ => None,
            })
            .collect();
        let value = Some("/opt/jdk 21".to_string());
        assert_eq!(
            found,
            [
                (vec![Reader::BashInteractive], value.clone(), false),
                (vec![Reader::Menu], value, false)
            ]
        );
        assert_eq!(hk.plan_environment_change(set("JAVA_HOME", "/opt/jdk 21")).steps, []);

        let undo = hk.plan_undo(None).unwrap();
        assert_eq!(
            (undo.number, undo.steps.len(), undo.blockers.clone()),
            (1, 4, Vec::new())
        );
        let undone = hk.undo(&undo, &Cancel::default(), &|_| {});
        assert_eq!(undone.entry.outcome, ChangeOutcome::Done);
        assert_eq!(read(&hk, ".bashrc").unwrap(), "alias ls='ls --color'");
        assert_eq!(read(&hk, ".config/housekeeper/env.sh"), None);
        assert_eq!(read(&hk, ".local/state/housekeeper/environment.json"), None);
        assert_eq!(hk.plan_undo(None).unwrap_err(), "there is no change to undo");
        // Undoing the undo puts the change back.
        let redo = hk.plan_undo(Some(2)).unwrap();
        assert_eq!(
            hk.undo(&redo, &Cancel::default(), &|_| {}).entry.outcome,
            ChangeOutcome::Done
        );
        assert!(read(&hk, ".config/housekeeper/env.sh").unwrap().contains("JAVA_HOME"));
    }

    #[test]
    fn a_plain_line_of_the_users_changes_in_place_with_a_private_copy_and_only_while_it_reads_as_planned() {
        let fixture = Fixture::new();
        let bashrc = "if true; then\n  export PAGER=less\nfi\n  export EDITOR=vim # mine\n";
        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());

        let review = hk.plan_environment_change(set("EDITOR", "nvim"));
        assert_eq!(kinds(&review), [("edit", home(".bashrc"))]);
        assert_eq!(
            review.lines,
            [LineChange {
                file: home(".bashrc"),
                line: Some(4),
                old: Some("export EDITOR=vim # mine".into()),
                new: Some("  export EDITOR='nvim'".into()),
            }]
        );
        // The line changed between the review and carrying it out.
        let edited = bashrc.replace("vim #", "emacs #");
        fixture.file(&home(".bashrc").to_string_lossy(), &edited);
        let failed = hk.change_environment(&review, &Cancel::default(), &|_| {});
        assert_eq!(failed.entry.outcome, ChangeOutcome::Failed);
        assert!(
            matches!(&failed.entry.steps[0].outcome, StepOutcome::Failed { reason } if reason.contains("no longer reads")),
            "{failed:?}"
        );
        assert_eq!(read(&hk, ".bashrc").unwrap(), edited);

        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        let review = hk.plan_environment_change(set("EDITOR", "nvim"));
        let done = hk.change_environment(&review, &Cancel::default(), &|_| {});
        assert_eq!(done.entry.outcome, ChangeOutcome::Done);
        assert_eq!(
            read(&hk, ".bashrc").unwrap(),
            bashrc.replace("EDITOR=vim # mine", "EDITOR='nvim'")
        );
        let copy = done.entry.steps[0]
            .backup
            .as_ref()
            .and_then(|backup| backup.copy.clone())
            .unwrap();
        assert_eq!(hk.host.read_to_string(&copy).unwrap(), bashrc);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = hk.host.metadata(&copy).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // A line under a condition stays, so there is nothing Housekeeper may take out.
        let unset = hk.plan_environment_change(EnvChange::UnsetVariable {
            name: "PAGER".into(),
            profile: None,
        });
        assert_eq!(unset.blockers, ["only lines Housekeeper does not change set PAGER"]);
        assert!(
            unset.cautions[0].ends_with("it runs only under a condition"),
            "{:?}",
            unset.cautions
        );
    }

    #[test]
    fn path_folders_come_out_of_the_users_lines_and_a_move_leaves_the_folder_only_where_asked() {
        let fixture = Fixture::new();
        fixture.dir(&home("bin").to_string_lossy());
        fixture.file(
            &home(".bashrc").to_string_lossy(),
            "export PATH=\"$HOME/bin:$PATH:/opt/go/bin\"\nPATH=$PATH:/opt/zig\n",
        );
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());
        let remove = |folder: &str| EnvChange::RemovePath {
            folder: folder.into(),
            profile: None,
        };

        let review = hk.plan_environment_change(remove("/opt/go/bin"));
        let new: Vec<Option<String>> = review.lines.iter().map(|line| line.new.clone()).collect();
        assert_eq!(new, [Some("export PATH=\"$HOME/bin:$PATH\"".to_string())]);
        let review = hk.plan_environment_change(remove("/opt/zig"));
        assert_eq!(review.lines[0].new, None, "a line that adds only that folder goes");

        let moved = hk.plan_environment_change(EnvChange::AddPath {
            folder: home("bin"),
            end: true,
            moves: true,
            reach: None,
            profile: None,
        });
        assert_eq!(moved.blockers, Vec::<String>::new());
        assert_eq!(carry(&hk, &moved), ChangeOutcome::Done);
        assert_eq!(
            read(&hk, ".bashrc").unwrap().lines().next(),
            Some("export PATH=\"$PATH:/opt/go/bin\"")
        );
        assert!(
            read(&hk, ".config/housekeeper/env.sh")
                .unwrap()
                .ends_with("\nexport PATH=\"$PATH:$HOME/bin\"\n")
        );
        assert!(
            read(&hk, ".config/environment.d/60-housekeeper.conf")
                .unwrap()
                .ends_with(&format!("\nPATH=${{PATH}}:{HOME}/bin\n"))
        );
        let nowhere = hk.plan_environment_change(EnvChange::AddPath {
            folder: "/opt/none".into(),
            end: false,
            moves: true,
            reach: None,
            profile: None,
        });
        assert_eq!(
            nowhere.blockers,
            ["/opt/none is not on PATH: `housekeeper path add` puts it there"]
        );
    }

    #[test]
    fn housekeepers_file_changed_by_hand_and_a_secret_without_a_keyring_block_the_plan() {
        let fixture = Fixture::new();
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());
        assert_eq!(
            carry(&hk, &hk.plan_environment_change(set("GOPATH", "/opt/go"))),
            ChangeOutcome::Done
        );
        let env_sh = home(".config/housekeeper/env.sh");
        let mine = format!("{}export MINE=1\n", read(&hk, ".config/housekeeper/env.sh").unwrap());
        fixture.file(&env_sh.to_string_lossy(), &mine);

        let review = hk.plan_environment_change(set("GOPATH", "/srv/go"));
        assert_eq!(review.blockers.len(), 1);
        assert!(review.blockers[0].starts_with(&format!("{} is not as Housekeeper last wrote it", env_sh.display())));
        assert!(review.refusal().is_some());
        // Undoing the change would lose the line added by hand.
        let undo = hk.plan_undo(None).unwrap();
        assert_eq!(
            undo.blockers,
            [format!(
                "{} changed since, and putting back its copy would lose that",
                env_sh.display()
            )]
        );

        let secret = hk.plan_environment_change(set("GITHUB_TOKEN", "x"));
        assert_eq!(secret.blockers[0], "keyring is not installed");
        let path = hk.plan_environment_change(set("PATH", "/bin"));
        assert!(
            path.blockers[0].starts_with("PATH is not set whole"),
            "{:?}",
            path.blockers
        );
    }

    #[test]
    fn a_secret_goes_into_the_keyring_and_out_of_the_users_lines_and_is_never_written_down() {
        let fixture = Fixture::new();
        fixture.file(
            &home(".bashrc").to_string_lossy(),
            "export EDITOR=vim\nexport GITHUB_TOKEN=ghp_old # mine\n",
        );
        let runner = FakeRunner::new().respond("keyring store GITHUB_TOKEN < ghp_new", "");
        let hk = housekeeper_reading_running(&fixture, readers(), runner);

        let review = hk.plan_environment_change(set("GITHUB_TOKEN", "ghp_new"));
        assert_eq!(review.blockers, Vec::<String>::new());
        assert!(
            matches!(&review.steps[0].action, Action::StoreSecret { argv, .. } if argv == &["keyring", "store", "GITHUB_TOKEN"]),
            "the value goes into the keyring first: {:?}",
            review.steps
        );
        let lookup =
            "GITHUB_TOKEN=\"$(keyring lookup GITHUB_TOKEN 2>/dev/null)\" && export GITHUB_TOKEN || unset GITHUB_TOKEN";
        assert_eq!(
            review.lines[..2],
            [
                LineChange {
                    file: home(".bashrc"),
                    line: Some(2),
                    old: Some("export GITHUB_TOKEN=…".into()),
                    new: None,
                },
                LineChange {
                    file: home(".config/housekeeper/env.sh"),
                    line: None,
                    old: None,
                    new: Some(lookup.into()),
                },
            ]
        );
        assert!(
            review
                .lines
                .iter()
                .all(|line| !line.file.ends_with("60-housekeeper.conf")),
            "the menu apps' file cannot read the keyring"
        );
        let json = serde_json::to_string(&review).unwrap();
        assert!(!json.contains("ghp_"), "{json}");
        assert!(json.contains(r#""change":{"kind":"set-variable","name":"GITHUB_TOKEN","secret":true}"#));

        assert_eq!(carry(&hk, &review), ChangeOutcome::Done);
        assert!(!read(&hk, ".bashrc").unwrap().contains("ghp_"));
        assert_eq!(
            read(&hk, ".config/housekeeper/env.sh").unwrap(),
            format!("{HEADER}\n{lookup}\n")
        );
        let history = read(&hk, ".local/state/housekeeper/history.jsonl").unwrap();
        assert!(
            history.contains("store-secret") && !history.contains("ghp_"),
            "{history}"
        );
        // Shells get it from Housekeeper's file now, still as a secret.
        let found: Vec<(PathBuf, bool)> = hk
            .environment()
            .settings
            .iter()
            .filter_map(|setting| match &setting.sets {
                Sets::Variable { name, secret, .. } if name == "GITHUB_TOKEN" => {
                    Some((setting.location.file.clone(), *secret))
                }
                _ => None,
            })
            .collect();
        assert_eq!(found, [(home(".config/housekeeper/env.sh"), true)]);

        let unset = hk.plan_environment_change(EnvChange::UnsetVariable {
            name: "GITHUB_TOKEN".into(),
            profile: None,
        });
        assert!(
            unset.cautions[0].starts_with("its value stays in the keyring"),
            "{:?}",
            unset.cautions
        );
        let menu = hk.plan_environment_change(EnvChange::SetVariable {
            name: "GITHUB_TOKEN".into(),
            value: "ghp_new".into(),
            reach: Some(Reach::Menu),
            profile: None,
        });
        assert_eq!(
            menu.blockers,
            ["the apps started from the menu cannot get a secret: their file cannot read the keyring"]
        );
    }

    #[test]
    fn a_plain_secret_moves_into_the_keyring_with_the_value_its_lines_give_while_they_read_as_planned() {
        let fixture = Fixture::new();
        let bashrc = "export OPENAI_API_KEY='sk-1'\nexport GITHUB_TOKEN=\"$(pass show gh)\"\n";
        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        let runner = FakeRunner::new().respond("keyring store OPENAI_API_KEY < sk-1", "");
        let hk = housekeeper_reading_running(&fixture, readers(), runner);
        let moving = |name: &str| EnvChange::MoveToKeyring { name: name.into() };

        let review = hk.plan_environment_change(moving("OPENAI_API_KEY"));
        assert_eq!(review.blockers, Vec::<String>::new());
        assert_eq!(
            review.lines[0],
            LineChange {
                file: home(".bashrc"),
                line: Some(1),
                old: Some("export OPENAI_API_KEY=…".into()),
                new: None,
            }
        );
        assert!(!serde_json::to_string(&review).unwrap().contains("sk-1"));
        let bashrc_at = |line: usize| format!("{}:{line}", home(".bashrc").display());
        assert_eq!(
            hk.plan_environment_change(moving("GITHUB_TOKEN")).blockers,
            [format!(
                "{} sets GITHUB_TOKEN, and Housekeeper cannot take it out: only running it would tell what it sets",
                bashrc_at(2)
            )]
        );
        assert_eq!(
            hk.plan_environment_change(moving("EDITOR")).blockers,
            ["EDITOR's name does not say it holds a secret; only secrets are kept in the keyring"]
        );

        // The line changed after the review: it stays, checked by its checksum, and nothing after it changes.
        let edited = bashrc.replace("sk-1", "sk-2");
        fixture.file(&home(".bashrc").to_string_lossy(), &edited);
        let failed = hk.change_environment(&review, &Cancel::default(), &|_| {});
        assert_eq!(failed.entry.outcome, ChangeOutcome::Failed);
        assert!(
            matches!(&failed.entry.steps[1].outcome, StepOutcome::Failed { reason } if reason.contains("no longer reads `export OPENAI_API_KEY=…`")),
            "{failed:?}"
        );
        assert_eq!(read(&hk, ".bashrc").unwrap(), edited);

        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        assert_eq!(
            carry(&hk, &hk.plan_environment_change(moving("OPENAI_API_KEY"))),
            ChangeOutcome::Done
        );
        assert!(!read(&hk, ".bashrc").unwrap().contains("sk-1"));
        assert!(
            read(&hk, ".config/housekeeper/env.sh")
                .unwrap()
                .contains("keyring lookup OPENAI_API_KEY")
        );

        // Lines that give it different values: which one to keep is the user's call.
        fixture.file(
            &home(".bashrc").to_string_lossy(),
            "export OPENAI_API_KEY=sk-1\nexport OPENAI_API_KEY=sk-2\n",
        );
        assert_eq!(
            hk.plan_environment_change(moving("OPENAI_API_KEY")).blockers,
            [format!(
                "{} and {} set OPENAI_API_KEY to different values",
                bashrc_at(1),
                bashrc_at(2)
            )]
        );
    }
}
