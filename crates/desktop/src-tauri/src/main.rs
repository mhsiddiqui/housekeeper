//! The Housekeeper desktop app: a Tauri window whose web page calls a small set of typed commands (D9). They run core's
//! synchronous services on blocking workers (D13); the page never reaches the machine any other way, and never hands
//! the backend a plan to carry out: it names a review the backend made and kept (D51).

mod changes;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use changes::{Changes, Reviewed, Reviews, Task};
use housekeeper_core::history::HistoryEntry;
use housekeeper_core::{
    Downloaded, FilesFrom, Host, Housekeeper, Inspection, Leftovers, Lookup, MEASURE_BUDGET, Package, RemovalPlan,
    Scan, Selection, Shared, SourceId, SourceInfo,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

/// What the page talks to: Housekeeper on this machine, or why it cannot run here.
struct Backend {
    housekeeper: Result<Housekeeper, String>,
    /// Held while a scan runs, so two scans never run at once.
    scanning: Mutex<()>,
    reviews: Mutex<Reviews>,
    changes: Changes,
}

type Handle = Arc<Backend>;

impl Backend {
    fn housekeeper(&self) -> Result<&Housekeeper, String> {
        self.housekeeper.as_ref().map_err(Clone::clone)
    }

    fn reviews(&self) -> MutexGuard<'_, Reviews> {
        self.reviews.lock().unwrap_or_else(PoisonError::into_inner)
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
async fn last_scan(backend: State<'_, Handle>) -> Result<Option<LastScan>, String> {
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
async fn scan(backend: State<'_, Handle>, app: AppHandle) -> Result<Scan, String> {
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

/// The files of an item, counted; the page does not need every path.
#[derive(Serialize)]
struct FilesSummary {
    from: FilesFrom,
    count: usize,
    missing: usize,
    size_bytes: u64,
}

/// How one item would be removed, for the user to review; carried out by `remove` with its number.
#[derive(Serialize)]
struct RemovalReview {
    review: u64,
    package: Package,
    source: SourceInfo,
    also_installed: Vec<Package>,
    shared: Vec<Shared>,
    needed_by: Option<Vec<Package>>,
    files: Option<FilesSummary>,
    removal: Option<RemovalPlan>,
    /// Why it cannot be removed; `remove` refuses it.
    refusal: Option<String>,
    leftovers: Leftovers,
    /// The leftover folders a removal takes unless the user says otherwise (D38).
    preselected: Vec<usize>,
    warnings: Vec<String>,
}

/// Why a removal plan cannot be carried out, as the CLI says it (D44).
fn removal_refusal(plan: Option<&RemovalPlan>) -> Option<String> {
    match plan {
        None => Some("Housekeeper could not plan its removal".into()),
        Some(plan) if !plan.blockers.is_empty() => Some(plan.blockers.join("; ")),
        Some(plan) if plan.steps.is_empty() => Some("nothing records how it is removed".into()),
        Some(_) => None,
    }
}

/// Plans how the item `key` (`source:id`) would be removed, simulated where the package manager can, with its
/// leftovers measured, and keeps the plan for `remove`.
#[tauri::command]
async fn plan_removal(backend: State<'_, Handle>, key: String) -> Result<RemovalReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let mut details = match housekeeper.show(&key) {
            Lookup::Found(details) => details,
            Lookup::Several(_) => return Err(format!("several installed items answer to {key}")),
            Lookup::NotFound => return Err("it is no longer installed".into()),
        };
        housekeeper.measure_leftovers(&mut details.leftovers, MEASURE_BUDGET);
        let preselected = (0..details.leftovers.folders.len())
            .filter(|&at| details.leftovers.folders[at].preselected())
            .collect();
        let review = RemovalReview {
            review: 0,
            package: details.package.clone(),
            source: details.source.clone(),
            also_installed: details.also_installed.clone(),
            shared: details.shared.clone(),
            needed_by: details.needed_by.clone(),
            files: details.files.as_ref().map(|files| FilesSummary {
                from: files.from.clone(),
                count: files.count,
                missing: files.missing,
                size_bytes: files.size_bytes,
            }),
            removal: details.removal.clone(),
            refusal: removal_refusal(details.removal.as_ref()),
            leftovers: details.leftovers.clone(),
            preselected,
            warnings: details.warnings.clone(),
        };
        let number = backend.reviews().keep(Reviewed::Removal(details));
        Ok(RemovalReview {
            review: number,
            ..review
        })
    })
    .await
}

/// Queues the removal reviewed as `review`, taking the leftover folders at `leftovers` (indexes into its list) to the
/// Trash once it is done.
#[tauri::command]
fn remove(backend: State<'_, Handle>, review: u64, leftovers: Vec<usize>) -> Result<Task, String> {
    let Some(Reviewed::Removal(details)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan the removal again".into());
    };
    if let Some(why) = removal_refusal(details.removal.as_ref()) {
        return Err(format!("{} cannot be removed: {why}", details.package.display_name()));
    }
    let mut chosen = Vec::with_capacity(leftovers.len());
    for at in leftovers {
        let folder = details
            .leftovers
            .folders
            .get(at)
            .ok_or_else(|| format!("the review lists no leftover folder {at}"))?;
        chosen.push(folder.clone());
    }
    backend.changes.queue(Reviewed::Removal(details), chosen)
}

/// The installer files in the user's download folder, newest first.
#[tauri::command]
async fn downloads(backend: State<'_, Handle>) -> Result<Vec<Downloaded>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || Ok(backend.housekeeper()?.downloaded_installers())).await
}

/// What a file would install and how, for the user to review; carried out by `install` with its number.
#[derive(Serialize)]
struct FileReview {
    review: u64,
    inspection: Inspection,
    title: String,
    /// Why it cannot be installed; `install` refuses it.
    refusal: Option<String>,
}

/// Inspects the file at `path` (absolute) and keeps its install plan for `install`.
#[tauri::command]
async fn inspect_file(backend: State<'_, Handle>, path: String) -> Result<FileReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(format!("{} is not an absolute path", path.display()));
        }
        let inspection = backend
            .housekeeper()?
            .inspect(&path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{} is no installer format Housekeeper knows", path.display()))?;
        let (title, refusal) = (inspection.display_name(), inspection.refusal());
        let review = backend.reviews().keep(Reviewed::Install(Box::new(inspection.clone())));
        Ok(FileReview {
            review,
            inspection,
            title,
            refusal,
        })
    })
    .await
}

