//! The startup files of each shell and of the graphical session on Linux, in the order each reads them (D62).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use housekeeper_core::{
    Cmd, FileType, Host, Keyring, OwnFiles, Reader, SourceError, StartupFile, StartupFiles, Syntax,
};

/// The shadow suite's `login` when `/etc/login.defs` names no `ENV_PATH`.
const LOGIN_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// How long the user's service manager has to say what it gives apps.
const SHOW_ENVIRONMENT_TIMEOUT: Duration = Duration::from_secs(10);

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

/// The `PATH` `login` gives a shell before any startup file: `ENV_PATH` in `/etc/login.defs`
/// (`ENV_PATH PATH=/usr/local/bin:/usr/bin:/bin`), else its own.
pub(crate) fn login_path(host: &Host) -> Vec<PathBuf> {
    let defs = host.read_optional("/etc/login.defs").ok().flatten().unwrap_or_default();
    let configured = defs.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("ENV_PATH")).then(|| words.next()).flatten()
    });
    configured
        .map(|value| value.strip_prefix("PATH=").unwrap_or(value))
        .unwrap_or(LOGIN_PATH)
        .split(':')
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// What the user's systemd service manager gives the apps it starts, which the menu's apps are
/// (`systemctl --user show-environment`); `None` without a user session to ask (no `XDG_RUNTIME_DIR`, as in a
/// container) or without `systemctl`.
pub(crate) fn menu_environment(host: &Host) -> Option<Result<Vec<(String, String)>, SourceError>> {
    if host.var("XDG_RUNTIME_DIR").is_none() || !host.has_program("systemctl") {
        return None;
    }
    let cmd = Cmd::new("systemctl")
        .args(["--user", "show-environment"])
        .timeout(SHOW_ENVIRONMENT_TIMEOUT);
    Some(host.run_ok(&cmd).map(|out| {
        out.lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_string(), unescape(value)))
            .collect()
    }))
}

/// A value as systemd prints it: as it is, or in `$'…'` with C escapes when it holds spaces or special characters.
fn unescape(value: &str) -> String {
    let Some(inner) = value.strip_prefix("$'").and_then(|rest| rest.strip_suffix('\'')) else {
        return value.to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('x') => {
                let hex: String = chars.clone().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(byte) => {
                        out.push(char::from(byte));
                        chars.nth(1);
                    }
                    Err(_) => out.push_str("\\x"),
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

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
        let user = zsh_folder(host);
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

/// zsh's own files' folder: `$ZDOTDIR`, else the home folder.
fn zsh_folder(host: &Host) -> PathBuf {
    host.var("ZDOTDIR")
        .filter(|dir| dir.starts_with('/'))
        .map_or_else(|| host.home().to_path_buf(), PathBuf::from)
}

/// Housekeeper's own environment files (D63): `env.sh` in its folder of `$XDG_CONFIG_HOME`, loaded by `~/.bashrc`
/// and zsh's `.zshrc` when those shells are installed; `conf.d/housekeeper.fish` when fish is; and
/// `environment.d/60-housekeeper.conf` when systemd's user manager reads it for the apps started from the menu.
pub(crate) fn own_files(host: &Host) -> OwnFiles {
    let config = host.dir_from_var("XDG_CONFIG_HOME", ".config");
    let mut loaders = Vec::new();
    if host.has_program("bash") {
        loaders.push(host.home().join(".bashrc"));
    }
    if host.has_program("zsh") {
        loaders.push(zsh_folder(host).join(".zshrc"));
    }
    OwnFiles {
        shells: config.join("housekeeper").join("env.sh"),
        fish: host
            .has_program("fish")
            .then(|| config.join("fish").join("conf.d").join("housekeeper.fish")),
        menu: host
            .has_program("systemctl")
            .then(|| config.join("environment.d").join("60-housekeeper.conf")),
        loaders,
    }
}

/// The Secret Service keyring (GNOME Keyring, KWallet, KeePassXC…) through libsecret's `secret-tool`, each value
/// filed under the attributes `application housekeeper` and `variable <name>` (D65).
pub(crate) struct SecretTool;

impl Keyring for SecretTool {
    fn missing(&self, host: &Host) -> Option<String> {
        (!host.has_program("secret-tool")).then(|| {
            "secret-tool, libsecret's command for the keyring, is not installed (Debian and Ubuntu have it in \
             libsecret-tools)"
                .to_string()
        })
    }

    fn store(&self, name: &str) -> Vec<String> {
        vec![
            "secret-tool".into(),
            "store".into(),
            format!("--label={name}, an environment variable set with Housekeeper"),
            "application".into(),
            "housekeeper".into(),
            "variable".into(),
            name.into(),
        ]
    }

    fn lookup(&self, name: &str) -> Vec<String> {
        ["secret-tool", "lookup", "application", "housekeeper", "variable", name]
            .map(str::to_string)
            .into()
    }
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

    #[test]
    fn a_login_starts_from_env_path_in_login_defs_or_logins_own() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new());
        assert_eq!(
            login_path(&host),
            ["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from)
        );
        fixture.file(
            "/etc/login.defs",
            "# ENV_PATH PATH=/commented\nENV_SUPATH\tPATH=/usr/sbin:/usr/bin\nENV_PATH\tPATH=/usr/local/bin:/usr/bin:/usr/games\n",
        );
        assert_eq!(
            login_path(&host),
            ["/usr/local/bin", "/usr/bin", "/usr/games"].map(PathBuf::from)
        );
    }

    #[test]
    fn menu_apps_get_what_the_users_service_manager_says_unescaped() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new().respond(
            "systemctl --user show-environment",
            "PATH=/usr/local/bin:/usr/bin\nDEBUGINFOD_URLS=$'https://debuginfod.ubuntu.com '\nQT_IM_MODULES=$'wayland;ibus'\nODD=$'a\\x41\\\\b'\n",
        );
        let host = fixture.host_with_vars(runner, &[("XDG_RUNTIME_DIR", "/run/user/1000")]);
        let vars = menu_environment(&host).unwrap().unwrap();
        assert_eq!(
            vars,
            [
                ("PATH", "/usr/local/bin:/usr/bin"),
                ("DEBUGINFOD_URLS", "https://debuginfod.ubuntu.com "),
                ("QT_IM_MODULES", "wayland;ibus"),
                ("ODD", "aA\\b"),
            ]
            .map(|(name, value)| (name.to_string(), value.to_string()))
        );
        let no_session = fixture.host(FakeRunner::new().program("systemctl"));
        assert!(
            menu_environment(&no_session).is_none(),
            "no user session to ask, as in a container"
        );
    }
}
