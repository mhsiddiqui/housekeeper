//! Removal plans: how one installed item would be removed, the way its installer intended (decisions D8, D25).
//!
//! A plan only describes; nothing here changes the system (D4). Carrying plans out comes with the root helper in
//! Phase 4.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::model::Package;
use crate::source::{Source, SourceError};

/// Ability: say how one of the source's packages is removed.
pub trait Remover: Send + Sync {
    /// How `package` (one of this source's) would be removed. Reads only.
    fn plan(&self, host: &Host, package: &Package) -> Result<RemovalPlan, SourceError>;

    /// "What else would go?", for removers whose package manager or database can tell without root (D33).
    fn simulator(&self) -> Option<&dyn Simulator> {
        None
    }
}

/// Ability: tell what removing a package would take, as its package manager sees it, without changing anything.
pub trait Simulator: Send + Sync {
    fn simulate(&self, host: &Host, package: &Package) -> Result<Simulation, SourceError>;
}

/// How `package` (one of `source`'s) would be removed: the source's plan, or `Unknown` when it has no remover. A
/// protected package's plan is blocked whatever the source planned (D5). Any other is simulated when the remover can,
/// and blocked when the package manager refuses or would take a protected package of the scan (`installed`) with it.
/// A simulation that fails leaves the plan without one and says why in `warnings`.
pub(crate) fn plan(
    source: &dyn Source,
    host: &Host,
    package: &Package,
    installed: &[Package],
    warnings: &mut Vec<String>,
) -> Result<RemovalPlan, SourceError> {
    let Some(remover) = source.remover() else {
        return Ok(protect(RemovalPlan::unknown(), package));
    };
    let mut plan = remover.plan(host, package)?;
    if package.protected.is_some() {
        return Ok(protect(plan, package));
    }
    let Some(simulator) = remover.simulator() else {
        return Ok(plan);
    };
    match simulator.simulate(host, package) {
        Ok(simulation) => {
            for refusal in &simulation.refused {
                plan.blockers.push(format!("the package manager refuses: {refusal}"));
            }
            for other in installed
                .iter()
                .filter(|p| p.source == package.source && p.id != package.id && simulation.removes.contains(&p.id))
            {
                if let Some(why) = &other.protected {
                    plan.blockers.push(format!(
                        "it would also remove {}, which is protected: {why}",
                        other.display_name()
                    ));
                }
            }
            plan.simulation = Some(simulation);
        }
        Err(error) => warnings.push(format!("could not simulate the removal of {}: {error}", package.name)),
    }
    Ok(plan)
}

fn protect(plan: RemovalPlan, package: &Package) -> RemovalPlan {
    match &package.protected {
        Some(why) => plan.blocked(format!("protected: {why}")),
        None => plan,
    }
}

/// How an installed item would be removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalPlan {
    pub tier: Tier,
    /// What would be done, in order. Empty when nothing records how to remove it.
    pub steps: Vec<Step>,
    /// Why the plan must not be carried out (installed for every user by a tool that would need root, part of the
    /// system image, protected). A blocked plan is never carried out; its steps, if any, show what it would take.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<String>,
    /// The change takes effect only after the computer restarts (image-based systems).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart: bool,
    /// What the package manager says the removal takes; `None` when it was not asked or could not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<Simulation>,
    /// Lines the item's installer added to the user's startup files, as it writes them (a recipe names them, D66): a
    /// removal offers the ones it finds, by their text, with the lines that name the item's folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
}

/// What removing a package would take, as its package manager or database tells (D33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Simulation {
    /// Who answered, for people: "`apt-get --simulate remove`", "the RPM database".
    pub by: String,
    /// The `Package::id`s of the source's packages that would be removed, the item itself first.
    pub removes: Vec<String>,
    /// Why the package manager would refuse, in its words; empty when it would go ahead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
}

impl RemovalPlan {
    pub fn new(tier: Tier, steps: Vec<Step>) -> Self {
        Self {
            tier,
            steps,
            blockers: Vec::new(),
            restart: false,
            simulation: None,
            lines: Vec::new(),
        }
    }

    /// Nothing records how the item was installed, so there is nothing to follow.
    pub fn unknown() -> Self {
        Self::new(Tier::Unknown, Vec::new())
    }

    pub fn blocked(mut self, reason: impl Into<String>) -> Self {
        self.blockers.push(reason.into());
        self
    }

    pub fn needs_restart(mut self) -> Self {
        self.restart = true;
        self
    }
}

/// Where a plan comes from, most trusted first (D8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// 1: the tool's own uninstaller (`rustup self uninstall`).
    OwnUninstaller,
    /// 2: the package manager that installed it (apt, Flatpak, npm…).
    PackageManager,
    /// 3: the convention of its format (an AppImage is its file and the launchers made for it).
    FormatConvention,
    /// 4: a reviewed recipe for a script-installed tool (Phase 3.4).
    Recipe,
    /// 5: a manifest recorded when it was installed. Nothing records one today (the tracked terminal was dropped, change
    /// 0114), so no plan has this tier.
    Manifest,
    /// 6: nothing records how it was installed.
    Unknown,
}

