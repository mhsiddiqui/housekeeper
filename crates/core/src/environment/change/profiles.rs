//! Profiles (decision D82): named sets of variables, aliases and `PATH` folders that Housekeeper writes to its files
//! only while the profile is the active one. Without an active profile the files hold the default alone, which is what
//! they held before any profile was made.
//!
//! A profile's entries are Housekeeper's own and live in its record. The files are written from the default entries and
//! then the active profile's, a profile's variable or alias replacing the default's of the same name and its folder
//! replacing the default's entry for that folder. Making a profile active, or going back, is a change like any other:
//! planned, reviewed, made as the user with a copy of each file kept first, and undone by putting the copies back.

use std::path::PathBuf;

use serde::Serialize;

use super::{
    Action, Entry, EnvChange, Housekeeper, Planner, Profile, Reach, SecretValue, Sets, alias_name, is_secret,
    load_record, menu_value, own_paths, user_step,
};

/// The longest name or note of a profile, in characters.
const NAME_LIMIT: usize = 40;
const NOTE_LIMIT: usize = 200;

/// What a profile holds, for a front end (D82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profiles {
    pub schema: u32,
    /// The name of the active profile; `None`: the default alone.
    pub active: Option<String>,
    pub profiles: Vec<ProfileView>,
    /// Housekeeper's own files, which hold the default's entries and the active profile's: a setting read from one of
    /// them was written by Housekeeper.
    pub own_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileView {
    pub name: String,
    pub note: String,
    pub entries: Vec<ProfileEntry>,
}

/// One entry of a profile; a secret's value is never shown (D65).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProfileEntry {
    Variable {
        name: String,
        /// `None` for a secret, whose value only the keyring has.
        value: Option<String>,
        secret: bool,
        reach: Reach,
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

impl Housekeeper {
    /// The profiles and which is active, from Housekeeper's record. Reads only.
    pub fn profiles(&self) -> Result<Profiles, String> {
        let (record, _) = load_record(&self.host)?;
        let own_files = self
            .platform
            .own_environment(&self.host)
            .map(|files| own_paths(&self.host, &files))
            .unwrap_or_default();
        let profiles = record
            .profiles
            .iter()
            .map(|profile| ProfileView {
                name: profile.name.clone(),
                note: profile.note.clone(),
                entries: profile.entries.iter().map(entry_view).collect(),
            })
            .collect();
        Ok(Profiles {
            schema: 1,
            active: record.active,
            profiles,
            own_files,
        })
    }
}

fn entry_view(entry: &Entry) -> ProfileEntry {
    match entry {
        Entry::Variable { name, value, reach } => ProfileEntry::Variable {
            name: name.clone(),
            value: Some(value.clone()),
            secret: false,
            reach: *reach,
        },
        Entry::Secret { name, .. } => ProfileEntry::Variable {
            name: name.clone(),
            value: None,
            secret: true,
            reach: Reach::Shells,
        },
        Entry::Alias { name, value } => ProfileEntry::Alias {
            name: name.clone(),
            value: value.clone(),
        },
        Entry::Path { folder, end, reach } => ProfileEntry::Path {
            folder: folder.clone(),
            end: *end,
            reach: *reach,
        },
    }
}

/// Why `name` cannot be a profile's.
fn bad_name(name: &str) -> Option<String> {
    if name.is_empty() || name.trim() != name {
        Some("a profile's name cannot be empty, or start or end with a space".into())
    } else if name.chars().count() > NAME_LIMIT {
        Some(format!("a profile's name is at most {NAME_LIMIT} characters"))
    } else if !name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        Some("a profile's name holds letters, digits, spaces, `-`, `_` and `.`".into())
    } else if name.eq_ignore_ascii_case("default") {
        Some("`default` is what the files say without a profile, so no profile has that name".into())
    } else {
        None
    }
}

