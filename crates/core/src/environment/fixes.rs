//! Suggested fixes (decision D64): what the startup files set that likely does not do what the user expects, each with
//! a change of D63's that fixes it, planned for review. Nothing changes until the user carries one out.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::change::{EnvChange, EnvReview, Reach, own_paths, shared_value};
use super::path::{self, Session, repeats};
use super::{ENVIRONMENT_SCHEMA, Environment, Location, Reader, Sets, Setting, read};
use crate::inventory::Housekeeper;

/// Variables development tools look for, which an IDE or editor started from the menu needs as much as a shell.
const TOOL_VARIABLES: [&str; 15] = [
    "ANDROID_HOME",
    "ANDROID_NDK_HOME",
    "ANDROID_SDK_ROOT",
    "CARGO_HOME",
    "DOTNET_ROOT",
    "FLUTTER_ROOT",
    "GOPATH",
    "GOROOT",
    "GRADLE_HOME",
    "GRADLE_USER_HOME",
    "JAVA_HOME",
    "JDK_HOME",
    "M2_HOME",
    "MAVEN_HOME",
    "RUSTUP_HOME",
];

/// Words an alias may put before the command it runs.
const PREFIXES: [&str; 7] = ["builtin", "command", "env", "exec", "nocorrect", "noglob", "sudo"];

/// What a suggested fix is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Finding {
    /// A variable or alias only bash gets, while the user's shell is zsh.
    BashOnly {
        name: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alias: bool,
    },
    /// A variable development tools look for that the shells get but the apps started from the menu do not.
    MenuLacks { name: String },
    /// `LD_LIBRARY_PATH` set for every program: each then loads libraries from its folders before the system's.
    LibraryPath,
    /// A folder put on `PATH` again after an earlier copy, where it never counts.
    Repeated { folder: PathBuf },
    /// Something on `PATH` that is not a folder: it does not exist, or is a file.
    Missing {
        folder: PathBuf,
        /// It is a file, not a folder.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        file: bool,
    },
    /// An alias named like the program `program` on `PATH`: typing the name runs `runs` instead.
    Hides {
        name: String,
        program: PathBuf,
        runs: String,
    },
    /// An alias that runs `command` (`fgrep` or `egrep`), which GNU grep calls obsolescent.
    Obsolete { name: String, command: String },
    /// A secret a line of the user's writes in plain text, where the keyring could keep it (D65).
    PlainSecret { name: String },
}

impl Finding {
    /// Its kind, as JSON names it.
    fn kind(&self) -> &'static str {
        match self {
            Self::BashOnly { .. } => "bash-only",
            Self::MenuLacks { .. } => "menu-lacks",
            Self::LibraryPath => "library-path",
            Self::Repeated { .. } => "repeated",
            Self::Missing { .. } => "missing",
            Self::Hides { .. } => "hides",
            Self::Obsolete { .. } => "obsolete",
            Self::PlainSecret { .. } => "plain-secret",
        }
    }
}

/// A finding and the change that fixes it, planned for review (D64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    /// The finding's kind and what the fix changes (`menu-lacks:variable:JAVA_HOME`), the same while the files say
    /// the same: what `housekeeper env fix` takes.
    pub id: String,
    #[serde(flatten)]
    pub finding: Finding,
    /// The lines it is about.
    pub lines: Vec<Location>,
    /// The fix, planned as [`Housekeeper::plan_environment_change`] plans it: it may be blocked, and says why.
    pub review: EnvReview,
}

/// The suggested fixes for the startup files as they are now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestions {
    pub schema: u32,
    pub suggestions: Vec<Suggestion>,
    /// Files that could not be read, and what the session could not tell.
    pub warnings: Vec<String>,
}