/// One thing a removal or an install does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Who carries it out (D25).
    pub by: Actor,
    pub action: Action,
}

impl Step {
    /// Runs `argv` (a program and its arguments, never a shell).
    pub fn run<I, S>(by: Actor, argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            by,
            action: Action::Run {
                argv: argv.into_iter().map(Into::into).collect(),
            },
        }
    }

    /// Moves `path` (logical, absolute) to the Trash.
    pub fn trash(by: Actor, path: impl Into<PathBuf>) -> Self {
        Self {
            by,
            action: Action::Trash { path: path.into() },
        }
    }

    /// Moves the file `from` to `to` (both logical, absolute) on the same file system, never over something there.
    pub fn move_file(by: Actor, from: impl Into<PathBuf>, to: impl Into<PathBuf>) -> Self {
        Self {
            by,
            action: Action::Move {
                from: from.into(),
                to: to.into(),
            },
        }
    }

    /// Writes a new file at `path` (logical, absolute) holding `contents`, never over one that is there.
    pub fn write_file(by: Actor, path: impl Into<PathBuf>, contents: impl Into<String>) -> Self {
        Self {
            by,
            action: Action::WriteFile {
                path: path.into(),
                contents: contents.into(),
            },
        }
    }

    /// Copies the file `from` to `to` (both logical, absolute), never over something there, making `to`'s folder. The
    /// copy must have the SHA-256 checksum `sha256`, the one `from` had when the plan was made.
    pub fn copy_file(by: Actor, from: impl Into<PathBuf>, to: impl Into<PathBuf>, sha256: impl Into<String>) -> Self {
        Self {
            by,
            action: Action::CopyFile {
                from: from.into(),
                to: to.into(),
                sha256: sha256.into(),
            },
        }
    }

    /// Removes `packages` through the system's package tool `tool`, which `argv` runs. Always the root helper.
    pub fn remove_packages(tool: &str, packages: Vec<String>, argv: Vec<String>) -> Self {
        Self {
            by: Actor::Helper,
            action: Action::RemovePackages {
                tool: tool.to_string(),
                packages,
                argv,
            },
        }
    }

    /// Updates `packages` to the versions reviewed, through the package tool `tool`, which `argv` runs. Always the root
    /// helper (D58).
    pub fn upgrade_packages(tool: &str, packages: Vec<UpgradeTo>, argv: Vec<String>) -> Self {
        Self {
            by: Actor::Helper,
            action: Action::UpgradePackages {
                tool: tool.to_string(),
                packages,
                argv,
            },
        }
    }

    /// Updates the whole system through the package tool `tool`, which `argv` runs. Always the root helper (D58).
    pub fn upgrade_system(tool: &str, argv: Vec<String>) -> Self {
        Self {
            by: Actor::Helper,
            action: Action::UpgradeSystem {
                tool: tool.to_string(),
                argv,
            },
        }
    }

    /// Holds `package` at the version it has (`hold`) or releases it, through the package tool `tool`, which `argv`
    /// runs. Always the root helper (D60).
    pub fn hold_package(tool: &str, package: &str, hold: bool, argv: Vec<String>) -> Self {
        Self {
            by: Actor::Helper,
            action: Action::HoldPackage {
                tool: tool.to_string(),
                package: package.to_string(),
                hold,
                argv,
            },
        }
    }

    /// Empties the cache of the package tool `tool`, which `argv` runs. Always the root helper (D69).
    pub fn clean_package_cache(tool: &str, argv: Vec<String>) -> Self {
        Self {
            by: Actor::Helper,
            action: Action::CleanPackageCache {
                tool: tool.to_string(),
                argv,
            },
        }
    }

    /// Downloads `url` into a new file at `to`, as the user, checked against `digest` when its publisher gives one
    /// (D61).
    pub fn download(url: impl Into<String>, to: impl Into<PathBuf>, digest: Option<FileDigest>) -> Self {
        Self {
            by: Actor::User,
            action: Action::Download {
                url: url.into(),
                to: to.into(),
                digest,
            },
        }
    }
}

/// A checksum a file's publisher gives, to check a download against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDigest {
    pub algorithm: DigestAlgorithm,
    /// Lowercase hexadecimal.
    pub hex: String,
    /// Where the publisher gives it, for people: `the GitHub release`, `its .zsync file`.
    pub from: String,
}

/// How a [`FileDigest`] is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DigestAlgorithm {
    Sha256,
    /// What a `.zsync` file names a build by.
    Sha1,
}

