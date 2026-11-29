//! "What is this file?": a file someone wants to install, as the platform recognises it, whether it is made for this
//! system (decision D45), and how it would be installed (D46).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::host::FileType;
use crate::install::{self, InstallFile, InstallPlan};
use crate::inventory::{Housekeeper, Selection, SourceStatus};
use crate::model::{Availability, SourceId, SourceInfo};
use crate::source::{Source, SourceError};

/// A kind of file that installs software, as the platform names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatInfo {
    /// Stable key, `deb`.
    pub id: String,
    /// For people, `Debian package`.
    pub title: String,
}

/// What the platform recognised in a file, before Housekeeper checks it against this system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recognised {
    pub format: FormatInfo,
    /// How the format was told, for people: "an `ar` archive whose first member is `debian-binary`".
    pub evidence: String,
    /// The source that lists what the file installs, on this system. `None` for another system's own package format.
    pub source: Option<SourceId>,
    /// The groups of systems (`SystemInfo::family`) whose own package format this is, when it is not this system's
    /// (`debian` for a `.deb` on Fedora). Empty otherwise.
    pub made_for: Vec<String>,
    /// What is inside, as far as it can be read here.
    pub package: Option<FilePackage>,
    /// Problems reading what is inside; the format is still known.
    pub warnings: Vec<String>,
}

/// The software inside an installer file, as far as the file or its format's own tool says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePackage {
    pub name: Option<String>,
    pub version: Option<String>,
    /// A display name, when the file has one besides its package name (a `.flatpakref`'s `Title`).
    pub title: Option<String>,
    /// The processor it is built for, named like `SystemInfo::arch` (`x86_64`); `None` when it runs on any or the
    /// file does not say.
    pub arch: Option<String>,
    /// Where it would be downloaded from, for a file that only points there (a `.flatpakref`'s repository).
    pub origin: Option<String>,
}

/// An installer file in the user's download folder, as far as its name and first bytes tell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Downloaded {
    /// Logical, absolute.
    pub path: PathBuf,
    pub name: String,
    pub format: FormatInfo,
    pub size_bytes: u64,
    /// When it was last changed, in seconds since the Unix epoch.
    pub modified: Option<i64>,
}

/// Whether the file is made for this system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Fit {
    /// Made for this system and processor, and what installs it is here.
    Fits,
    /// Another system's own package format: a `.deb` on Fedora.
    OtherSystem { families: Vec<String> },
    /// What installs the format is not on this system: a `.snap` without snapd.
    SourceMissing { reason: String },
    /// Built for another processor.
    OtherArch { arch: String },
}

/// A file someone wants to install: what it is, what would list it once installed, and whether it fits here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspection {
    pub path: PathBuf,
    /// The file's SHA-256 checksum, lowercase hexadecimal: to compare with the one its publisher gives, and what the
    /// root helper checks its copy against before installing it (D47).
    pub sha256: String,
    pub format: FormatInfo,
    pub evidence: String,
    /// The source that would list it once installed; `None` for another system's own package format.
    pub source: Option<SourceInfo>,
    pub package: Option<FilePackage>,
    pub fit: Fit,
    /// How it would be installed, when it fits and its source can say (D46).
    pub install: Option<InstallPlan>,
    pub warnings: Vec<String>,
}