/// Queues the install reviewed as `review`.
#[tauri::command]
fn install(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Install(inspection)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; open the file again".into());
    };
    if let Some(why) = inspection.refusal() {
        return Err(format!("{} cannot be installed: {why}", inspection.display_name()));
    }
    backend.changes.queue(Reviewed::Install(inspection), Vec::new())
}

/// Every change asked for since the app started, oldest first.
#[tauri::command]
fn tasks(backend: State<'_, Handle>) -> Vec<Task> {
    backend.changes.list()
}

/// Cancels a change that has not started.
#[tauri::command]
fn cancel_task(backend: State<'_, Handle>, id: u64) -> Result<Task, String> {
    backend.changes.cancel(id)
}

/// Every change Housekeeper carried out or tried, oldest first.
#[tauri::command]
async fn history(backend: State<'_, Handle>) -> Result<Vec<HistoryEntry>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || backend.housekeeper()?.history().map_err(|e| e.to_string())).await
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
    let (changes, line) = Changes::new();
    let backend: Handle = Arc::new(Backend {
        housekeeper,
        scanning: Mutex::new(()),
        reviews: Mutex::new(Reviews::default()),
        changes,
    });
    tauri::Builder::default()
        .manage(Arc::clone(&backend))
        .setup(move |app| {
            let app = app.handle().clone();
            let worker = std::thread::Builder::new().name("changes".into());
            worker.spawn(move || {
                if let Ok(housekeeper) = backend.housekeeper() {
                    changes::work(housekeeper, &backend.changes, line, |task| {
                        // A page that went away misses the news; the change itself goes on.
                        let _ = app.emit("task", task);
                    });
                }
            })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            last_scan,
            scan,
            plan_removal,
            remove,
            downloads,
            inspect_file,
            install,
            tasks,
            cancel_task,
            history
        ])
        .run(tauri::generate_context!())
}
