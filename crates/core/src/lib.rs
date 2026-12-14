//! Operating-system independent core of Housekeeper.
//!
//! See `docs/architecture/README.md` for how platforms, sources and the host fit together.

pub mod cache;
pub mod caches;
pub mod carry;
pub mod command;
pub mod defaults;
pub mod environment;
pub mod group;
pub mod helper;
pub mod history;
pub mod hold;
pub mod host;
pub mod icon;
mod identity;
pub mod inspect;
pub mod install;
pub mod inventory;
pub mod leftovers;
pub mod model;
pub mod notes;
pub mod orphans;
mod ownership;
pub mod platform;
pub mod queue;
pub mod remove;
pub mod removed;
pub mod show;
pub mod source;
pub mod startup;
pub mod storage;
#[cfg(test)]
mod stub;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod text;
pub mod trash;
pub mod undo;
pub mod update;
pub mod update_plan;
pub mod update_source;
pub mod usage;
pub mod web;
pub mod who;

pub use cache::StoredScan;
pub use caches::{Cache, CacheKind, Caches, Clean, STALE_AFTER_SECS, SourceCache};
pub use carry::Recorded;
pub use command::{Cmd, CommandRunner, Output, RunError, SystemRunner};
pub use defaults::{
    COMMON_TYPES, DefaultApp, DefaultEntry, DefaultHow, DefaultPlan, DefaultReview, Defaults, RawDefault,
};
pub use environment::{
    AddedBy, ENVIRONMENT_SCHEMA, EnvChange, EnvReview, Environment, Finding, Keyring, LineChange, LineUse, Location,
    OwnFiles, PathFolder, ProfileEntry, ProfileView, Profiles, Reach, ReadFile, Reader, Session, SessionFolder,
    SessionVariable, Sets, Setting, ShellPath, StartupFile, StartupFiles, Suggestion, Suggestions, Syntax, ToolFolder,
    Uncertain, Uncertainty, Which, is_secret,
};
pub use group::{AppGroup, Shared};
pub use helper::{
    HELPER_PROTOCOL, HelperOperation, HelperReply, HelperRequest, PackageCache, PackageHold, PackageInstall,
    PackageRemoval, PackageUpgrade, RootHelper, carry_out,
};
pub use hold::{HoldPlan, HoldReview, Holds};
pub use host::{Entry, FileType, Host};
pub use icon::{ICON_LIMIT, Icon, IconChoice, IconPlan, IconReview};
pub use inspect::{FilePackage, Fit, FormatInfo, InspectError, Inspection, Recognised};
pub use install::{FileInstaller, InstallFile, InstallPlan, InstallSimulation, InstallSimulator};
pub use inventory::{Housekeeper, Scan, Selection, SourceReport, SourceStatus};
pub use leftovers::{FileIdentity, Leftover, LeftoverKind, Leftovers, MEASURE_BUDGET, ShellLine};
pub use model::{
    Availability, InstallReason, Launcher, Metainfo, Package, PackageKind, Scope, SourceId, SourceInfo, SourceKind,
    SystemInfo,
};
pub use notes::NotesLookup;
pub use orphans::{Kept, Orphan, OrphanFinder, OrphanSet, Orphans, OrphansFound};
pub use platform::{Platform, path_dirs};
pub use queue::{Cancel, Event, Job, LockHolder, Outcome, PackageLock, Queue};
pub use remove::{
    Action, Actor, DigestAlgorithm, FileDigest, RemovalPlan, Remover, SecretValue, Simulation, Simulator, Step, Tier,
    UpgradeTo,
};
pub use removed::{Removed, RemovedItem};
pub use show::{Details, Files, FilesFrom, Lookup};
pub use source::{Dependants, FileList, OwnerLookup, ScanContext, Source, SourceError};
pub use startup::{
    Origin, RawStartup, STARTUP_SCHEMA, Startup, StartupEntry, StartupKind, StartupOwner, StartupReview,
};
pub use storage::{STORAGE_BUDGET, STORAGE_SCHEMA, SourceStorage, Storage, StorageFolder, StorageItem};
pub use undo::UndoReview;
pub use update::{
    CHECK_TIMEOUT, CheckReport, CheckStatus, Checked, OWN_ORIGIN, OwnCheck, ReleaseNotes, UPDATES_SCHEMA, Update,
    UpdateCheck, Updater, UpdaterInfo,
};
pub use update_plan::{
    InstallAfter, SourcePlan, UpdateChoice, UpdatePlan, UpdateReview, UpdateSimulation, VersionChange,
};
pub use update_source::UpdateSource;
pub use usage::{LastSign, RecentApp, SignFrom};
pub use web::{Fetched, HttpsClient, WebClient, WebResponse};
pub use who::{Evidence, Found, Owner, Who};