impl Inspection {
    /// The name of the package inside, or else the file's name.
    pub fn package_name(&self) -> String {
        self.package
            .as_ref()
            .and_then(|package| package.name.clone())
            .unwrap_or_else(|| {
                self.path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
    }

    /// What it installs, for people: the package's title when the file has one, otherwise [`Self::package_name`].
    pub fn display_name(&self) -> String {
        self.package
            .as_ref()
            .and_then(|package| package.title.clone())
            .unwrap_or_else(|| self.package_name())
    }

    /// Why the file is not installed as inspected: it does not fit this system, or its install plan is missing,
    /// blocked or empty. `None` when its plan can be carried out.
    pub fn refusal(&self) -> Option<String> {
        match (&self.fit, &self.install) {
            (Fit::OtherSystem { families }, _) => {
                Some(format!("it is a package for {} systems", families.join(" and ")))
            }
            (Fit::SourceMissing { reason }, _) => Some(format!("what installs it is not here: {reason}")),
            (Fit::OtherArch { arch }, _) => Some(format!("it is built for {arch}")),
            (Fit::Fits, None) => Some(format!(
                "Housekeeper has no install plan for {} files yet",
                self.format.title
            )),
            (Fit::Fits, Some(plan)) if !plan.blockers.is_empty() => {
                Some(format!("the plan is blocked: {}", plan.blockers.join("; ")))
            }
            (Fit::Fits, Some(plan)) if plan.steps.is_empty() => Some("nothing says how it is installed".into()),
            (Fit::Fits, Some(_)) => None,
        }
    }
}

/// Why a file could not be inspected.
#[derive(Debug, thiserror::Error)]
pub enum InspectError {
    #[error("no file at {}", .0.display())]
    Missing(PathBuf),
    #[error("{} is not a file", .0.display())]
    NotAFile(PathBuf),
    #[error(transparent)]
    Read(#[from] SourceError),
}

impl Housekeeper {
    /// The installer files directly in the user's download folder (`Platform::download_dir`), newest first: the files
    /// the platform recognises by name and first bytes. Nothing is checked against this system and no checksum is
    /// read; [`inspect`](Self::inspect) does that for the one the user picks. Entries that cannot be read are left out.
    pub fn downloaded_installers(&self) -> Vec<Downloaded> {
        let Some(dir) = self.platform.download_dir(&self.host) else {
            return Vec::new();
        };
        let mut found: Vec<Downloaded> = self
            .host
            .read_dir(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| matches!(entry.file_type, Some(FileType::File { .. })))
            .filter_map(|entry| {
                let recognised = self.platform.recognise_file(&self.host, &entry.path).ok()??;
                let meta = self.host.metadata(&entry.path)?;
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .and_then(|since| i64::try_from(since.as_secs()).ok());
                Some(Downloaded {
                    path: entry.path,
                    name: entry.name,
                    format: recognised.format,
                    size_bytes: meta.len(),
                    modified,
                })
            })
            .collect();
        found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        found
    }

    /// What the file at `path` (logical, absolute) is, and whether it is made for this system: its own package
    /// format, the source that installs it being here, and the processor it is built for, in that order. A file that
    /// fits gets its install plan from its source, simulated where the package manager can without root (D46).
    /// `Ok(None)` when the platform knows no installer format the file has. Nothing is installed or run from the file;
    /// it is read whole once, for its checksum.
    pub fn inspect(&self, path: &Path) -> Result<Option<Inspection>, InspectError> {
        match self.host.file_type(path) {
            None => return Err(InspectError::Missing(path.to_path_buf())),
            Some(FileType::File { .. }) => {}
            Some(_) => return Err(InspectError::NotAFile(path.to_path_buf())),
        }
        let Some(recognised) = self.platform.recognise_file(&self.host, path)? else {
            return Ok(None);
        };
        let sha256 = self.host.sha256(path)?;
        let source = recognised
            .source
            .as_ref()
            .and_then(|id| self.platform.sources().iter().find(|source| source.info().id == *id));
        let fit = if !recognised.made_for.is_empty() {
            Fit::OtherSystem {
                families: recognised.made_for,
            }
        } else if let Some(Availability::Unavailable { reason }) = source.map(|source| source.probe(&self.host)) {
            Fit::SourceMissing { reason }
        } else {
            match recognised.package.as_ref().and_then(|package| package.arch.as_ref()) {
                Some(arch) if *arch != self.system().arch => Fit::OtherArch { arch: arch.clone() },
                _ => Fit::Fits,
            }
        };
        let mut warnings = recognised.warnings;
        let install = match (&fit, source) {
            (Fit::Fits, Some(source)) => {
                let file = InstallFile {
                    path,
                    format: &recognised.format.id,
                    package: recognised.package.as_ref(),
                };
                self.plan_install(source.as_ref(), &file, &mut warnings)
                    .unwrap_or_else(|error| {
                        warnings.push(format!("could not plan installing it: {error}"));
                        None
                    })
            }
            _ => None,
        };
        Ok(Some(Inspection {
            path: path.to_path_buf(),
            sha256,
            format: recognised.format,
            evidence: recognised.evidence,
            source: source.map(|source| source.info()),
            package: recognised.package,
            fit,
            install,
            warnings,
        }))
    }

    /// The source's plan for `file`, checked against what the source has installed now; `None` when the source does
    /// not install files. A plan with nothing to do (a format the source refuses) is not checked.
    fn plan_install(
        &self,
        source: &dyn Source,
        file: &InstallFile<'_>,
        warnings: &mut Vec<String>,
    ) -> Result<Option<InstallPlan>, SourceError> {
        let Some(installer) = source.file_installer() else {
            return Ok(None);
        };
        let plan = installer.plan(&self.host, file)?;
        if plan.steps.is_empty() {
            return Ok(Some(plan));
        }
        let info = source.info();
        let only = [info.id.to_string()];
        let scan = self.read(&Selection::Only(&only), false, |_, _| {});
        for report in &scan.sources {
            if let SourceStatus::Failed { error } = &report.status {
                warnings.push(format!("could not read {}: {error}", report.info.label));
            }
        }
        Ok(Some(install::check(
            installer,
            plan,
            &self.host,
            file,
            &scan.packages,
            warnings,
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::stub::{Stub, housekeeper};
    use crate::testing::{FakeRunner, Fixture, HOME};

    fn set_modified(fixture: &Fixture, path: &str, secs: u64) {
        let host = fixture.host(FakeRunner::new());
        std::fs::File::options()
            .write(true)
            .open(host.real_path(path))
            .unwrap()
            .set_modified(super::UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn lists_only_installer_files_in_downloads_newest_first() {
        let fixture = Fixture::new();
        let older = format!("{HOME}/Downloads/older.pkg");
        let newer = format!("{HOME}/Downloads/newer.pkg");
        fixture.file(&older, "old");
        fixture.file(&newer, "newer one");
        fixture.file(&format!("{HOME}/Downloads/notes.txt"), "not an installer");
        fixture.dir(&format!("{HOME}/Downloads/folder.pkg"));
        fixture.file(
            &format!("{HOME}/Downloads/deeper/inside.pkg"),
            "only the folder itself is looked at",
        );
        set_modified(&fixture, &older, 1_000);
        set_modified(&fixture, &newer, 2_000);
        let hk = housekeeper(
            &fixture,
            "",
            vec![Stub {
                id: "stub",
                ..Stub::default()
            }],
        );

        let found = hk.downloaded_installers();
        let names: Vec<_> = found.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["newer.pkg", "older.pkg"]);
        assert_eq!(found[0].format.title, "Stub package");
        assert_eq!(found[0].size_bytes, 9);
        assert_eq!(found[0].modified, Some(2_000));
    }

    #[test]
    fn no_download_folder_lists_nothing() {
        let fixture = Fixture::new();
        let hk = housekeeper(
            &fixture,
            "",
            vec![Stub {
                id: "stub",
                ..Stub::default()
            }],
        );
        assert!(hk.downloaded_installers().is_empty());
    }
}
