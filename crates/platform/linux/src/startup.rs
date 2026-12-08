//! What starts at login on Linux (decision D71): desktop entries in the XDG autostart folders and the user's systemd
//! manager's enabled units, read from their files. A program is never run to ask.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use housekeeper_core::{FileType, Host, Origin, RawStartup, StartupKind};

use crate::keyfile::{self, Group};

/// `$XDG_CONFIG_DIRS` when it is not set.
const DEFAULT_CONFIG_DIRS: &str = "/etc/xdg";

/// The folders the session and the user's service manager read, most important first.
const UNIT_DIRS: [&str; 2] = ["/etc/systemd/user", "/usr/lib/systemd/user"];

/// Everything that starts at login.
pub(crate) fn entries(host: &Host) -> Vec<RawStartup> {
    let mut found = autostart(host);
    found.extend(units(host));
    found
}

/// The desktops the session runs, lowercase (`XDG_CURRENT_DESKTOP` is a `:`-separated list).
pub(crate) fn desktops(host: &Host) -> Vec<String> {
    host.var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The autostart folders: the user's, then each of `$XDG_CONFIG_DIRS`.
fn autostart_dirs(host: &Host) -> Vec<(PathBuf, Origin)> {
    let config_dirs = host
        .var("XDG_CONFIG_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or(DEFAULT_CONFIG_DIRS);
    let mut dirs = vec![(
        host.dir_from_var("XDG_CONFIG_HOME", ".config").join("autostart"),
        Origin::User,
    )];
    for dir in config_dirs.split(':').filter(|dir| dir.starts_with('/')) {
        let dir = Path::new(dir).join("autostart");
        if dirs.iter().all(|(known, _)| *known != dir) {
            dirs.push((dir, Origin::System));
        }
    }
    dirs
}

/// The desktop entries of the autostart folders. An entry of the same file name in a more important folder replaces
/// the others, so the user's `Hidden=true` copy turns a system entry off.
fn autostart(host: &Host) -> Vec<RawStartup> {
    let desktops = desktops(host);
    let mut seen: HashSet<String> = HashSet::new();
    let mut found = Vec::new();
    for (dir, from) in autostart_dirs(host) {
        let Ok(files) = host.read_dir(&dir) else {
            continue;
        };
        for file in files {
            if !file.name.ends_with(".desktop")
                || file.file_type == Some(FileType::Dir)
                || !seen.insert(file.name.clone())
            {
                continue;
            }
            let Ok(text) = host.read_to_string(&file.path) else {
                continue;
            };
            let groups = keyfile::parse(&text);
            let Some(entry) = keyfile::group(&groups, "Desktop Entry") else {
                continue;
            };
            let (enabled, off_because) = match why_not(host, entry, &desktops) {
                Some(reason) => (false, Some(reason)),
                None => (true, None),
            };
            found.push(RawStartup {
                id: format!("autostart:{}", file.name),
                kind: StartupKind::Autostart,
                name: entry
                    .get("Name")
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| file.name.trim_end_matches(".desktop").to_string(), str::to_string),
                command: entry.get("Exec").map(str::to_string),
                file: file.path,
                from,
                enabled,
                off_because,
            });
        }
    }
    found
}

/// Why the session does not start the entry, as the autostart specification reads it; `None` when it does.
fn why_not(host: &Host, entry: &Group, desktops: &[String]) -> Option<String> {
    if entry.flag("Hidden") {
        return Some("it is hidden (Hidden=true)".into());
    }
    if entry.get("X-GNOME-Autostart-enabled") == Some("false") {
        return Some("it is turned off (X-GNOME-Autostart-enabled=false)".into());
    }
    let only: Vec<&str> = entry.list("OnlyShowIn");
    if !only.is_empty() && !only.iter().any(|name| desktops.contains(&name.to_lowercase())) {
        return Some(format!("it starts only in {}", only.join(", ")));
    }
    let not: Vec<&str> = entry.list("NotShowIn");
    if let Some(name) = not.iter().find(|name| desktops.contains(&name.to_lowercase())) {
        return Some(format!("it does not start in {name}"));
    }
    if let Some(program) = entry.get("TryExec").filter(|program| !program.is_empty()) {
        let present = if program.starts_with('/') {
            host.exists(program)
        } else {
            host.has_program(program)
        };
        if !present {
            return Some(format!("its program {program} is not installed"));
        }
    }
    None
}

/// The enabled units of the user's service manager: those linked from a `*.wants` or `*.requires` folder of the user's
/// own units, the administrator's and the vendor's. A unit linked to `/dev/null` is masked and starts nowhere.
fn units(host: &Host) -> Vec<RawStartup> {
    let mut dirs: Vec<(PathBuf, Origin)> = vec![(
        host.dir_from_var("XDG_CONFIG_HOME", ".config").join("systemd/user"),
        Origin::User,
    )];
    dirs.extend(UNIT_DIRS.iter().map(|dir| (PathBuf::from(dir), Origin::System)));

    let mut masked: HashSet<String> = HashSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut by_name: HashMap<String, RawStartup> = HashMap::new();
    for (dir, from) in &dirs {
        let Ok(entries) = host.read_dir(dir) else {
            continue;
        };
        for entry in &entries {
            if entry.is_symlink && host.canonical(&entry.path) == Path::new("/dev/null") {
                masked.insert(entry.name.clone());
            }
        }
        for folder in entries.iter().filter(|entry| {
            entry.file_type == Some(FileType::Dir)
                && (entry.name.ends_with(".wants") || entry.name.ends_with(".requires"))
        }) {
            let Ok(links) = host.read_dir(&folder.path) else {
                continue;
            };
            for link in links {
                if !link.is_symlink || masked.contains(&link.name) || !seen.insert(link.name.clone()) {
                    continue;
                }
                let file = host.canonical(&link.path);
                if file == Path::new("/dev/null") {
                    masked.insert(link.name.clone());
                    continue;
                }
                let Ok(text) = host.read_to_string(&file) else {
                    continue;
                };
                let groups = keyfile::parse(&text);
                let description = keyfile::group(&groups, "Unit").and_then(|unit| unit.get("Description"));
                let command = keyfile::group(&groups, "Service").and_then(|service| service.get("ExecStart"));
                by_name.insert(
                    link.name.clone(),
                    RawStartup {
                        id: format!("unit:{}", link.name),
                        kind: StartupKind::UserUnit,
                        name: description
                            .filter(|text| !text.is_empty())
                            .unwrap_or(&link.name)
                            .to_string(),
                        command: command.map(str::to_string),
                        file,
                        from: *from,
                        enabled: true,
                        off_because: None,
                    },
                );
            }
        }
    }
    let mut found: Vec<RawStartup> = by_name.into_values().collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

#[cfg(test)]
mod tests {
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    use super::*;

    fn host(fixture: &Fixture, desktop: &str) -> Host {
        fixture.host_with_vars(FakeRunner::new(), &[("XDG_CURRENT_DESKTOP", desktop)])
    }

    fn entry(extra: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName=App\nExec=app --tray\n{extra}")
    }

    #[test]
    fn the_users_entry_replaces_the_systems_of_the_same_name_and_each_says_why_it_does_not_start() {
        let fixture = Fixture::new();
        fixture
            .file("/etc/xdg/autostart/on.desktop", entry(""))
            .file("/etc/xdg/autostart/hidden-by-user.desktop", entry(""))
            .file(
                &format!("{HOME}/.config/autostart/hidden-by-user.desktop"),
                entry("Hidden=true\n"),
            )
            .file("/etc/xdg/autostart/kde-only.desktop", entry("OnlyShowIn=KDE;\n"))
            .file("/etc/xdg/autostart/not-gnome.desktop", entry("NotShowIn=GNOME;\n"))
            .file(
                "/etc/xdg/autostart/off.desktop",
                entry("X-GNOME-Autostart-enabled=false\n"),
            )
            .file("/etc/xdg/autostart/gone.desktop", entry("TryExec=missing-program\n"))
            .file(&format!("{HOME}/.config/autostart/mine.desktop"), entry(""));
        let found = entries(&host(&fixture, "ubuntu:GNOME"));

        let state: Vec<(&str, bool, Option<&str>, Origin)> = found
            .iter()
            .map(|e| (e.id.as_str(), e.enabled, e.off_because.as_deref(), e.from))
            .collect();
        let mut expected = vec![
            (
                "autostart:gone.desktop",
                false,
                Some("its program missing-program is not installed"),
                Origin::System,
            ),
            (
                "autostart:hidden-by-user.desktop",
                false,
                Some("it is hidden (Hidden=true)"),
                Origin::User,
            ),
            (
                "autostart:kde-only.desktop",
                false,
                Some("it starts only in KDE"),
                Origin::System,
            ),
            ("autostart:mine.desktop", true, None, Origin::User),
            (
                "autostart:not-gnome.desktop",
                false,
                Some("it does not start in GNOME"),
                Origin::System,
            ),
            (
                "autostart:off.desktop",
                false,
                Some("it is turned off (X-GNOME-Autostart-enabled=false)"),
                Origin::System,
            ),
            ("autostart:on.desktop", true, None, Origin::System),
        ];
        let mut state = state;
        state.sort_by_key(|row| row.0);
        expected.sort_by_key(|row| row.0);
        assert_eq!(state, expected);
        assert_eq!(
            found
                .iter()
                .find(|e| e.id == "autostart:on.desktop")
                .unwrap()
                .command
                .as_deref(),
            Some("app --tray")
        );
    }

    #[test]
    fn units_linked_from_a_wants_folder_start_and_a_masked_or_dangling_one_does_not() {
        let fixture = Fixture::new();
        fixture
            .file(
                "/usr/lib/systemd/user/pipewire.service",
                "[Unit]\nDescription=PipeWire Multimedia Service\n[Service]\nExecStart=/usr/bin/pipewire\n",
            )
            .file("/usr/lib/systemd/user/masked.service", "[Unit]\nDescription=Masked\n")
            .file(
                &format!("{HOME}/.config/systemd/user/mine.service"),
                "[Unit]\nDescription=Mine\n[Service]\nExecStart=/home/user/bin/mine\n",
            )
            .symlink(
                "/usr/lib/systemd/user/default.target.wants/pipewire.service",
                "/usr/lib/systemd/user/pipewire.service",
            )
            .symlink(
                "/usr/lib/systemd/user/default.target.wants/masked.service",
                "/usr/lib/systemd/user/masked.service",
            )
            .symlink(
                "/usr/lib/systemd/user/default.target.wants/dangling.service",
                "/usr/lib/systemd/user/nowhere.service",
            )
            .symlink(&format!("{HOME}/.config/systemd/user/masked.service"), "/dev/null")
            .symlink(
                &format!("{HOME}/.config/systemd/user/default.target.wants/mine.service"),
                &format!("{HOME}/.config/systemd/user/mine.service"),
            );
        let found = entries(&host(&fixture, "GNOME"));

        let ids: Vec<(&str, &str, Origin)> = found.iter().map(|e| (e.id.as_str(), e.name.as_str(), e.from)).collect();
        assert_eq!(
            ids,
            [
                ("unit:mine.service", "Mine", Origin::User),
                ("unit:pipewire.service", "PipeWire Multimedia Service", Origin::System),
            ]
        );
        assert_eq!(found[1].command.as_deref(), Some("/usr/bin/pipewire"));
    }
}
