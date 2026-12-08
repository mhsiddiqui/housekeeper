//! `housekeeper startup` and `housekeeper defaults`: what starts at login, and which app opens each kind of file and
//! link (plan 10.5, D71).

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::{DefaultApp, DefaultEntry, DefaultHow, Defaults, Origin, Startup, StartupEntry, StartupKind};

use crate::env::tilde;
use crate::table::Table;

/// Everything that starts at login, in a table; why an entry does not start goes after it.
pub fn render_startup(startup: &Startup, home: &Path, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
    if startup.entries.is_empty() {
        writeln!(out, "Nothing is set to start at login.")?;
    } else {
        let mut table = Table::new(["ID", "NAME", "STARTS", "FROM", "OWNER", "COMMAND"]);
        for entry in &startup.entries {
            table.row([
                entry.entry.id.clone(),
                entry.entry.name.clone(),
                if entry.entry.enabled { "yes" } else { "no" }.to_string(),
                match entry.entry.from {
                    Origin::User => "you",
                    Origin::System => "system",
                }
                .to_string(),
                owner_text(entry),
                entry.entry.command.clone().unwrap_or_default(),
            ]);
        }
        table.write(out)?;
        let off: Vec<&StartupEntry> = startup.entries.iter().filter(|entry| !entry.entry.enabled).collect();
        if !off.is_empty() {
            writeln!(out, "\nNot started:")?;
            for entry in off {
                writeln!(
                    out,
                    "  {}: {} ({})",
                    entry.entry.id,
                    entry.entry.off_because.as_deref().unwrap_or("it is turned off"),
                    tilde(&entry.entry.file.to_string_lossy(), home)
                )?;
            }
        }
        let kinds = |kind| startup.entries.iter().filter(|entry| entry.entry.kind == kind).count();
        writeln!(
            err,
            "\n{} at login: {} desktop entries and {} units of your systemd. An entry with no owner was made by you or \
             by a program, not by a package.",
            crate::count(startup.entries.len(), "thing"),
            kinds(StartupKind::Autostart),
            kinds(StartupKind::UserUnit),
        )?;
    }
    for warning in &startup.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `name (source)` of the item that owns the entry's file, or `-`.
fn owner_text(entry: &StartupEntry) -> String {
    match &entry.owner {
        Some(owner) => match &owner.key {
            Some(key) => format!("{} ({key})", owner.name),
            None => owner.name.clone(),
        },
        None => "-".to_string(),
    }
}

/// Each listed type with the app that opens it, how that came about and which item the app belongs to. `all` lists every
/// type; `only` names the ones to list.
pub fn render_defaults(
    defaults: &Defaults,
    only: &[String],
    all: bool,
    home: &Path,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<()> {
    let shown: Vec<&DefaultEntry> = defaults
        .entries
        .iter()
        .filter(|entry| {
            if only.is_empty() {
                all || entry.listed_by_default()
            } else {
                only.contains(&entry.mime)
            }
        })
        .collect();
    if shown.is_empty() {
        writeln!(out, "No app is listed for those types.")?;
    } else {
        let mut table = Table::new(["TYPE", "OPENED BY", "ITEM", "CHOSEN BY", "OTHERS"]);
        for entry in &shown {
            table.row([
                entry.mime.clone(),
                entry.app.as_ref().map_or_else(|| "-".to_string(), app_text),
                entry
                    .app
                    .as_ref()
                    .and_then(|app| app.item.clone())
                    .unwrap_or_else(|| "-".to_string()),
                match &entry.how {
                    Some(DefaultHow::Chosen { file, .. }) => tilde(&file.to_string_lossy(), home),
                    Some(DefaultHow::First) => "nobody (the first app that opens it)".to_string(),
                    None => "-".to_string(),
                },
                {
                    let mut names: Vec<String> = Vec::new();
                    for other in entry.others.iter().map(app_text) {
                        if !names.contains(&other) {
                            names.push(other);
                        }
                    }
                    names.join(", ")
                },
            ]);
        }
        table.write(out)?;
        if only.is_empty() && !all {
            writeln!(
                err,
                "\nThe types you chose an app for, and the common ones; `--all` lists every type an app \
                 says it opens."
            )?;
        }
    }
    Ok(())
}

/// The app's name in the menu, else its ID.
fn app_text(app: &DefaultApp) -> String {
    app.name.clone().unwrap_or_else(|| app.id.clone())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::{RawStartup, SourceId, StartupOwner};

    use super::*;

    fn entry(id: &str, enabled: bool, why: Option<&str>, owner: Option<(&str, &str)>) -> StartupEntry {
        StartupEntry {
            entry: RawStartup {
                id: id.into(),
                kind: StartupKind::Autostart,
                name: id.trim_start_matches("autostart:").into(),
                command: Some("run".into()),
                file: PathBuf::from("/home/u/.config/autostart/x.desktop"),
                from: Origin::User,
                enabled,
                off_because: why.map(str::to_string),
            },
            owner: owner.map(|(key, name)| StartupOwner {
                source: SourceId::new("dpkg"),
                key: Some(key.into()),
                name: name.into(),
            }),
        }
    }

    #[test]
    fn each_entry_says_whether_it_starts_who_owns_it_and_why_not() {
        let startup = Startup {
            schema: 1,
            entries: vec![
                entry("autostart:a.desktop", true, None, Some(("dpkg:dropbox", "Dropbox"))),
                entry("autostart:b.desktop", false, Some("it is hidden (Hidden=true)"), None),
            ],
            warnings: Vec::new(),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render_startup(&startup, Path::new("/home/u"), &mut out, &mut err).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("autostart:a.desktop  a.desktop  yes     you   Dropbox (dpkg:dropbox)  run"),
            "{out}"
        );
        assert!(out.contains("autostart:b.desktop  b.desktop  no      you   -"), "{out}");
        assert!(
            out.contains(
                "Not started:\n  autostart:b.desktop: it is hidden (Hidden=true) (~/.config/autostart/x.desktop)"
            ),
            "{out}"
        );
    }

    #[test]
    fn the_short_list_is_the_chosen_and_the_common_types_and_naming_one_lists_it_alone() {
        let app = |id: &str| DefaultApp {
            id: format!("{id}.desktop"),
            name: Some(id.to_string()),
            item: Some(format!("dpkg:{id}")),
            item_name: None,
        };
        let entry = |mime: &str, how: Option<DefaultHow>, common: bool| DefaultEntry {
            mime: mime.into(),
            app: Some(app("firefox")),
            how,
            others: vec![app("chromium")],
            common,
        };
        let defaults = Defaults {
            schema: 1,
            entries: vec![
                entry(
                    "text/html",
                    Some(DefaultHow::Chosen {
                        file: PathBuf::from("/home/u/.config/mimeapps.list"),
                        user: true,
                    }),
                    true,
                ),
                entry("image/x-odd", Some(DefaultHow::First), false),
            ],
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render_defaults(&defaults, &[], false, Path::new("/home/u"), &mut out, &mut err).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("text/html  firefox    dpkg:firefox  ~/.config/mimeapps.list  chromium"),
            "{out}"
        );
        assert!(!out.contains("image/x-odd"), "{out}");
        let mut out = Vec::new();
        render_defaults(
            &defaults,
            &["image/x-odd".into()],
            false,
            Path::new("/home/u"),
            &mut out,
            &mut err,
        )
        .unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .contains("nobody (the first app that opens it)")
        );
    }
}
