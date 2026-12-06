//! The startup files of each shell and of the graphical session on Linux, in the order each reads them (D62).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use housekeeper_core::{FileType, Host, Reader, StartupFile, StartupFiles, Syntax};

/// pam_env reads it at every login, graphical or not.
const PAM_ENVIRONMENT: &str = "/etc/environment";

/// systemd's `environment.d` folders after the user's, highest priority first (`environment.d(5)`).
const ENVIRONMENT_D: &[&str] = &[
    "/etc/environment.d",
    "/run/environment.d",
    "/usr/local/lib/environment.d",
    "/usr/lib/environment.d",
];

/// fish's `conf.d` folders after the user's, highest priority first.
const FISH_CONF_D: &[&str] = &[
    "/etc/fish/conf.d",
    "/usr/local/share/fish/vendor_conf.d",
    "/usr/share/fish/vendor_conf.d",
];

/// bash, zsh and fish when installed, a login `sh`, and the apps started from the menu.
pub(crate) fn startup_files(host: &Host) -> Vec<StartupFiles> {
    let home = host.home();
    let sh = |path: &Path| StartupFile {
        path: path.to_path_buf(),
        syntax: Syntax::Sh,
    };
    let pam = StartupFile {
        path: PathBuf::from(PAM_ENVIRONMENT),
        syntax: Syntax::Assignments,
    };
    // `/etc/profile` loads these with a loop over the folder, which only running it would follow.
    let profile: Vec<StartupFile> = std::iter::once(Path::new("/etc/profile").to_path_buf())
        .chain(files_in(host, Path::new("/etc/profile.d"), ".sh"))
        .map(|path| sh(&path))
        .collect();
    let mut readers = Vec::new();
    if host.has_program("bash") {
        let login = [".bash_profile", ".bash_login", ".profile"]
            .iter()
            .map(|name| home.join(name))
            .find(|path| host.exists(path));
        readers.push(StartupFiles {
            reader: Reader::BashLogin,
            files: [pam.clone()]
                .into_iter()
                .chain(profile.iter().cloned())
                .chain(login.as_deref().map(sh))
                .collect(),
        });
        // Debian builds bash to read `/etc/bash.bashrc`; Fedora's `~/.bashrc` loads `/etc/bashrc` itself.
        let system = ["/etc/bash.bashrc", "/etc/bashrc"]
            .iter()
            .map(PathBuf::from)
            .find(|path| host.exists(path));
        readers.push(StartupFiles {
            reader: Reader::BashInteractive,
            files: system
                .into_iter()
                .chain(std::iter::once(home.join(".bashrc")))
                .map(|path| sh(&path))
                .collect(),
        });
    }
    if host.has_program("zsh") {
        let user = host
            .var("ZDOTDIR")
            .filter(|dir| dir.starts_with('/'))
            .map_or_else(|| home.to_path_buf(), PathBuf::from);
        // Debian keeps zsh's own files in `/etc/zsh`, other distributions in `/etc`.
        let pair = |name: &str| {
            let system = Path::new("/etc/zsh").join(name);
            let system = if host.exists(&system) {
                system
            } else {
                Path::new("/etc").join(name)
            };
            [sh(&system), sh(&user.join(format!(".{name}")))]
        };
        readers.push(StartupFiles {
            reader: Reader::ZshLogin,
            files: [pam.clone()]
                .into_iter()
                .chain(["zshenv", "zprofile", "zshrc", "zlogin"].into_iter().flat_map(pair))
                .collect(),
        });
        readers.push(StartupFiles {
            reader: Reader::ZshInteractive,
            files: ["zshenv", "zshrc"].into_iter().flat_map(pair).collect(),
        });
    }
    readers.push(StartupFiles {
        reader: Reader::ShLogin,
        files: [pam.clone()]
            .into_iter()
            .chain(profile)
            .chain(std::iter::once(sh(&home.join(".profile"))))
            .collect(),
    });
    if host.has_program("fish") {
        let config = host.dir_from_var("XDG_CONFIG_HOME", ".config").join("fish");
        let folders: Vec<PathBuf> = std::iter::once(config.join("conf.d"))
            .chain(FISH_CONF_D.iter().map(PathBuf::from))
            .collect();
        let fish = |path: PathBuf| StartupFile {
            path,
            syntax: Syntax::Fish,
        };
        readers.push(StartupFiles {
            reader: Reader::Fish,
            files: [pam.clone()]
                .into_iter()
                .chain(merged(host, &folders, ".fish").into_iter().map(fish))
                .chain([PathBuf::from("/etc/fish/config.fish"), config.join("config.fish")].map(fish))
                .collect(),
        });
    }
    let folders: Vec<PathBuf> = std::iter::once(host.dir_from_var("XDG_CONFIG_HOME", ".config").join("environment.d"))
        .chain(ENVIRONMENT_D.iter().map(PathBuf::from))
        .collect();
    readers.push(StartupFiles {
        reader: Reader::Menu,
        files: std::iter::once(pam)
            .chain(merged(host, &folders, ".conf").into_iter().map(|path| StartupFile {
                path,
                syntax: Syntax::ExpandedAssignments,
            }))
            .collect(),
    });
    readers
}

