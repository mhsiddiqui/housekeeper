//! Text output of `housekeeper profile` (decision D81).

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::{ProfileEntry, ProfileView, Profiles, Reach};

use crate::env::tilde;
use crate::table::Table;

/// How many of each kind a profile holds.
fn counts(profile: &ProfileView) -> [usize; 3] {
    let mut counts = [0; 3];
    for entry in &profile.entries {
        counts[match entry {
            ProfileEntry::Variable { .. } => 0,
            ProfileEntry::Alias { .. } => 1,
            ProfileEntry::Path { .. } => 2,
        }] += 1;
    }
    counts
}

fn who(reach: Reach) -> &'static str {
    match reach {
        Reach::Everywhere => "shells and menu apps",
        Reach::Shells => "shells",
        Reach::Menu => "menu apps",
    }
}

/// The profiles in a table, and which is active.
pub fn render(profiles: &Profiles, out: &mut impl Write) -> io::Result<()> {
    match &profiles.active {
        Some(active) => writeln!(
            out,
            "Active: {active} (`housekeeper profile use default` goes back to the default)"
        )?,
        None => writeln!(out, "Active: none, the files say the default alone")?,
    }
    if profiles.profiles.is_empty() {
        return writeln!(out, "No profiles yet: `housekeeper profile new NAME` makes one.");
    }
    writeln!(out)?;
    let mut table = Table::new(["NAME", "ACTIVE", "VARIABLES", "ALIASES", "PATH", "NOTE"]);
    for profile in &profiles.profiles {
        let [variables, aliases, folders] = counts(profile);
        table.row([
            profile.name.clone(),
            if profiles.active.as_deref() == Some(profile.name.as_str()) {
                "yes"
            } else {
                ""
            }
            .to_string(),
            variables.to_string(),
            aliases.to_string(),
            folders.to_string(),
            profile.note.clone(),
        ]);
    }
    table.write(out)
}

/// What one profile sets, a secret's value never shown (D65). Paths in `home` are shown from `~`.
pub fn render_one(profile: &ProfileView, active: bool, home: &Path, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "{}{}{}",
        profile.name,
        if active { " (active)" } else { "" },
        if profile.note.is_empty() {
            String::new()
        } else {
            format!(": {}", profile.note)
        }
    )?;
    if profile.entries.is_empty() {
        return writeln!(
            out,
            "It sets nothing yet: `housekeeper env set NAME VALUE --profile {}`.",
            profile.name
        );
    }
    writeln!(out)?;
    let mut table = Table::new(["SETS", "NAME", "VALUE", "FOR"]);
    for entry in &profile.entries {
        table.row(match entry {
            ProfileEntry::Variable {
                name,
                value,
                secret,
                reach,
            } => [
                "variable".to_string(),
                name.clone(),
                match (secret, value) {
                    (true, _) => "(in the keyring)".to_string(),
                    (false, value) => tilde(value.as_deref().unwrap_or_default(), home),
                },
                who(*reach).to_string(),
            ],
            ProfileEntry::Alias { name, value } => {
                ["alias".to_string(), name.clone(), value.clone(), "shells".to_string()]
            }
            ProfileEntry::Path { folder, end, reach } => [
                "PATH".to_string(),
                tilde(&folder.to_string_lossy(), home),
                if *end { "at the end" } else { "at the front" }.to_string(),
                who(*reach).to_string(),
            ],
        });
    }
    table.write(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> ProfileView {
        ProfileView {
            name: "work".into(),
            note: "Client project".into(),
            entries: vec![
                ProfileEntry::Variable {
                    name: "JAVA_HOME".into(),
                    value: Some("/home/u/jdk".into()),
                    secret: false,
                    reach: Reach::Everywhere,
                },
                ProfileEntry::Variable {
                    name: "API_TOKEN".into(),
                    value: None,
                    secret: true,
                    reach: Reach::Shells,
                },
                ProfileEntry::Path {
                    folder: "/home/u/work/bin".into(),
                    end: true,
                    reach: Reach::Everywhere,
                },
            ],
        }
    }

    fn text(write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) -> String {
        let mut out = Vec::new();
        write(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_profile_is_shown_with_its_secrets_hidden_and_the_active_one_marked() {
        let one = text(|out| render_one(&work(), true, Path::new("/home/u"), out));
        assert!(one.starts_with("work (active): Client project\n"), "{one}");
        assert!(one.contains("API_TOKEN   (in the keyring)  shells\n"), "{one}");
        assert!(one.contains("PATH      ~/work/bin"), "{one}");

        let profiles = Profiles {
            schema: 1,
            active: Some("work".into()),
            profiles: vec![work()],
            own_files: Vec::new(),
        };
        let list = text(|out| render(&profiles, out));
        assert!(
            list.contains("work  yes     2          0        1     Client project"),
            "{list}"
        );
    }
}
