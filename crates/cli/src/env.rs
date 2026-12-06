//! Text output of `housekeeper env`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use housekeeper_core::{AddedBy, Environment, Location, Reader, SessionVariable, Sets, Setting};

use crate::table::Table;

/// Whether `setting` sets the variable or alias `name`; `PATH` names every change to `PATH`.
pub fn sets(setting: &Setting, name: &str) -> bool {
    match &setting.sets {
        Sets::Variable { name: set, .. } | Sets::Alias { name: set, .. } => set == name,
        Sets::Path { .. } => name == "PATH",
        Sets::Command => false,
    }
}

/// One table each for variables, `PATH` changes, aliases and the commands only running would explain, in the order
/// the shells meet them. Paths in `home` are shown from `~`.
pub fn render(environment: &Environment, home: &Path, out: &mut impl Write) -> io::Result<()> {
    let mut sections: Vec<(&str, Vec<u8>)> = Vec::new();
    let of = |wanted: fn(&Sets) -> bool| -> Vec<&Setting> {
        environment.settings.iter().filter(|s| wanted(&s.sets)).collect()
    };

    let variables = of(|sets| matches!(sets, Sets::Variable { .. }));
    if !variables.is_empty() {
        let mut table = Table::new(["NAME", "VALUE", "FOR", "SET IN", "NOTE", "ADDED BY"]);
        for setting in variables {
            if let Sets::Variable { name, value, secret } = &setting.sets {
                let value = match (secret, value) {
                    (true, _) => "(hidden: looks like a secret)".to_string(),
                    (false, Some(value)) => tilde(value, home),
                    (false, None) => setting.text.clone().unwrap_or_default(),
                };
                let [a, b, c, d] = shared(setting, home);
                table.row([name.clone(), value, a, b, c, d]);
            }
        }
        sections.push(("Variables", written(&table)?));
    }

    let path = of(|sets| matches!(sets, Sets::Path { .. }));
    if !path.is_empty() {
        let mut table = Table::new(["CHANGE", "FOR", "SET IN", "NOTE", "ADDED BY"]);
        for setting in path {
            if let Sets::Path {
                before,
                after,
                replaces,
            } = &setting.sets
            {
                let change = if setting.computed {
                    setting.text.clone().unwrap_or_default()
                } else if *replaces {
                    format!("set to {}", folders(before, home))
                } else {
                    [(before, "at the front"), (after, "at the end")]
                        .iter()
                        .filter(|(list, _)| !list.is_empty())
                        .map(|(list, place)| format!("{} {place}", folders(list, home)))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let [a, b, c, d] = shared(setting, home);
                table.row([change, a, b, c, d]);
            }
        }
        sections.push(("PATH", written(&table)?));
    }

    let aliases = of(|sets| matches!(sets, Sets::Alias { .. }));
    if !aliases.is_empty() {
        let mut table = Table::new(["NAME", "VALUE", "FOR", "SET IN", "NOTE", "ADDED BY"]);
        for setting in aliases {
            if let Sets::Alias { name, value } = &setting.sets {
                let [a, b, c, d] = shared(setting, home);
                table.row([name.clone(), value.clone(), a, b, c, d]);
            }
        }
        sections.push(("Aliases", written(&table)?));
    }

    let commands = of(|sets| matches!(sets, Sets::Command));
    if !commands.is_empty() {
        let mut table = Table::new(["LINE", "FOR", "SET IN", "NOTE", "ADDED BY"]);
        for setting in commands {
            let [a, b, c, d] = shared(setting, home);
            table.row([setting.text.clone().unwrap_or_default(), a, b, c, d]);
        }
        sections.push((
            "Commands that may set more (only running them would tell)",
            written(&table)?,
        ));
    }

    for (index, (title, table)) in sections.iter().enumerate() {
        if index > 0 {
            writeln!(out)?;
        }
        writeln!(out, "{title}")?;
        out.write_all(table)?;
    }
    if sections.is_empty() {
        writeln!(out, "No startup file sets a variable, a PATH folder or an alias.")?;
    }
    if let Some(session) = &environment.session {
        fn unset(vars: &[SessionVariable]) -> Vec<&str> {
            vars.iter()
                .filter(|var| !var.from_files)
                .map(|var| var.name.as_str())
                .collect()
        }
        let mut lists = vec![("This session also has", unset(&session.here))];
        if let Some(menu) = &session.menu {
            lists.push(("Apps started from the menu also get", unset(menu)));
        }
        for (title, names) in lists.into_iter().filter(|(_, names)| !names.is_empty()) {
            writeln!(out)?;
            writeln!(
                out,
                "{title}, from no startup file read (a terminal, the login or a program set them):"
            )?;
            wrapped(&names, out)?;
        }
    }
    Ok(())
}

/// What the running session has for `name`, beside what the files set: Housekeeper's own value and the menu apps'.
pub fn render_session_value(environment: &Environment, name: &str, out: &mut impl Write) -> io::Result<()> {
    let Some(session) = &environment.session else {
        return Ok(());
    };
    let value = |vars: &[SessionVariable]| match vars.iter().find(|var| var.name == name) {
        None => "not set".to_string(),
        Some(var) if var.secret => format!("{name} is set (hidden: looks like a secret)"),
        Some(var) => format!("{name}={}", var.value.as_deref().unwrap_or_default()),
    };
    if name == "PATH" {
        return writeln!(out, "This session's PATH, folder by folder: `housekeeper path`.");
    }
    writeln!(out, "This session:  {}", value(&session.here))?;
    if let Some(menu) = &session.menu {
        writeln!(out, "Menu apps now: {}", value(menu))?;
    }
    Ok(())
}

/// `names`, comma-separated, in lines of at most 100 characters.
fn wrapped(names: &[&str], out: &mut impl Write) -> io::Result<()> {
    let mut line = String::new();
    for (index, name) in names.iter().enumerate() {
        let piece = if index + 1 < names.len() {
            format!("{name},")
        } else {
            (*name).to_string()
        };
        if !line.is_empty() && line.len() + 1 + piece.len() > 100 {
            writeln!(out, "{line}")?;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&piece);
    }
    if !line.is_empty() {
        writeln!(out, "{line}")?;
    }
    Ok(())
}

pub fn written<const N: usize>(table: &Table<N>) -> io::Result<Vec<u8>> {
    let mut text = Vec::new();
    table.write(&mut text)?;
    Ok(text)
}

/// Who reads it, where it is set, what to know, and who added it.
fn shared(setting: &Setting, home: &Path) -> [String; 4] {
    let note = [(setting.conditional, "conditional"), (setting.computed, "computed")]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, word)| *word)
        .collect::<Vec<_>>()
        .join(", ");
    let mut set_in = location(&setting.location, home);
    if let Some(from) = setting.loaded_from.first() {
        let more = if setting.loaded_from.len() > 1 { ", …" } else { "" };
        set_in.push_str(&format!(" (from {}{more})", location(from, home)));
    }
    [
        readers(&setting.seen_by),
        set_in,
        note,
        setting.added_by.as_ref().map(added_by).unwrap_or_default(),
    ]
}

