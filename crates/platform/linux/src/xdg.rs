//! The freedesktop.org base directories that desktop entries and AppStream metainfo live under, and the user's own
//! folders (`xdg-user-dirs`).

use std::path::PathBuf;

use housekeeper_core::Host;

/// `$XDG_DATA_DIRS` when it is not set.
const DEFAULT_DATA_DIRS: &str = "/usr/local/share/:/usr/share/";

/// `$XDG_DATA_HOME`, then each `$XDG_DATA_DIRS` entry, most important first, without repeats.
pub(crate) fn data_dirs(host: &Host) -> Vec<PathBuf> {
    let data_dirs = host.var("XDG_DATA_DIRS").unwrap_or(DEFAULT_DATA_DIRS);
    let mut dirs: Vec<PathBuf> = vec![host.data_home()];
    for dir in data_dirs
        .split(':')
        .filter(|dir| dir.starts_with('/'))
        .map(PathBuf::from)
    {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// The download folder `xdg-user-dirs` names (`XDG_DOWNLOAD_DIR` in `$XDG_CONFIG_HOME/user-dirs.dirs`, a path under
/// `$HOME` or an absolute one), or `~/Downloads` when nothing names one and it exists. `None` when the entry is `$HOME`
/// itself, which the specification uses to turn the folder off.
pub(crate) fn download_dir(host: &Host) -> Option<PathBuf> {
    let file = host.dir_from_var("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs");
    let named = host.read_optional(&file).ok().flatten().and_then(|text| {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=")?;
            let value = value.trim().trim_matches('"');
            match value.strip_prefix("$HOME") {
                Some("" | "/") => Some(None),
                Some(rest) => rest.strip_prefix('/').map(|rest| Some(host.home().join(rest))),
                None => value.starts_with('/').then(|| Some(PathBuf::from(value))),
            }
        })
    });
    match named {
        Some(dir) => dir,
        None => Some(host.home().join("Downloads")).filter(|dir| host.is_dir(dir)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    use super::download_dir;

    fn dirs(fixture: &Fixture, text: &str) {
        fixture.file(&format!("{HOME}/.config/user-dirs.dirs"), text);
    }

    #[test]
    fn download_folder_follows_user_dirs_and_falls_back_to_downloads() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new());
        assert_eq!(download_dir(&host), None, "no entry and no ~/Downloads");

        fixture.dir(&format!("{HOME}/Downloads"));
        assert_eq!(download_dir(&host), Some(PathBuf::from(format!("{HOME}/Downloads"))));

        dirs(
            &fixture,
            "# written by xdg-user-dirs-update\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n",
        );
        assert_eq!(
            download_dir(&host),
            Some(PathBuf::from(format!("{HOME}/Téléchargements")))
        );

        dirs(&fixture, "XDG_DOWNLOAD_DIR=\"/data/downloads\"\n");
        assert_eq!(download_dir(&host), Some(PathBuf::from("/data/downloads")));

        dirs(&fixture, "XDG_DOWNLOAD_DIR=\"$HOME/\"\n");
        assert_eq!(download_dir(&host), None, "$HOME turns the folder off");
    }
}