impl Housekeeper {
    /// What the startup files set that likely does not do what the user expects, each with a change that fixes it,
    /// planned for review (D64): a variable or alias only bash gets while the user's shell is zsh, a variable
    /// development tools look for that the apps started from the menu do not get, a global `LD_LIBRARY_PATH`, a
    /// folder on `PATH` again or missing, an alias that hides a program or runs `fgrep` or `egrep`, a secret written in
    /// plain text (D65). Reads the files, asks what the menu apps get, and looks for programs on Housekeeper's own
    /// `PATH`; changes nothing.
    pub fn suggestions(&self) -> Suggestions {
        let login = self.platform.login_path(&self.host);
        let mut environment = read(&self.host, &login, &self.platform.environment_files(&self.host));
        let session = path::session(
            &self.host,
            self.platform.menu_environment(&self.host),
            &environment.settings,
            &environment.paths,
            &mut environment.warnings,
        );
        let files = self.platform.own_environment(&self.host);
        let finder = Finder {
            housekeeper: self,
            environment: &environment,
            session: &session,
            home: self.host.canonical(self.host.home()),
            own: files
                .as_ref()
                .map(|files| own_paths(&self.host, files))
                .unwrap_or_default(),
            menu: files.is_some_and(|files| files.menu.is_some()),
        };
        let suggestions = finder
            .findings()
            .into_iter()
            .filter_map(|(finding, lines, change)| {
                let review = self.plan_change_in(change, login.clone(), environment.clone());
                let something = !review.steps.is_empty() || !review.blockers.is_empty();
                something.then(|| Suggestion {
                    id: format!("{}:{}", finding.kind(), review.change.item()),
                    finding,
                    lines,
                    review,
                })
            })
            .collect();
        Suggestions {
            schema: ENVIRONMENT_SCHEMA,
            suggestions,
            warnings: environment.warnings,
        }
    }
}

/// A finding, the lines it is about, and the change that fixes it.
type Found = (Finding, Vec<Location>, EnvChange);

struct Finder<'a> {
    housekeeper: &'a Housekeeper,
    environment: &'a Environment,
    session: &'a Session,
    /// The home folder with its symlinks resolved, as the startup files' paths are.
    home: PathBuf,
    /// Housekeeper's own files, likewise.
    own: Vec<PathBuf>,
    /// The system has a file for the apps started from the menu that Housekeeper writes.
    menu: bool,
}

