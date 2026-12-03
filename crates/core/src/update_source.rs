//! Update sources the user names for apps from downloaded files whose files say nowhere where newer releases are
//! (decision D61): a GitHub repository and the name of the app's file in its releases. Kept in Housekeeper's state,
//! `$XDG_STATE_HOME/housekeeper/update-sources.json` (D42), by the package's source and name (`appimage:Obsidian`), so
//! the choice outlives the file it was made for: an update replaces an AppImage with a file of another name.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::inventory::Housekeeper;
use crate::model::Package;
use crate::source::SourceError;

/// The version of the file's layout.
const SCHEMA: u32 = 1;

/// Where the user says an app's newer releases are published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSource {
    /// A GitHub repository, `owner/name`, whose latest release carries the app's file.
    pub github: String,
    /// The name of the app's file in a release, with `*` and `?` (`Obsidian-*.AppImage`).
    pub pattern: String,
}

impl UpdateSource {
    /// A source with a repository named `owner/name` (letters, digits, `-`, `_`, `.`) and a file name pattern without
    /// `/`; or why it is not one.
    pub fn new(github: &str, pattern: &str) -> Result<Self, String> {
        let plain = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        if !github
            .split_once('/')
            .is_some_and(|(owner, name)| plain(owner) && plain(name))
        {
            return Err(format!("{github:?} is not a GitHub repository written as owner/name"));
        }
        if pattern.is_empty() || pattern.contains('/') {
            return Err(format!("{pattern:?} is not a file name pattern"));
        }
        Ok(Self {
            github: github.to_string(),
            pattern: pattern.to_string(),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    schema: u32,
    sources: BTreeMap<String, UpdateSource>,
}

fn path(host: &Host) -> PathBuf {
    host.state_home().join("housekeeper/update-sources.json")
}

/// The key of `package` in the file: `source:name`.
fn key(package: &Package) -> String {
    format!("{}:{}", package.source, package.name)
}

/// Every update source the user set, by `source:name`.
pub fn update_sources(host: &Host) -> Result<BTreeMap<String, UpdateSource>, SourceError> {
    let path = path(host);
    let Some(text) = host.read_optional(&path)? else {
        return Ok(BTreeMap::new());
    };
    let stored: Stored =
        serde_json::from_str(&text).map_err(|e| SourceError::parse(path.display().to_string(), e.to_string()))?;
    Ok(stored.sources)
}

/// The update source the user set for `package`.
pub fn update_source(host: &Host, package: &Package) -> Result<Option<UpdateSource>, SourceError> {
    Ok(update_sources(host)?.remove(&key(package)))
}

impl Housekeeper {
    /// The update source the user set for `package`.
    pub fn update_source(&self, package: &Package) -> Result<Option<UpdateSource>, SourceError> {
        update_source(&self.host, package)
    }

    /// Why `package` takes no update source: its source finds its own updates. `None` when it takes one
    /// ([`crate::update::Updater::takes_update_source`]).
    pub fn refuses_update_source(&self, package: &Package) -> Option<String> {
        let takes = self
            .platform
            .sources()
            .iter()
            .find(|candidate| candidate.info().id == package.source)
            .and_then(|candidate| candidate.updater())
            .is_some_and(|updater| updater.takes_update_source());
        (!takes).then(|| {
            format!(
                "{} comes from {}, which finds its own updates",
                package.display_name(),
                package.source
            )
        })
    }

    /// Sets, or with `None` clears, where the updates of `package` are looked up; refused as
    /// [`Housekeeper::refuses_update_source`] says.
    pub fn set_update_source(&self, package: &Package, source: Option<UpdateSource>) -> Result<(), String> {
        if let Some(why) = self.refuses_update_source(package) {
            return Err(why);
        }
        let mut sources = update_sources(&self.host).map_err(|e| e.to_string())?;
        match source {
            Some(source) => sources.insert(key(package), source),
            None => sources.remove(&key(package)),
        };
        let stored = Stored {
            schema: SCHEMA,
            sources,
        };
        let json = serde_json::to_vec_pretty(&stored).map_err(|e| e.to_string())?;
        self.host
            .write_atomic(path(&self.host), &json)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub::{Stub, housekeeper, package};
    use crate::testing::{FakeRunner, Fixture};
    use crate::update::Checked;

    #[test]
    fn a_source_is_kept_for_apps_whose_updater_takes_one_and_cleared_again() {
        let fixture = Fixture::new();
        let app = package("stub", "/home/user/Applications/Obsidian-1.6.7.AppImage", None, &[]);
        let stub = Stub {
            id: "stub",
            updates: Some(Checked::default()),
            takes_update_source: true,
            packages: vec![app.clone()],
            ..Stub::default()
        };
        let hk = housekeeper(&fixture, "/usr/bin", vec![stub]);
        let source = UpdateSource::new("obsidianmd/obsidian-releases", "Obsidian-*.AppImage").unwrap();
        hk.set_update_source(&app, Some(source.clone())).unwrap();
        let host = fixture.host(FakeRunner::new());
        assert_eq!(update_source(&host, &app).unwrap(), Some(source));
        hk.set_update_source(&app, None).unwrap();
        assert_eq!(update_source(&host, &app).unwrap(), None);

        assert!(UpdateSource::new("obsidian", "*.AppImage").is_err());
        assert!(UpdateSource::new("a/b", "dir/*.AppImage").is_err());
    }

    #[test]
    fn a_source_that_checks_its_own_updates_takes_none() {
        let fixture = Fixture::new();
        let tool = package("stub", "tool", None, &[]);
        let stub = Stub {
            id: "stub",
            updates: Some(Checked::default()),
            packages: vec![tool.clone()],
            ..Stub::default()
        };
        let hk = housekeeper(&fixture, "/usr/bin", vec![stub]);
        let source = UpdateSource::new("a/b", "*").unwrap();
        assert!(hk.set_update_source(&tool, Some(source)).is_err());
    }
}
