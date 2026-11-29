//! The Housekeeper desktop app: a Tauri window whose web page calls two typed commands (D9). Both run core's
//! synchronous services on a blocking worker (D13); the page never reaches the machine any other way.

use std::sync::{Arc, Mutex, PoisonError};

use housekeeper_core::{Host, Housekeeper, Scan, Selection, SourceId};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

/// What the page talks to: Housekeeper on this machine, or why it cannot run here.
struct Backend {
    housekeeper: Result<Housekeeper, String>,
    /// Held while a scan runs, so two scans never run at once.
    scanning: Mutex<()>,
}

type Shared = Arc<Backend>;

impl Backend {
    fn housekeeper(&self) -> Result<&Housekeeper, String> {
        self.housekeeper.as_ref().map_err(Clone::clone)
    }
}

/// The last stored scan, and the sources whose package database changed since it was taken (D39).
#[derive(Serialize)]
struct LastScan {
    saved_at: i64,
    scan: Scan,
    changed: Vec<SourceId>,
}

/// The last stored scan, shown at once on start; `None` before the first full scan.
#[tauri::command]
async fn last_scan(backend: State<'_, Shared>) -> Result<Option<LastScan>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        Ok(housekeeper.last_scan().map(|stored| LastScan {
            changed: housekeeper.changed_since(&stored.scan),
            saved_at: stored.saved_at,
            scan: stored.scan,
        }))
    })
    .await
}

/// Scans every source, emitting `scan-progress` with each source's report as it finishes. Core stores the result as
/// the last scan.
#[tauri::command]
async fn scan(backend: State<'_, Shared>, app: AppHandle) -> Result<Scan, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let _one_at_a_time = backend.scanning.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(housekeeper.scan_with(&Selection::All, |report, _| {
            // A page that went away while the scan ran misses its progress; the scan itself goes on.
            let _ = app.emit("scan-progress", report);
        }))
    })
    .await
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("internal error: {e}"))?
}

fn main() -> Result<(), tauri::Error> {
    let host = Host::local();
    let housekeeper = housekeeper_platform::detect(&host)
        .map(|platform| Housekeeper::new(platform, host))
        .map_err(|e| e.to_string());
    let backend: Shared = Arc::new(Backend {
        housekeeper,
        scanning: Mutex::new(()),
    });
    tauri::Builder::default()
        .manage(backend)
        .invoke_handler(tauri::generate_handler![last_scan, scan])
        .run(tauri::generate_context!())
}
