//! Installer files the app was asked to open: the paths in its command line, as the desktop's "Open with" passes them
//! (`Exec=housekeeper-desktop %F`), whether this process started or a running one was started again.

use std::path::{Path, PathBuf};

/// The files named by `args` (the program's name already left out): absolute paths, relative ones taken from `cwd`, and
/// `file://` addresses as some launchers pass them. Options, and addresses of other kinds, are not files and are skipped.
pub fn files_from(args: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .filter_map(|arg| {
            if arg.starts_with('-') {
                return None;
            }
            let path = match tauri::Url::parse(&arg) {
                Ok(url) if url.scheme() == "file" => url.to_file_path().ok()?,
                Ok(_) => return None,
                Err(_) => PathBuf::from(arg),
            };
            Some(if path.is_absolute() { path } else { cwd.join(path) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(args: &[&str]) -> Vec<PathBuf> {
        files_from(
            args.iter().map(|arg| (*arg).to_string()),
            Path::new("/home/me/Downloads"),
        )
    }

    #[test]
    fn an_absolute_path_is_kept_and_a_relative_one_is_taken_from_where_the_launch_happened() {
        assert_eq!(
            files(&["/tmp/a.deb", "b.deb", "../c.rpm"]),
            [
                PathBuf::from("/tmp/a.deb"),
                PathBuf::from("/home/me/Downloads/b.deb"),
                PathBuf::from("/home/me/Downloads/../c.rpm")
            ]
        );
    }

    #[test]
    fn a_file_address_is_decoded_to_its_path() {
        assert_eq!(
            files(&["file:///home/me/My%20Apps/tool%2B1.deb"]),
            [PathBuf::from("/home/me/My Apps/tool+1.deb")]
        );
    }

    #[test]
    fn options_and_other_addresses_are_not_files() {
        assert!(
            files(&[
                "--gapplication-service",
                "-psn_0_1",
                "https://example.org/a.deb",
                "sftp://host/a.deb"
            ])
            .is_empty()
        );
    }
}
