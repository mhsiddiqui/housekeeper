//! The last scan of every source, kept so a front end can show it at once when it starts and refresh it in the
//! background (D39). It lives in the user's cache folder (`$XDG_CACHE_HOME/housekeeper/scan.json`): losing it only
//! costs one scan. A stored scan is only ever shown; plans, simulations and every change read the live system (D37).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::inventory::{Housekeeper, SCAN_SCHEMA, Scan, read_fingerprint};
use crate::model::SourceId;
use crate::source::SourceError;

/// A scan as it was stored, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredScan {
    /// When the scan was stored, in seconds since the Unix epoch.
    pub saved_at: i64,
    pub scan: Scan,
}

pub(crate) fn file(host: &Host) -> PathBuf {
    host.cache_home().join("housekeeper").join("scan.json")
}

/// Replaces the stored scan with `scan`, taken at `now`.
pub(crate) fn store(host: &Host, scan: &Scan, now: i64) -> Result<(), SourceError> {
    let stored = StoredScanRef { saved_at: now, scan };
    // Serializing the scan cannot fail: every field is plain data with string keys.
    let bytes = serde_json::to_vec(&stored).unwrap_or_default();
    host.write_atomic(file(host), &bytes)
}

#[derive(Serialize)]
struct StoredScanRef<'a> {
    saved_at: i64,
    scan: &'a Scan,
}

impl Housekeeper {
    /// The last scan of every source, if one was stored and this version can read it. A missing, damaged or
    /// differently shaped file (another `schema`) is no stored scan.
    pub fn last_scan(&self) -> Option<StoredScan> {
        let text = self.host.read_optional(file(&self.host)).ok()??;
        serde_json::from_str::<StoredScan>(&text)
            .ok()
            .filter(|stored| stored.scan.schema == SCAN_SCHEMA)
    }

    /// The sources whose package database changed since `scan` was taken, in platform order: their fingerprint now
    /// differs from the one in the scan, including a source that gained or lost one (installed, removed, newly
    /// available). Sources that have no fingerprint, then or now, are never named: they cannot tell. Reads only
    /// fingerprints, which is cheap.
    pub fn changed_since(&self, scan: &Scan) -> Vec<SourceId> {
        self.platform
            .sources()
            .iter()
            .filter_map(|source| {
                let id = source.info().id;
                let then = scan
                    .sources
                    .iter()
                    .find(|report| report.info.id == id)
                    .and_then(|report| report.fingerprint.as_deref());
                let now = read_fingerprint(source.as_ref(), &self.host);
                (now.as_deref() != then).then_some(id)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::inventory::Selection;
    use crate::model::{Availability, Package, PackageKind, Scope, SourceInfo, SourceKind, SystemInfo};
    use crate::platform::Platform;
    use crate::source::{ScanContext, Source};
    use crate::testing::{FakeRunner, Fixture, HOME};

    /// A source whose database "changes" when the test sets its fingerprint.
    struct Stub {
        id: &'static str,
        fingerprint: Mutex<Option<String>>,
    }

    impl Source for Stub {
        fn info(&self) -> SourceInfo {
            SourceInfo::new(self.id, self.id, SourceKind::System)
        }
        fn probe(&self, _: &Host) -> Availability {
            Availability::Available { version: None }
        }
        fn inventory(&self, _: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
            let mut package = Package::new(SourceId::new(self.id), "app", "app", Scope::System);
            package.kind = PackageKind::App;
            Ok(vec![package])
        }
        fn fingerprint(&self, _: &Host) -> Option<String> {
            self.fingerprint.lock().unwrap().clone()
        }
    }

    struct TestPlatform {
        system: SystemInfo,
        sources: Vec<Arc<dyn Source>>,
    }

    impl Platform for TestPlatform {
        fn system(&self) -> &SystemInfo {
            &self.system
        }
        fn sources(&self) -> &[Arc<dyn Source>] {
            &self.sources
        }
    }

    fn stub(id: &'static str, fingerprint: Option<&str>) -> Arc<Stub> {
        Arc::new(Stub {
            id,
            fingerprint: Mutex::new(fingerprint.map(String::from)),
        })
    }

    fn housekeeper(fixture: &Fixture, sources: Vec<Arc<dyn Source>>) -> Housekeeper {
        let system = SystemInfo {
            os: "linux".into(),
            name: "Test".into(),
            id: "test".into(),
            version: None,
            family: "test".into(),
            image_based: false,
            arch: "x86_64".into(),
        };
        Housekeeper::new(
            Box::new(TestPlatform { system, sources }),
            fixture.host(FakeRunner::new()),
        )
    }

    #[test]
    fn a_full_scan_is_shown_on_next_start_and_a_partial_one_never_replaces_it() {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, vec![stub("a", Some("1")), stub("b", None)]);
        assert_eq!(hk.last_scan(), None, "nothing stored yet");

        let full = hk.scan(&Selection::All);
        let stored = hk.last_scan().expect("stored");
        assert_eq!(stored.scan, full);
        assert!(stored.saved_at > 0);
        assert_eq!(stored.scan.sources[0].fingerprint.as_deref(), Some("1"));

        let only = ["b".to_string()];
        hk.scan(&Selection::Only(&only));
        assert_eq!(
            hk.last_scan().expect("still stored").scan,
            full,
            "a scan of one source is not the last scan"
        );
    }

    #[test]
    fn a_damaged_or_older_stored_scan_is_ignored() {
        let fixture = Fixture::new();
        let hk = housekeeper(&fixture, vec![stub("a", None)]);
        let path = format!("{HOME}/.cache/housekeeper/scan.json");

        fixture.file(&path, "{\"saved_at\": 1, \"scan\": ");
        assert_eq!(hk.last_scan(), None);

        hk.scan(&Selection::All);
        let mut stored = hk.last_scan().expect("stored");
        stored.scan.schema = SCAN_SCHEMA - 1;
        fixture.file(&path, serde_json::to_vec(&stored).unwrap());
        assert_eq!(hk.last_scan(), None);
    }

    #[test]
    fn names_the_sources_whose_database_changed_since_the_scan() {
        let fixture = Fixture::new();
        let same = stub("same", Some("1"));
        let changed = stub("changed", Some("1"));
        let appeared = stub("appeared", None);
        let cannot_tell = stub("cannot-tell", None);
        let sources: Vec<Arc<dyn Source>> = vec![same.clone(), changed.clone(), appeared.clone(), cannot_tell.clone()];
        let hk = housekeeper(&fixture, sources);
        let scan = hk.scan(&Selection::All);
        assert!(hk.changed_since(&scan).is_empty(), "nothing changed yet");

        *changed.fingerprint.lock().unwrap() = Some("2".into());
        *appeared.fingerprint.lock().unwrap() = Some("1".into());
        let names: Vec<_> = hk.changed_since(&scan).into_iter().map(|id| id.to_string()).collect();
        assert_eq!(names, ["changed", "appeared"]);
    }
}