impl Finder<'_> {
    fn findings(&self) -> Vec<Found> {
        let mut found = Vec::new();
        self.bash_only(&mut found);
        self.menu_lacks(&mut found);
        self.library_path(&mut found);
        self.path_folders(&mut found);
        self.aliases(&mut found);
        self.plain_secrets(&mut found);
        found
    }

    /// A line Housekeeper may change: in the home folder.
    fn changeable(&self, location: &Location) -> bool {
        location.file.starts_with(&self.home)
    }

    /// A line of the user's: in the home folder, not in Housekeeper's files.
    fn yours(&self, location: &Location) -> bool {
        self.changeable(location) && !self.own.contains(&location.file)
    }

    /// The `PATH` change at `location` is plain: no condition guards it and its value is known.
    fn plain(&self, location: &Location) -> bool {
        self.environment.settings.iter().any(|setting| {
            setting.location == *location
                && matches!(setting.sets, Sets::Path { .. })
                && !setting.conditional
                && !setting.computed
        })
    }

    /// The settings of the variable `name` (an alias when `alias`).
    fn of<'s>(&'s self, name: &'s str, alias: bool) -> impl Iterator<Item = &'s Setting> + 's {
        self.environment
            .settings
            .iter()
            .filter(move |setting| match &setting.sets {
                Sets::Variable { name: n, .. } => !alias && n == name,
                Sets::Alias { name: n, .. } => alias && n == name,
                _ => false,
            })
    }

    /// The menu apps' session has the variable `name` now.
    fn menu_has(&self, name: &str) -> bool {
        self.session
            .menu
            .as_ref()
            .is_some_and(|vars| vars.iter().any(|var| var.name == name))
    }

    /// Variables and aliases bash gets and zsh, the user's shell, does not: Housekeeper's own file, which both load,
    /// can give zsh them too.
    fn bash_only(&self, found: &mut Vec<Found>) {
        let zsh_is_yours = self
            .housekeeper
            .host
            .var("SHELL")
            .and_then(|shell| Path::new(shell).file_name())
            .is_some_and(|shell| shell == "zsh");
        let zsh_read = self
            .environment
            .paths
            .iter()
            .any(|path| matches!(path.reader, Reader::ZshLogin | Reader::ZshInteractive));
        if !zsh_is_yours || !zsh_read {
            return;
        }
        let bash = |setting: &Setting| {
            setting
                .seen_by
                .iter()
                .any(|reader| matches!(reader, Reader::BashLogin | Reader::BashInteractive))
        };
        // A terminal's zsh also gets what the menu apps get.
        let zsh = |setting: &Setting| {
            setting
                .seen_by
                .iter()
                .any(|reader| matches!(reader, Reader::ZshLogin | Reader::ZshInteractive | Reader::Menu))
        };
        let mut names: Vec<(&str, bool)> = Vec::new();
        for setting in self.environment.settings.iter().filter(|setting| bash(setting)) {
            let key = match &setting.sets {
                Sets::Variable {
                    name, secret: false, ..
                } if !kept_to_bash(name) => (name.as_str(), false),
                Sets::Alias { name, .. } => (name.as_str(), true),
                _ => continue,
            };
            if !names.contains(&key) {
                names.push(key);
            }
        }
        for (name, alias) in names {
            if self.of(name, alias).any(zsh) || (!alias && self.menu_has(name)) {
                continue;
            }
            if shared_value(&self.environment.settings, name, alias).is_err() {
                continue;
            }
            found.push((
                Finding::BashOnly {
                    name: name.to_string(),
                    alias,
                },
                self.of(name, alias)
                    .filter(|setting| bash(setting))
                    .map(|setting| setting.location.clone())
                    .collect(),
                EnvChange::Share {
                    name: name.to_string(),
                    alias,
                    reach: Reach::Shells,
                },
            ));
        }
    }

    /// Variables development tools look for that the shells get and the apps started from the menu (an IDE) do not.
    fn menu_lacks(&self, found: &mut Vec<Found>) {
        if !self.menu {
            return;
        }
        for name in TOOL_VARIABLES {
            let shells: Vec<&Setting> = self
                .of(name, false)
                .filter(|setting| setting.seen_by.iter().any(|reader| reader.shell().is_some()))
                .collect();
            let menu = self
                .of(name, false)
                .any(|setting| setting.seen_by.contains(&Reader::Menu));
            if shells.is_empty() || menu || self.menu_has(name) {
                continue;
            }
            if shared_value(&self.environment.settings, name, false).is_err() {
                continue;
            }
            found.push((
                Finding::MenuLacks { name: name.to_string() },
                shells.iter().map(|setting| setting.location.clone()).collect(),
                EnvChange::Share {
                    name: name.to_string(),
                    alias: false,
                    reach: Reach::Menu,
                },
            ));
        }
    }

    /// `LD_LIBRARY_PATH` set with no condition, by a line Housekeeper may change.
    fn library_path(&self, found: &mut Vec<Found>) {
        let name = "LD_LIBRARY_PATH";
        let lines: Vec<Location> = self
            .of(name, false)
            .filter(|setting| !setting.conditional)
            .map(|setting| setting.location.clone())
            .collect();
        if lines.iter().any(|line| self.changeable(line)) {
            found.push((
                Finding::LibraryPath,
                lines,
                EnvChange::UnsetVariable {
                    name: name.into(),
                    profile: None,
                },
            ));
        }
    }

    /// Folders on `PATH` that do not exist, and folders put there again where an earlier copy already is, by lines
    /// Housekeeper may change.
    fn path_folders(&self, found: &mut Vec<Found>) {
        let host = &self.housekeeper.host;
        let mut missing: Vec<(PathBuf, PathBuf, Vec<Location>)> = Vec::new();
        let mut repeated: Vec<(PathBuf, PathBuf)> = Vec::new();
        for folder in self.environment.paths.iter().flat_map(|path| &path.folders) {
            let Some(from) = folder.from.as_ref().filter(|from| self.changeable(from)) else {
                continue;
            };
            let real = host.canonical(&folder.folder);
            if !folder.exists && !folder.conditional {
                match missing.iter_mut().find(|(r, _, _)| *r == real) {
                    Some((_, _, lines)) if lines.contains(from) => {}
                    Some((_, _, lines)) => lines.push(from.clone()),
                    None => missing.push((real, folder.folder.clone(), vec![from.clone()])),
                }
            } else if folder.same_as.is_some() && repeated.iter().all(|(r, _)| *r != real) {
                repeated.push((real, folder.folder.clone()));
            }
        }
        for (real, folder) in repeated {
            if missing.iter().any(|(r, _, _)| *r == real) {
                continue;
            }
            let mut lines: Vec<Location> = repeats(&self.environment.paths, host, &real)
                .into_iter()
                .filter(|line| self.yours(line) && self.plain(line))
                .collect();
            if !lines.is_empty() {
                sort(&mut lines);
                found.push((
                    Finding::Repeated { folder: folder.clone() },
                    lines,
                    EnvChange::DropRepeats { folder },
                ));
            }
        }
        for (_, folder, mut lines) in missing {
            sort(&mut lines);
            found.push((
                Finding::Missing {
                    file: host.exists(&folder),
                    folder: folder.clone(),
                },
                lines,
                EnvChange::RemovePath { folder, profile: None },
            ));
        }
    }

    /// Aliases that run `fgrep` or `egrep`, and aliases named like a program on `PATH` that run something else.
    fn aliases(&self, found: &mut Vec<Found>) {
        let mut names: Vec<&str> = Vec::new();
        let mut hides = Vec::new();
        for setting in &self.environment.settings {
            let Sets::Alias { name, value } = &setting.sets else {
                continue;
            };
            if names.contains(&name.as_str()) {
                continue;
            }
            names.push(name);
            let lines: Vec<Location> = self.of(name, true).map(|setting| setting.location.clone()).collect();
            if let Some((command, value)) = modern_grep(value) {
                found.push((
                    Finding::Obsolete {
                        name: name.clone(),
                        command: command.to_string(),
                    },
                    lines.clone(),
                    EnvChange::SetAlias {
                        name: name.clone(),
                        value,
                        profile: None,
                    },
                ));
            }
            let Some(runs) = runs(value) else {
                continue;
            };
            // `fgrep` standing for `grep -F` runs what it is named for.
            let same = runs == name.as_str()
                || runs.ends_with(&format!("/{name}"))
                || (runs == "grep" && matches!(name.as_str(), "fgrep" | "egrep"));
            if same || !lines.iter().any(|line| self.changeable(line)) {
                continue;
            }
            if let Some(program) = self.housekeeper.locate(name).into_iter().next() {
                hides.push((
                    Finding::Hides {
                        name: name.clone(),
                        program,
                        runs: runs.to_string(),
                    },
                    lines,
                    EnvChange::UnsetAlias {
                        name: name.clone(),
                        profile: None,
                    },
                ));
            }
        }
        found.extend(hides);
    }

    /// Secrets that lines of the user's write in plain text, where any program that reads the file can see them: the
    /// keyring can keep them instead (D65). A line that computes the value (`$(pass show …)`) keeps none.
    fn plain_secrets(&self, found: &mut Vec<Found>) {
        let plain = |setting: &Setting| !setting.computed && self.yours(&setting.location);
        let mut names: Vec<&str> = Vec::new();
        for setting in &self.environment.settings {
            let Sets::Variable { name, secret: true, .. } = &setting.sets else {
                continue;
            };
            if !plain(setting) || names.contains(&name.as_str()) {
                continue;
            }
            names.push(name);
            found.push((
                Finding::PlainSecret { name: name.clone() },
                self.of(name, false)
                    .filter(|setting| plain(setting))
                    .map(|setting| setting.location.clone())
                    .collect(),
                EnvChange::MoveToKeyring { name: name.clone() },
            ));
        }
    }
}