/// The files named `*<suffix>` in `dir`, by name.
fn files_in(host: &Host, dir: &Path, suffix: &str) -> Vec<PathBuf> {
    host.read_dir(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.name.ends_with(suffix) && matches!(entry.file_type, Some(FileType::File { .. })))
        .map(|entry| entry.path)
        .collect()
}

/// The files named `*<suffix>` in `folders`, highest priority first: a name in an earlier folder hides the same name
/// in later ones, and all are read in the order of their names.
fn merged(host: &Host, folders: &[PathBuf], suffix: &str) -> Vec<PathBuf> {
    let mut by_name: BTreeMap<String, PathBuf> = BTreeMap::new();
    for folder in folders {
        for path in files_in(host, folder, suffix) {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
            if let Some(name) = name {
                by_name.entry(name).or_insert(path);
            }
        }
    }
    by_name.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    fn listed(readers: &[StartupFiles], reader: Reader) -> Vec<String> {
        readers
            .iter()
            .find(|files| files.reader == reader)
            .map(|files| files.files.iter().map(|file| file.path.display().to_string()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn each_shell_reads_its_own_files_in_order() {
        let fixture = Fixture::new();
        fixture
            .file("/etc/environment", "")
            .file("/etc/profile", "")
            .file("/etc/profile.d/b.sh", "")
            .file("/etc/profile.d/a.sh", "")
            .file("/etc/profile.d/a.csh", "")
            .file("/etc/bash.bashrc", "")
            .file("/etc/zsh/zshenv", "")
            .file(&format!("{HOME}/.bash_login"), "")
            .file(&format!("{HOME}/.profile"), "")
            .file("/usr/share/fish/vendor_conf.d/tool.fish", "")
            .file("/etc/fish/conf.d/tool.fish", "")
            .file(&format!("{HOME}/.config/fish/conf.d/mine.fish"), "");
        let runner = FakeRunner::new().program("bash").program("zsh").program("fish");
        let readers = startup_files(&fixture.host_with_vars(runner, &[("ZDOTDIR", "/home/user/.zsh")]));
        assert_eq!(
            listed(&readers, Reader::BashLogin),
            [
                "/etc/environment",
                "/etc/profile",
                "/etc/profile.d/a.sh",
                "/etc/profile.d/b.sh",
                "/home/user/.bash_login"
            ],
            "the first of ~/.bash_profile, ~/.bash_login and ~/.profile"
        );
        assert_eq!(
            listed(&readers, Reader::BashInteractive),
            ["/etc/bash.bashrc", "/home/user/.bashrc"]
        );
        assert_eq!(
            listed(&readers, Reader::ZshInteractive),
            [
                "/etc/zsh/zshenv",
                "/home/user/.zsh/.zshenv",
                "/etc/zshrc",
                "/home/user/.zsh/.zshrc"
            ]
        );
        assert_eq!(
            listed(&readers, Reader::Fish),
            [
                "/etc/environment",
                "/home/user/.config/fish/conf.d/mine.fish",
                "/etc/fish/conf.d/tool.fish",
                "/etc/fish/config.fish",
                "/home/user/.config/fish/config.fish"
            ],
            "/etc/fish/conf.d/tool.fish hides the vendor's file of the same name"
        );
    }

    #[test]
    fn menu_apps_read_environment_d_by_name_with_the_users_first() {
        let fixture = Fixture::new();
        fixture
            .file("/usr/lib/environment.d/99-environment.conf", "")
            .file("/usr/lib/environment.d/10-java.conf", "")
            .file("/etc/environment.d/90-qt.conf", "")
            .file(&format!("{HOME}/.config/environment.d/10-java.conf"), "")
            .file(&format!("{HOME}/.config/environment.d/notes.txt"), "");
        let readers = startup_files(&fixture.host(FakeRunner::new()));
        assert_eq!(
            listed(&readers, Reader::Menu),
            [
                "/etc/environment",
                "/home/user/.config/environment.d/10-java.conf",
                "/etc/environment.d/90-qt.conf",
                "/usr/lib/environment.d/99-environment.conf"
            ]
        );
        assert!(
            readers.iter().all(|files| files.reader.shell() != Some("zsh")),
            "zsh is not installed"
        );
    }
}