/// `bash, zsh (login), menu apps`: a shell whose login and terminal shells both read it is named alone.
pub fn readers(seen_by: &[Reader]) -> String {
    let has = |reader| seen_by.contains(&reader);
    let mut parts: Vec<String> = Vec::new();
    for (shell, login, terminal) in [
        ("bash", Reader::BashLogin, Reader::BashInteractive),
        ("zsh", Reader::ZshLogin, Reader::ZshInteractive),
    ] {
        match (has(login), has(terminal)) {
            (true, true) => parts.push(shell.into()),
            (true, false) => parts.push(format!("{shell} (login)")),
            (false, true) => parts.push(format!("{shell} (terminals)")),
            (false, false) => {}
        }
    }
    for (reader, name) in [
        (Reader::ShLogin, "sh (login)"),
        (Reader::Fish, "fish"),
        (Reader::Menu, "menu apps"),
    ] {
        if has(reader) {
            parts.push(name.into());
        }
    }
    parts.join(", ")
}

pub fn added_by(by: &AddedBy) -> String {
    match by.item {
        Some(_) => by.title.clone(),
        None => format!("{} (not installed)", by.title),
    }
}

fn folders(folders: &[PathBuf], home: &Path) -> String {
    folders
        .iter()
        .map(|folder| tilde(&folder.to_string_lossy(), home))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn location(location: &Location, home: &Path) -> String {
    format!("{}:{}", tilde(&location.file.to_string_lossy(), home), location.line)
}

/// `~/x` for a path in the home folder.
pub fn tilde(path: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    match path.strip_prefix(home.as_ref()) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::ENVIRONMENT_SCHEMA;

    fn setting(sets: Sets, file: &str, line: usize, seen_by: &[Reader]) -> Setting {
        Setting {
            sets,
            location: Location {
                file: PathBuf::from(file),
                line,
            },
            text: None,
            seen_by: seen_by.to_vec(),
            conditional: false,
            computed: false,
            loaded_from: Vec::new(),
            added_by: None,
        }
    }

    #[test]
    fn secrets_stay_hidden_and_a_shell_read_at_login_and_in_terminals_is_named_once() {
        let mut cargo = setting(
            Sets::Path {
                before: vec![PathBuf::from("/home/ana/.cargo/bin")],
                after: Vec::new(),
                replaces: false,
            },
            "/home/ana/.cargo/env",
            9,
            &[Reader::BashLogin, Reader::BashInteractive, Reader::ShLogin],
        );
        cargo.conditional = true;
        cargo.loaded_from = vec![Location {
            file: PathBuf::from("/home/ana/.profile"),
            line: 27,
        }];
        cargo.added_by = Some(AddedBy {
            title: "rustup".into(),
            item: None,
            folder: PathBuf::from("/home/ana/.cargo"),
        });
        let environment = Environment {
            schema: ENVIRONMENT_SCHEMA,
            settings: vec![
                setting(
                    Sets::Variable {
                        name: "GITHUB_TOKEN".into(),
                        value: None,
                        secret: true,
                    },
                    "/home/ana/.bashrc",
                    3,
                    &[Reader::BashInteractive],
                ),
                cargo,
                setting(
                    Sets::Variable {
                        name: "JAVA_HOME".into(),
                        value: Some("/home/ana/jdk".into()),
                        secret: false,
                    },
                    "/home/ana/.config/environment.d/10-java.conf",
                    1,
                    &[Reader::Menu],
                ),
            ],
            files: Vec::new(),
            paths: Vec::new(),
            session: None,
            warnings: Vec::new(),
        };
        let mut out = Vec::new();
        render(&environment, Path::new("/home/ana"), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(
            lines,
            [
                "Variables",
                "NAME          VALUE                          FOR               SET IN                                  NOTE  ADDED BY",
                "GITHUB_TOKEN  (hidden: looks like a secret)  bash (terminals)  ~/.bashrc:3",
                "JAVA_HOME     ~/jdk                          menu apps         ~/.config/environment.d/10-java.conf:1",
                "",
                "PATH",
                "CHANGE                     FOR               SET IN                               NOTE         ADDED BY",
                "~/.cargo/bin at the front  bash, sh (login)  ~/.cargo/env:9 (from ~/.profile:27)  conditional  rustup (not installed)",
            ]
        );
    }
}