/// Whether the entries `a` and `b` set the same thing, so that the later one replaces the earlier.
fn same_thing(host: &crate::host::Host, a: &Entry, b: &Entry) -> bool {
    match (a, b) {
        (
            Entry::Variable { name: x, .. } | Entry::Secret { name: x, .. },
            Entry::Variable { name: y, .. } | Entry::Secret { name: y, .. },
        ) => x == y,
        (Entry::Alias { name: x, .. }, Entry::Alias { name: y, .. }) => x == y,
        (Entry::Path { folder: f, .. }, Entry::Path { folder: g, .. }) => host.canonical(f) == host.canonical(g),
        _ => false,
    }
}

impl Planner<'_> {
    /// What the files are written from: the default entries, then the active profile's, which replace the default's
    /// where they set the same thing.
    pub(super) fn effective_entries(&self) -> Vec<Entry> {
        let mut out = self.entries.clone();
        let active = self.active.as_deref();
        if let Some(profile) = self
            .profiles
            .iter()
            .find(|profile| Some(profile.name.as_str()) == active)
        {
            for own in &profile.entries {
                out.retain(|entry| !same_thing(self.host, entry, own));
                out.push(own.clone());
            }
        }
        out
    }

    fn profile_at(&mut self, name: &str) -> Option<usize> {
        let found = self.profiles.iter().position(|profile| profile.name == name);
        if found.is_none() {
            self.block(format!("there is no profile called {name}"));
        }
        found
    }

    /// Puts `entry` in profile `at`, in the place of the one that sets the same thing, or at the end.
    fn put(&mut self, at: usize, entry: Entry) {
        let host = self.host;
        let entries = &mut self.profiles[at].entries;
        match entries.iter().position(|old| same_thing(host, old, &entry)) {
            Some(place) => entries[place] = entry,
            None => entries.push(entry),
        }
    }

    /// Takes the entries of profile `at` that `matches` out; whether there were any.
    fn take(&mut self, at: usize, matches: impl Fn(&Entry) -> bool) -> bool {
        let entries = &mut self.profiles[at].entries;
        let before = entries.len();
        entries.retain(|entry| !matches(entry));
        entries.len() != before
    }

    /// A change to the entries of the profile `name`.
    pub(super) fn apply_in_profile(&mut self, name: &str, change: &EnvChange) {
        let Some(at) = self.profile_at(name) else {
            return;
        };
        let blocked = self.review.blockers.len();
        match change {
            EnvChange::SetVariable {
                name: variable,
                value,
                reach,
                ..
            } => self.set_profile_variable(at, variable, value, *reach),
            EnvChange::UnsetVariable { name: variable, .. } => {
                if self.variable_name(variable, "remove") {
                    let secret = self.profiles[at]
                        .entries
                        .iter()
                        .any(|entry| matches!(entry, Entry::Secret { name: n, .. } if n == variable));
                    let found = self.take(at, |entry| {
                        matches!(entry, Entry::Variable { name: n, .. } | Entry::Secret { name: n, .. } if n == variable)
                    });
                    if !found {
                        self.block(format!("the profile {name} sets no variable {variable}"));
                    } else if secret {
                        self.caution(
                            "its value stays in the keyring, so undoing this gives it back; a passwords app can \
                             delete it",
                        );
                    }
                }
            }
            EnvChange::SetAlias { name: alias, value, .. } => {
                if !alias_name(alias) {
                    self.block(format!("{alias} is not an alias's name"));
                } else if value.contains(['\n', '\0']) {
                    self.block("the value holds a line break");
                } else {
                    self.put(
                        at,
                        Entry::Alias {
                            name: alias.clone(),
                            value: value.clone(),
                        },
                    );
                }
            }
            EnvChange::UnsetAlias { name: alias, .. } => {
                if !self.take(at, |entry| matches!(entry, Entry::Alias { name: n, .. } if n == alias)) {
                    self.block(format!("the profile {name} sets no alias {alias}"));
                }
            }
            EnvChange::AddPath {
                folder,
                end,
                moves,
                reach,
                ..
            } => {
                if *moves {
                    self.block(
                        "a profile's folder is put at the front or the end when it is added; moving is for the default",
                    );
                } else if self.path_folder(folder) {
                    if !self.host.is_dir(folder) {
                        self.caution(format!(
                            "{} is not a folder that exists; shells skip it until it does",
                            folder.display()
                        ));
                    }
                    self.put(
                        at,
                        Entry::Path {
                            folder: folder.clone(),
                            end: *end,
                            reach: reach.unwrap_or(Reach::Everywhere),
                        },
                    );
                }
            }
            EnvChange::RemovePath { folder, .. } => {
                let host = self.host;
                let real = host.canonical(folder);
                let found = self.take(
                    at,
                    |entry| matches!(entry, Entry::Path { folder: f, .. } if host.canonical(f) == real),
                );
                if !found {
                    self.block(format!("the profile {name} puts {} on no PATH", folder.display()));
                }
            }
            _ => {}
        }
        if self.review.blockers.len() == blocked && self.active.as_deref() != Some(name) {
            self.caution(format!(
                "the profile {name} is not the active one, so no file changes until you use it"
            ));
        }
    }

    fn set_profile_variable(&mut self, at: usize, name: &str, value: &str, reach: Option<Reach>) {
        if !self.variable_name(name, "set") {
            return;
        }
        if value.contains(['\n', '\0']) {
            return self.block("the value holds a line break");
        }
        if is_secret(name) {
            if reach == Some(Reach::Menu) {
                return self
                    .block("the apps started from the menu cannot get a secret: their file cannot read the keyring");
            }
            let Some(keyring) = self.usable_keyring() else {
                return;
            };
            let key = format!("profile-{}:{name}", self.profiles[at].id);
            self.put(
                at,
                Entry::Secret {
                    name: name.to_string(),
                    key: Some(key.clone()),
                },
            );
            self.store = Some(user_step(Action::StoreSecret {
                name: name.to_string(),
                argv: keyring.store(&key),
                value: SecretValue::new(value),
            }));
            self.caution(
                "the value goes into the keyring, never into a file; a shell reads it from there as it starts, so one \
                 started where the keyring is locked or cannot be reached (an SSH login, often) does not get it",
            );
            if reach == Some(Reach::Everywhere) {
                self.caution("the apps started from the menu do not get it: their file cannot read the keyring");
            }
            return;
        }
        let reach = reach.unwrap_or(Reach::Everywhere);
        self.put(
            at,
            Entry::Variable {
                name: name.to_string(),
                value: value.to_string(),
                reach,
            },
        );
        if reach.menu() {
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

    /// Making, deleting, renaming profiles, and choosing the active one.
    pub(super) fn apply_to_profiles(&mut self, change: &EnvChange) {
        match change {
            EnvChange::CreateProfile { name, note, from } => self.create_profile(name, note, from.as_deref()),
            EnvChange::DeleteProfile { name } => {
                let Some(at) = self.profile_at(name) else {
                    return;
                };
                let profile = self.profiles.remove(at);
                if self.active.as_deref() == Some(name.as_str()) {
                    self.active = None;
                    self.caution("it is the active profile, so the files go back to the default");
                }
                if profile
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, Entry::Secret { .. }))
                {
                    self.caution("the values of its secrets stay in the keyring; a passwords app can delete them");
                }
            }
            EnvChange::RenameProfile { from, to } => {
                let Some(at) = self.profile_at(from) else {
                    return;
                };
                if let Some(why) = bad_name(to) {
                    return self.block(why);
                }
                if from == to {
                    return self.block(format!("the profile is called {to} already"));
                }
                if self
                    .profiles
                    .iter()
                    .enumerate()
                    .any(|(other, profile)| other != at && profile.name.eq_ignore_ascii_case(to))
                {
                    return self.block(format!("there is a profile called {to} already"));
                }
                self.profiles[at].name = to.clone();
                if self.active.as_deref() == Some(from.as_str()) {
                    self.active = Some(to.clone());
                }
            }
            EnvChange::UseProfile { name: None } => self.active = None,
            EnvChange::UseProfile { name: Some(name) } => {
                let Some(at) = self.profile_at(name) else {
                    return;
                };
                self.active = Some(name.clone());
                let names: Vec<String> = self.profiles[at]
                    .entries
                    .iter()
                    .filter_map(|entry| match entry {
                        Entry::Variable { name, .. } | Entry::Secret { name, .. } => Some(name.clone()),
                        _ => None,
                    })
                    .collect();
                let mut also: Vec<String> = self
                    .user_settings(|sets| matches!(sets, Sets::Variable { name, .. } if names.contains(name)))
                    .into_iter()
                    .filter_map(|setting| match setting.sets {
                        Sets::Variable { name, .. } => Some(name),
                        _ => None,
                    })
                    .collect();
                also.sort();
                also.dedup();
                if !also.is_empty() {
                    self.caution(format!(
                        "lines of yours also set {}; Housekeeper's file is read last in the startup files it is \
                         added to, so the profile's value wins there",
                        also.join(", ")
                    ));
                }
            }
            _ => {}
        }
    }

    fn create_profile(&mut self, name: &str, note: &str, from: Option<&str>) {
        if let Some(why) = bad_name(name) {
            return self.block(why);
        }
        if self
            .profiles
            .iter()
            .any(|profile| profile.name.eq_ignore_ascii_case(name))
        {
            return self.block(format!("there is a profile called {name} already"));
        }
        if note.contains(['\n', '\0']) || note.chars().count() > NOTE_LIMIT {
            return self.block(format!("a note is one line of at most {NOTE_LIMIT} characters"));
        }
        let entries = match from {
            None => Vec::new(),
            Some(from) => {
                let Some(source) = self.profile_at(from) else {
                    return;
                };
                let all = &self.profiles[source].entries;
                let copy: Vec<Entry> = all
                    .iter()
                    .filter(|entry| !matches!(entry, Entry::Secret { .. }))
                    .cloned()
                    .collect();
                let secrets = all.len() - copy.len();
                if secrets > 0 {
                    self.caution(format!(
                        "{secrets} secret{} not copied: a value in the keyring is only read by the shell that needs \
                         it, so set {} again in the new profile",
                        if secrets == 1 { " is" } else { "s are" },
                        if secrets == 1 { "it" } else { "them" }
                    ));
                }
                copy
            }
        };
        let id = self.profiles.iter().map(|profile| profile.id).max().unwrap_or(0) + 1;
        self.profiles.push(Profile {
            id,
            name: name.to_string(),
            note: note.to_string(),
            entries,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::history::ChangeOutcome;
    use crate::queue::Cancel;
    use crate::stub::{housekeeper_reading, housekeeper_reading_running};
    use crate::testing::{FakeRunner, Fixture, HOME};
    use crate::{Reader, StartupFile, StartupFiles, Syntax};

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

    fn env_sh(hk: &Housekeeper) -> String {
        let text = hk
            .host
            .read_optional(home(".config/housekeeper/env.sh"))
            .unwrap()
            .unwrap_or_default();
        text.lines().skip(1).map(|line| format!("{line}\n")).collect()
    }

    /// Plans `change`, which must not be blocked, and carries it out.
    fn make(hk: &Housekeeper, change: EnvChange) -> Vec<String> {
        let review = hk.plan_environment_change(change);
        assert_eq!(review.blockers, Vec::<String>::new());
        let recorded = hk.change_environment(&review, &Cancel::default(), &|_| {});
        assert_eq!(
            recorded.entry.outcome,
            ChangeOutcome::Done,
            "{:?}",
            recorded.entry.steps
        );
        review.cautions
    }

    fn set_in(profile: Option<&str>, name: &str, value: &str) -> EnvChange {
        EnvChange::SetVariable {
            name: name.into(),
            value: value.into(),
            reach: None,
            profile: profile.map(str::to_string),
        }
    }

    fn create(name: &str) -> EnvChange {
        EnvChange::CreateProfile {
            name: name.into(),
            note: String::new(),
            from: None,
        }
    }

    fn use_profile(name: Option<&str>) -> EnvChange {
        EnvChange::UseProfile {
            name: name.map(str::to_string),
        }
    }

    #[test]
    fn a_profile_changes_the_files_only_while_it_is_active_and_its_values_win_over_the_default() {
        let fixture = Fixture::new();
        fixture.file(&home(".bashrc").to_string_lossy(), "alias ls='ls --color'");
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());
        make(&hk, set_in(None, "JAVA_HOME", "/usr/lib/jvm/17"));
        make(&hk, set_in(None, "PAGER", "less"));
        make(&hk, create("work"));

        // Filling in a profile that is not active writes nothing but the record.
        let cautions = make(&hk, set_in(Some("work"), "JAVA_HOME", "/opt/jdk21"));
        assert!(
            cautions.iter().any(|c| c.contains("not the active one")),
            "{cautions:?}"
        );
        make(&hk, set_in(Some("work"), "EDITOR", "nvim"));
        make(
            &hk,
            EnvChange::AddPath {
                folder: "/opt/work/bin".into(),
                end: false,
                moves: false,
                reach: None,
                profile: Some("work".into()),
            },
        );
        assert_eq!(
            env_sh(&hk),
            "export JAVA_HOME='/usr/lib/jvm/17'\nexport PAGER='less'\n",
            "the default alone, while no profile is active"
        );

        make(&hk, use_profile(Some("work")));
        assert_eq!(
            env_sh(&hk),
            "export PAGER='less'\nexport JAVA_HOME='/opt/jdk21'\nexport EDITOR='nvim'\nexport PATH=\"/opt/work/bin:$PATH\"\n",
            "the profile's JAVA_HOME replaces the default's; what it does not set stays"
        );
        let menu = hk
            .host
            .read_to_string(home(".config/environment.d/60-housekeeper.conf"))
            .unwrap();
        assert!(
            menu.contains("JAVA_HOME=/opt/jdk21\n") && !menu.contains("/usr/lib/jvm/17"),
            "{menu}"
        );
        assert_eq!(hk.profiles().unwrap().active.as_deref(), Some("work"));

        make(&hk, use_profile(None));
        assert_eq!(
            env_sh(&hk),
            "export JAVA_HOME='/usr/lib/jvm/17'\nexport PAGER='less'\n",
            "going back gives the default's value again"
        );
        assert_eq!(hk.profiles().unwrap().active, None);
    }

    #[test]
    fn switching_between_profiles_and_undoing_a_switch_put_the_files_back() {
        let fixture = Fixture::new();
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());
        for (name, java) in [("work", "/opt/jdk21"), ("home", "/opt/jdk8")] {
            make(&hk, create(name));
            make(&hk, set_in(Some(name), "JAVA_HOME", java));
        }
        make(&hk, use_profile(Some("work")));
        make(&hk, use_profile(Some("home")));
        assert_eq!(env_sh(&hk), "export JAVA_HOME='/opt/jdk8'\n");

        let plan = hk.plan_undo(None).unwrap();
        assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
        let undone = hk.undo(&plan, &Cancel::default(), &|_| {});
        assert_eq!(undone.entry.outcome, ChangeOutcome::Done);
        assert_eq!(env_sh(&hk), "export JAVA_HOME='/opt/jdk21'\n");
        assert_eq!(
            hk.profiles().unwrap().active.as_deref(),
            Some("work"),
            "the record goes back too"
        );
    }

    #[test]
    fn a_profile_secret_is_kept_in_the_keyring_under_the_profiles_own_key_and_survives_a_rename() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond("keyring store profile-1:GITHUB_TOKEN < ghp_work", "");
        let hk = housekeeper_reading_running(&fixture, readers(), runner);
        make(&hk, create("work"));
        let review = hk.plan_environment_change(set_in(Some("work"), "GITHUB_TOKEN", "ghp_work"));
        assert_eq!(review.blockers, Vec::<String>::new());
        assert!(
            matches!(&review.steps[0].action, Action::StoreSecret { argv, .. } if argv == &["keyring", "store", "profile-1:GITHUB_TOKEN"]),
            "{:?}",
            review.steps
        );
        let json = serde_json::to_string(&review).unwrap();
        assert!(
            !json.contains("ghp_work"),
            "the value is not in what the page is sent: {json}"
        );
        hk.change_environment(&review, &Cancel::default(), &|_| {});

        make(&hk, use_profile(Some("work")));
        make(
            &hk,
            EnvChange::RenameProfile {
                from: "work".into(),
                to: "job".into(),
            },
        );
        assert_eq!(
            env_sh(&hk),
            "GITHUB_TOKEN=\"$(keyring lookup profile-1:GITHUB_TOKEN 2>/dev/null)\" && export GITHUB_TOKEN || unset GITHUB_TOKEN\n"
        );
        let profiles = hk.profiles().unwrap();
        assert_eq!(profiles.active.as_deref(), Some("job"));
        assert_eq!(
            profiles.profiles[0].entries,
            [ProfileEntry::Variable {
                name: "GITHUB_TOKEN".into(),
                value: None,
                secret: true,
                reach: Reach::Shells
            }]
        );
    }

    #[test]
    fn deleting_the_active_profile_goes_back_to_the_default_and_a_copy_leaves_secrets_behind() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond("keyring store profile-1:API_KEY < k", "");
        let hk = housekeeper_reading_running(&fixture, readers(), runner);
        make(&hk, set_in(None, "PAGER", "less"));
        make(&hk, create("work"));
        make(&hk, set_in(Some("work"), "EDITOR", "nvim"));
        let review = hk.plan_environment_change(set_in(Some("work"), "API_KEY", "k"));
        hk.change_environment(&review, &Cancel::default(), &|_| {});

        let cautions = make(
            &hk,
            EnvChange::CreateProfile {
                name: "copy".into(),
                note: "a copy".into(),
                from: Some("work".into()),
            },
        );
        assert!(
            cautions.iter().any(|c| c.contains("1 secret is not copied")),
            "{cautions:?}"
        );
        let copy = &hk.profiles().unwrap().profiles[1];
        assert_eq!(
            (copy.name.as_str(), copy.note.as_str(), copy.entries.len()),
            ("copy", "a copy", 1)
        );

        make(&hk, use_profile(Some("work")));
        assert!(env_sh(&hk).contains("EDITOR"));
        let cautions = make(&hk, EnvChange::DeleteProfile { name: "work".into() });
        assert!(
            cautions.iter().any(|c| c.contains("go back to the default")),
            "{cautions:?}"
        );
        assert!(
            cautions.iter().any(|c| c.contains("stay in the keyring")),
            "{cautions:?}"
        );
        assert_eq!(env_sh(&hk), "export PAGER='less'\n");
        assert_eq!(hk.profiles().unwrap().active, None);
    }

    #[test]
    fn names_that_clash_or_do_not_exist_are_refused_and_nothing_is_planned() {
        let fixture = Fixture::new();
        let hk = housekeeper_reading(&fixture, Vec::new(), readers());
        make(&hk, create("Work"));
        let blockers = |change| hk.plan_environment_change(change).blockers;
        assert_eq!(blockers(create("work")), ["there is a profile called work already"]);
        assert!(blockers(create("default"))[0].contains("`default` is what the files say"));
        assert!(blockers(create(" x"))[0].contains("cannot be empty, or start or end with a space"));
        assert!(blockers(create("a/b"))[0].contains("letters, digits"));
        assert_eq!(blockers(use_profile(Some("nope"))), ["there is no profile called nope"]);
        assert_eq!(
            blockers(set_in(Some("nope"), "A", "1")),
            ["there is no profile called nope"]
        );
        assert_eq!(
            blockers(EnvChange::UnsetVariable {
                name: "A".into(),
                profile: Some("Work".into())
            }),
            ["the profile Work sets no variable A"]
        );
        // Using the profile that is active already changes nothing.
        make(&hk, use_profile(Some("Work")));
        let again = hk.plan_environment_change(use_profile(Some("Work")));
        assert_eq!(again.refusal().as_deref(), Some("there is nothing to change"));
    }
}