/// In file order.
fn sort(lines: &mut [Location]) {
    lines.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
}

/// A variable not worth giving zsh: one only bash uses, which zsh has its own for (`BASH_*`, `HIST*`, the prompts),
/// or `LD_LIBRARY_PATH`, which is better set for no shell.
fn kept_to_bash(name: &str) -> bool {
    ["BASH", "HIST", "PROMPT_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || matches!(
            name,
            "PS0"
                | "PS1"
                | "PS2"
                | "PS3"
                | "PS4"
                | "FIGNORE"
                | "GLOBIGNORE"
                | "INPUTRC"
                | "TIMEFORMAT"
                | "LD_LIBRARY_PATH"
        )
}

/// The command an alias runs: its first word after assignments and words like `command` or `sudo`, without a
/// leading `\`.
fn runs(value: &str) -> Option<&str> {
    value
        .split_whitespace()
        .find(|word| !word.contains('=') && !PREFIXES.contains(word))
        .map(|word| word.trim_start_matches('\\'))
}

/// `value` with each `fgrep` or `egrep` it runs as a command written `grep -F` or `grep -E`, and the first of them;
/// `None` when it runs neither.
fn modern_grep(value: &str) -> Option<(&'static str, String)> {
    let mut first = None;
    let mut at_command = true;
    let words: Vec<&str> = value
        .split(' ')
        .map(|word| {
            let modern = match word {
                "fgrep" if at_command => Some(("fgrep", "grep -F")),
                "egrep" if at_command => Some(("egrep", "grep -E")),
                _ => None,
            };
            if !word.is_empty() {
                at_command = (at_command && word.contains('=')) || word.ends_with(['|', ';', '&', '(']);
            }
            match modern {
                Some((command, modern)) => {
                    first.get_or_insert(command);
                    modern
                }
                None => word,
            }
        })
        .collect();
    first.map(|command| (command, words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::ChangeOutcome;
    use crate::queue::Cancel;
    use crate::stub::housekeeper_reading_with;
    use crate::testing::{Fixture, HOME};
    use crate::{StartupFile, StartupFiles, Syntax};

    fn home(path: &str) -> PathBuf {
        Path::new(HOME).join(path)
    }

    fn reading(reader: Reader, file: &str, syntax: Syntax) -> StartupFiles {
        StartupFiles {
            reader,
            files: vec![StartupFile {
                path: home(file),
                syntax,
            }],
        }
    }

    /// Bash reading `~/.bashrc`, zsh reading `~/.zshrc`, the menu apps reading Housekeeper's `environment.d` file;
    /// the user's shell is zsh.
    fn housekeeper(fixture: &Fixture) -> Housekeeper {
        let readers = vec![
            reading(Reader::BashInteractive, ".bashrc", Syntax::Sh),
            reading(Reader::ZshInteractive, ".zshrc", Syntax::Sh),
            reading(
                Reader::Menu,
                ".config/environment.d/60-housekeeper.conf",
                Syntax::ExpandedAssignments,
            ),
        ];
        housekeeper_reading_with(fixture, readers, &[("PATH", "/usr/bin"), ("SHELL", "/usr/bin/zsh")])
    }

    fn ids(suggestions: &Suggestions) -> Vec<&str> {
        suggestions.suggestions.iter().map(|s| s.id.as_str()).collect()
    }

    fn fix(hk: &Housekeeper, id: &str) -> ChangeOutcome {
        let suggestions = hk.suggestions();
        let suggestion = suggestions.suggestions.iter().find(|s| s.id == id).unwrap();
        assert_eq!(suggestion.review.blockers, Vec::<String>::new(), "{id}");
        hk.environment_still_as_reviewed(&suggestion.review).unwrap();
        hk.change_environment(&suggestion.review, &Cancel::default(), &|_| {})
            .entry
            .outcome
    }

    fn read(hk: &Housekeeper, path: &str) -> String {
        hk.host.read_optional(home(path)).unwrap().unwrap_or_default()
    }

    #[test]
    fn each_finding_names_its_lines_and_its_fix_and_a_fix_carried_out_makes_it_go() {
        let fixture = Fixture::new();
        fixture.dir(&home(".local/bin").to_string_lossy());
        fixture.executable("/usr/bin/cat", "");
        fixture.executable("/usr/bin/fgrep", "");
        let bashrc = "export JAVA_HOME=/opt/jdk\n\
                      export LD_LIBRARY_PATH=/opt/cuda/lib64\n\
                      export PATH=\"$HOME/.local/bin:$PATH\"\n\
                      export PATH=\"$PATH:$HOME/.local/bin:/opt/tools/bin\"\n\
                      export PATH=\"/opt/gone/bin:$PATH\"\n\
                      alias ll='ls -l'\n\
                      alias cat='batcat -p'\n\
                      alias fgrep='fgrep --color=auto'\n\
                      if [ -n \"$WORK\" ]; then export GOPATH=/work/go; fi\n\
                      export HISTSIZE=5000\n";
        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        fixture.dir("/opt/tools/bin");
        fixture.file(&home(".zshrc").to_string_lossy(), "export EDITOR=vim\n");
        let hk = housekeeper(&fixture);

        let suggestions = hk.suggestions();
        assert_eq!(
            ids(&suggestions),
            [
                "bash-only:variable:JAVA_HOME",
                "bash-only:alias:ll",
                "bash-only:alias:cat",
                "bash-only:alias:fgrep",
                "menu-lacks:variable:JAVA_HOME",
                "library-path:variable:LD_LIBRARY_PATH",
                &format!("repeated:path:{HOME}/.local/bin"),
                "missing:path:/opt/gone/bin",
                "obsolete:alias:fgrep",
                "hides:alias:cat",
            ]
        );
        let at = |line| Location {
            file: home(".bashrc"),
            line,
        };
        let lines: Vec<&[Location]> = suggestions.suggestions.iter().map(|s| s.lines.as_slice()).collect();
        assert_eq!(
            lines,
            [
                &[at(1)][..],
                &[at(6)],
                &[at(7)],
                &[at(8)],
                &[at(1)],
                &[at(2)],
                &[at(4)],
                &[at(5)],
                &[at(8)],
                &[at(7)],
            ]
        );
        assert!(suggestions.suggestions.iter().all(|s| s.review.blockers.is_empty()));
        assert_eq!(
            suggestions.suggestions[9].finding,
            Finding::Hides {
                name: "cat".into(),
                program: "/usr/bin/cat".into(),
                runs: "batcat".into(),
            }
        );

        // The repeat goes out of its line, the other folder stays.
        assert_eq!(
            fix(&hk, &format!("repeated:path:{HOME}/.local/bin")),
            ChangeOutcome::Done
        );
        assert!(read(&hk, ".bashrc").contains("export PATH=\"$PATH:/opt/tools/bin\"\n"));
        // fgrep becomes `grep -F` in place, so it hides nothing.
        assert_eq!(fix(&hk, "obsolete:alias:fgrep"), ChangeOutcome::Done);
        assert!(read(&hk, ".bashrc").contains("alias fgrep='grep -F --color=auto'\n"));
        // zsh gets the alias from Housekeeper's file, which `~/.zshrc` now loads; `~/.bashrc` keeps its line.
        assert_eq!(fix(&hk, "bash-only:alias:ll"), ChangeOutcome::Done);
        assert!(read(&hk, ".config/housekeeper/env.sh").contains("alias ll='ls -l'\n"));
        assert!(read(&hk, ".zshrc").contains(". \"$HOME/.config/housekeeper/env.sh\""));
        assert!(read(&hk, ".bashrc").contains("alias ll='ls -l'\n"));
        // The menu apps get JAVA_HOME as the shells do.
        assert_eq!(fix(&hk, "menu-lacks:variable:JAVA_HOME"), ChangeOutcome::Done);
        assert!(read(&hk, ".config/environment.d/60-housekeeper.conf").contains("JAVA_HOME=/opt/jdk\n"));

        // A terminal's zsh starts from what the menu apps get, so it has JAVA_HOME now too.
        let after = hk.suggestions();
        assert_eq!(
            ids(&after),
            [
                "bash-only:alias:cat",
                "bash-only:alias:fgrep",
                "library-path:variable:LD_LIBRARY_PATH",
                "missing:path:/opt/gone/bin",
                "hides:alias:cat",
            ]
        );
    }

    #[test]
    fn a_fix_is_not_offered_where_it_would_change_what_a_shell_gets() {
        let fixture = Fixture::new();
        fixture.dir(&home(".local/bin").to_string_lossy());
        fixture.dir(&home("bin").to_string_lossy());
        // `~/.profile` puts `~/bin` first for a login bash only; a terminal's bash gets it from `~/.bashrc` alone.
        fixture.file(
            &home(".profile").to_string_lossy(),
            "export PATH=\"$HOME/bin:$PATH\"\n. \"$HOME/.bashrc\"\n",
        );
        let bashrc = "export PATH=\"$PATH:$HOME/bin\"\n\
                      export EDITOR=vim\n\
                      [ -n \"$SSH_TTY\" ] && export EDITOR=nano\n\
                      PATH=\"$HOME/.local/bin:$PATH\"\n\
                      [ -d \"$HOME/.local/bin\" ] && PATH=\"$HOME/.local/bin:$PATH\"\n";
        fixture.file(&home(".bashrc").to_string_lossy(), bashrc);
        let readers = vec![
            StartupFiles {
                reader: Reader::BashLogin,
                files: vec![StartupFile {
                    path: home(".profile"),
                    syntax: Syntax::Sh,
                }],
            },
            reading(Reader::BashInteractive, ".bashrc", Syntax::Sh),
            reading(Reader::ZshInteractive, ".zshrc", Syntax::Sh),
        ];
        let hk = housekeeper_reading_with(
            &fixture,
            readers.clone(),
            &[("PATH", "/usr/bin"), ("SHELL", "/bin/zsh")],
        );
        // `~/bin` from `~/.bashrc` is a repeat for a login bash but the only copy in a terminal's; EDITOR is set only
        // under a condition in one of its lines; `~/.local/bin`'s earlier copy is guarded by a test.
        assert_eq!(ids(&hk.suggestions()), Vec::<&str>::new());

        // Set plainly alone, EDITOR is a finding while the user's shell is zsh, and not while it is bash.
        fixture.file(&home(".bashrc").to_string_lossy(), "export EDITOR=vim\n");
        for (shell, expected) in [
            ("/bin/zsh", vec!["bash-only:variable:EDITOR"]),
            ("/bin/bash", Vec::new()),
        ] {
            let hk = housekeeper_reading_with(&fixture, readers.clone(), &[("PATH", "/usr/bin"), ("SHELL", shell)]);
            assert_eq!(ids(&hk.suggestions()), expected, "{shell}");
        }
    }

    #[test]
    fn a_repeat_in_a_file_a_login_loads_under_a_condition_is_still_offered() {
        // Debian's and Fedora's login files load ~/.bashrc inside `if`; both copies hang on that one loading.
        let fixture = Fixture::new();
        fixture.dir(&home("tools").to_string_lossy());
        fixture.file(
            &home(".profile").to_string_lossy(),
            "if [ \"$BASH\" ]; then\n  if [ -f ~/.bashrc ]; then\n    . ~/.bashrc\n  fi\nfi\n",
        );
        fixture.file(
            &home(".bashrc").to_string_lossy(),
            "export PATH=\"$PATH:$HOME/tools\"\nexport PATH=\"$HOME/tools:$PATH\"\n",
        );
        let readers = vec![
            reading(Reader::BashLogin, ".profile", Syntax::Sh),
            reading(Reader::BashInteractive, ".bashrc", Syntax::Sh),
        ];
        let hk = housekeeper_reading_with(&fixture, readers, &[("PATH", "/usr/bin"), ("SHELL", "/bin/bash")]);

        let suggestions = hk.suggestions();
        assert_eq!(ids(&suggestions), [format!("repeated:path:{HOME}/tools").as_str()]);
        assert_eq!(
            suggestions.suggestions[0].lines,
            [Location {
                file: home(".bashrc"),
                line: 1
            }]
        );
    }

    #[test]
    fn a_secret_a_line_of_yours_writes_out_is_offered_to_the_keyring_and_never_shown() {
        let fixture = Fixture::new();
        fixture.file(
            &home(".bashrc").to_string_lossy(),
            "export GH_TOKEN=ghp_x\nexport NPM_TOKEN=\"$(cat ~/.npm-token)\"\n",
        );
        let hk = housekeeper(&fixture);

        let suggestions = hk.suggestions();
        // A value computed when the shell starts is not written in the file.
        assert_eq!(ids(&suggestions), ["plain-secret:variable:GH_TOKEN"]);
        let suggestion = &suggestions.suggestions[0];
        assert_eq!(
            suggestion.lines,
            [Location {
                file: home(".bashrc"),
                line: 1
            }]
        );
        // Without the keyring's command, the fix says why it cannot be made.
        assert_eq!(suggestion.review.blockers, ["keyring is not installed"]);
        assert!(!serde_json::to_string(&suggestions).unwrap().contains("ghp_x"));
    }

    #[test]
    fn grep_aliases_are_rewritten_only_where_they_run_the_old_names() {
        assert_eq!(
            modern_grep("fgrep --color=auto"),
            Some(("fgrep", "grep -F --color=auto".into()))
        );
        assert_eq!(
            modern_grep("ps aux | egrep -i 'a|b'; LC_ALL=C fgrep x"),
            Some(("egrep", "ps aux | grep -E -i 'a|b'; LC_ALL=C grep -F x".into()))
        );
        assert_eq!(modern_grep("man egrep"), None);
        assert_eq!(runs("LC_ALL=C sudo \\ls -l"), Some("ls"));
    }
}
