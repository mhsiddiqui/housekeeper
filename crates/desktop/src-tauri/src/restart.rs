//! Starting the app again after it installed a new version of itself (decision D80).
//!
//! The window is single (`instance`): a process started while another shows the window hands over and ends. So the new
//! process is started first, with the old one's process ID in its environment, waits until that one is gone, and only
//! then claims the window. The old one ends right after starting it.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Set for the process that takes over: the process ID of the one that started it.
const FROM: &str = "HOUSEKEEPER_RESTARTED_FROM";

/// How long a new process waits for the old one to end before it carries on anyway.
const WAIT: Duration = Duration::from_secs(20);

/// What the AppImage runtime and its launcher set for the old mount; the new AppImage sets them again.
const APPIMAGE_VARS: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];

/// The program that starts the new version. `exe` is this process's own file, which a package install replaced: Linux
/// then shows it with " (deleted)" after it, and the new file is at the same path. An AppImage is started from its
/// own file, which an update replaced with a file of another name: `installed_as`, where the update put it, else the
/// file it started as (`appimage`).
pub fn program(exe: &Path, appimage: Option<&Path>, installed_as: Option<&Path>) -> PathBuf {
    if let Some(appimage) = appimage {
        return installed_as.unwrap_or(appimage).to_path_buf();
    }
    let shown = exe.to_string_lossy();
    PathBuf::from(shown.strip_suffix(" (deleted)").unwrap_or(&shown).to_string())
}

/// Starts `program` on its own, to take over once this process has ended.
pub fn relaunch(program: &Path) -> std::io::Result<()> {
    let mut command = Command::new(program);
    command
        .env(FROM, std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    for var in APPIMAGE_VARS {
        command.env_remove(var);
    }
    command.spawn().map(|_| ())
}

/// For a process started by [`relaunch`]: waits until the one that started it has ended.
pub fn wait_for_previous() {
    let Some(pid) = std::env::var(FROM).ok().and_then(|value| value.parse::<u32>().ok()) else {
        return;
    };
    let until = Instant::now() + WAIT;
    while Instant::now() < until && fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| running(&stat)) {
        sleep(Duration::from_millis(100));
    }
}

/// Whether a process whose `/proc/<pid>/stat` says `stat` still runs: one that ended and is not yet collected by its
/// parent (state `Z`) does not.
fn running(stat: &str) -> bool {
    let state = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.trim_start().chars().next());
    state != Some('Z')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_install_over_the_running_file_starts_the_file_at_the_same_path() {
        let exe = Path::new("/usr/bin/housekeeper-desktop (deleted)");
        assert_eq!(program(exe, None, None), Path::new("/usr/bin/housekeeper-desktop"));
        assert_eq!(
            program(Path::new("/opt/hk/housekeeper-desktop"), None, None),
            Path::new("/opt/hk/housekeeper-desktop")
        );
    }

    #[test]
    fn an_appimage_starts_the_file_the_update_put_in_its_place() {
        let exe = Path::new("/tmp/.mount_housexyz/usr/bin/housekeeper-desktop");
        let old = Path::new("/home/u/Applications/housekeeper-0.9.2-x86_64.AppImage");
        let new = Path::new("/home/u/Applications/housekeeper-0.9.3-x86_64.AppImage");
        assert_eq!(program(exe, Some(old), Some(new)), new);
        assert_eq!(program(exe, Some(old), None), old);
    }

    #[test]
    fn a_process_that_ended_but_is_not_collected_yet_is_not_running() {
        assert!(running("1234 (housekeeper-de) S 1 1234 1234 0 -1 4194560"));
        assert!(!running("1234 (housekeeper-de) Z 1 1234 1234 0 -1 4194560"));
        assert!(running("1234 (a) b) R 1"), "a name may hold a bracket");
        assert!(!running("1234 (a) b) Z 1"));
    }
}
