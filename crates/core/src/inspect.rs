//! "What is this file?": a file someone wants to install, as the platform recognises it, whether it is made for this
//! system (decision D45), and how it would be installed (D46).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::host::FileType;
use crate::install::{self, InstallFile, InstallPlan};
use crate::inventory::{Housekeeper, Selection, SourceStatus};
use crate::model::{Availability, Package, SourceId, SourceInfo};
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
    /// The installed package it is a newer build of, which installing it replaces (D61).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacing: Option<Package>,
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
    /// The user's download folder (`Platform::download_dir`), where a front end's file chooser starts.
    pub fn download_dir(&self) -> Option<PathBuf> {
        self.platform.download_dir(&self.host)
    }

    /// What the file at `path` (logical, absolute) is, and whether it is made for this system: its own package
    /// format, the source that installs it being here, and the processor it is built for, in that order. A file that
    /// fits gets its install plan from its source, simulated where the package manager can without root (D46).
    /// `Ok(None)` when the platform knows no installer format the file has. Nothing is installed or run from the file;
    /// it is read whole once, for its checksum.
    pub fn inspect(&self, path: &Path) -> Result<Option<Inspection>, InspectError> {
        self.inspect_with(path, None)
    }

    /// [`Housekeeper::inspect`] for a newer build of `replacing`, an installed package of the source the file
    /// belongs to: its install plan replaces that package (D61).
    pub fn inspect_replacing(&self, path: &Path, replacing: &Package) -> Result<Option<Inspection>, InspectError> {
        self.inspect_with(path, Some(replacing))
    }

    pub(crate) fn inspect_with(
        &self,
        path: &Path,
        replacing: Option<&Package>,
    ) -> Result<Option<Inspection>, InspectError> {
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
                    replacing: replacing.filter(|package| Some(&package.source) == recognised.source.as_ref()),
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
            replacing: replacing.cloned(),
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