/// One package of an update and the version it was reviewed at (D58).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UpgradeTo {
    /// The package as the tool names it (`libc6`, `libgcc-s1:i386`, `curl.x86_64`).
    pub package: String,
    pub version: String,
}

/// Who carries out a step (D25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Actor {
    /// Housekeeper, as the user. Tools that authorise system changes themselves (Flatpak's system helper) ask on their
    /// own.
    User,
    /// Housekeeper's root helper, for what needs root and has no such tool, or one that asks only on a terminal
    /// (snapd, D54).
    Helper,
}

/// What a step does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Action {
    /// Runs a program: `argv[0]` with the rest as its arguments.
    Run { argv: Vec<String> },
    /// Moves a file or folder to the Trash (D7).
    Trash { path: PathBuf },
    /// Removes packages through the system's package tool (D24). The root helper is given only `tool` and
    /// `packages`, checks each name against the package database and builds the command itself; `argv` is that
    /// command, for review.
    RemovePackages {
        tool: String,
        packages: Vec<String>,
        argv: Vec<String>,
    },
    /// Updates packages through the system's package tool to the versions reviewed (D58). The root helper is given
    /// `tool` and `packages` and builds the command itself; `argv` is that command, for review.
    UpgradePackages {
        tool: String,
        packages: Vec<UpgradeTo>,
        argv: Vec<String>,
    },
    /// Updates the whole system through its package tool (Arch, Tumbleweed, image-based systems, D58). The root helper
    /// is given `tool` and builds the command itself; `argv` is that command, for review.
    UpgradeSystem { tool: String, argv: Vec<String> },
    /// Moves a file to another folder of the same file system (an AppImage into `~/Applications`), never replacing
    /// what is there.
    Move { from: PathBuf, to: PathBuf },
    /// Writes a new text file (an AppImage's menu entry), never replacing one that is there; `contents` is what the
    /// file will hold, for review.
    WriteFile { path: PathBuf, contents: String },
    /// Installs a package file through the system's package tool (D24, D46). The root helper is given `tool`, `file`
    /// and the file's checksum when it was inspected, installs its own copy and builds the command itself (D47);
    /// `argv` is that command with the file's path, for review.
    InstallPackageFile {
        tool: String,
        file: PathBuf,
        argv: Vec<String>,
    },
    /// Copies a file the user chose (an app's new icon, D56) to a new file, never replacing one that is there. A copy
    /// whose checksum is not `sha256` is removed again: the file changed since the plan was made.
    CopyFile { from: PathBuf, to: PathBuf, sha256: String },
    /// Holds a package at its version (`hold`) or releases it, through the package tool's own holds (D60). The root
    /// helper is given `tool`, `package` and `hold` and builds the command itself; `argv` is that command, for review.
    HoldPackage {
        tool: String,
        package: String,
        hold: bool,
        argv: Vec<String>,
    },
    /// Empties the package tool's cache of downloaded packages and repository data (D69). The root helper is given
    /// `tool` and builds the command itself; `argv` is that command, for review.
    CleanPackageCache { tool: String, argv: Vec<String> },
    /// Downloads a file (an app's new build) into a new file, never replacing one that is there, and checks it against
    /// `digest` when there is one; a download that does not match is removed again.
    Download {
        url: String,
        to: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digest: Option<FileDigest>,
    },
    /// Writes a file of Housekeeper's whole (D63): only while the file has the SHA-256 checksum `sha256` (`None`:
    /// while there is none), keeping a copy of it first.
    ReplaceFile {
        path: PathBuf,
        contents: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
    },
    /// Replaces line `line` (1-based) of a file with `with`, or removes it when `with` is `None` (D63): only while the
    /// line, trimmed, is still `text`, keeping a copy of the file first.
    EditLine {
        path: PathBuf,
        line: usize,
        /// The line as the plan shows it; for a line that sets a secret, without the value (D65).
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with: Option<String>,
        /// For a line that sets a secret: the SHA-256 checksum of the line, trimmed, which the step checks instead of
        /// `text`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
    },
    /// Adds `text` at the end of a file, creating it, keeping a copy of it first (D63).
    AppendText { path: PathBuf, text: String },
    /// Puts back `copy`, the copy of a file a change kept, or removes the file when `copy` is `None` (there was none):
    /// only while the file has the SHA-256 checksum `sha256` the change left it with (`None`: while there is none),
    /// keeping a copy of it first (D63).
    RestoreFile {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
    },
    /// Keeps a variable's value in the system keyring (D65): runs `argv`, which reads `value` on its standard input
    /// and replaces any value kept for `name` before.
    StoreSecret {
        name: String,
        argv: Vec<String>,
        /// Never written down: left out of the plan shown and of the history.
        #[serde(skip)]
        value: SecretValue,
    },
}

/// A secret's value (D65), held only in memory for the step that keeps it in the keyring: never serialized, and
/// `Debug` does not show it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(…)")
    }
}
