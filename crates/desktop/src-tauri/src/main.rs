//! The Housekeeper desktop app: a Tauri window whose web page calls a small set of typed commands (D9). They run core's
//! synchronous services on blocking workers (D13); the page never reaches the machine any other way, and never hands
//! the backend a plan to carry out: it names a review the backend made and kept (D51).

mod changes;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine;
use changes::{Changes, Reviewed, Reviews, Task};
use housekeeper_core::history::{HistoryEntry, KeptFiles};
use housekeeper_core::{
    Actor, Availability, FilesFrom, Host, Housekeeper, IconChoice, IconReview, Inspection, Leftovers, Lookup,
    MEASURE_BUDGET, Package, RemovalPlan, Scan, Selection, Shared, SourceId, SourceInfo, Step, SystemInfo,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State, WebviewWindow};

/// Why `steps` cannot all be carried out here: one of them is the root helper's, and it cannot be reached.
fn helper_problem(housekeeper: &Housekeeper, steps: &[Step]) -> Option<String> {
    if steps.iter().any(|step| step.by == Actor::Helper) {
        housekeeper.root_helper_problem()
    } else {
        None
    }
}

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
    /// Why a step that needs root would fail here (the root helper cannot be reached).
    root_helper: Option<String>,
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
            root_helper: details
                .removal
                .as_ref()
                .and_then(|plan| helper_problem(housekeeper, &plan.steps)),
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

/// What the page wants a file for.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Purpose {
    /// A file to install: any file, starting in the download folder.
    Installer,
    /// A new icon for an app: PNG and SVG images.
    Icon,
}

/// Asks the user for a file with the desktop's own file chooser (GTK's, or the desktop portal's) and gives its path, or
/// `None` when they cancel. The page has an installer inspected like a dropped file, and an icon planned (D56).
#[tauri::command]
async fn choose_file(
    backend: State<'_, Handle>,
    window: WebviewWindow,
    purpose: Purpose,
) -> Result<Option<String>, String> {
    let start = match purpose {
        Purpose::Installer => backend.housekeeper().ok().and_then(Housekeeper::download_dir),
        Purpose::Icon => None,
    };
    let (answer, chosen) = std::sync::mpsc::channel();
    let parent = window.clone();
    // GTK runs on the main thread only; the chooser's own loop keeps the window drawn while it is open.
    window
        .run_on_main_thread(move || {
            let _ = answer.send(choose_with_gtk(&parent, purpose, start.as_deref()));
        })
        .map_err(|e| e.to_string())?;
    blocking(move || chosen.recv().map_err(|e| format!("the file chooser went away: {e}"))).await
}

/// Runs GTK's native file chooser over `parent`, in `start` when given; the file picked, or `None`.
fn choose_with_gtk(parent: &WebviewWindow, purpose: Purpose, start: Option<&std::path::Path>) -> Option<String> {
    use gtk::prelude::{FileChooserExt, NativeDialogExt};
    let window = parent.gtk_window().ok();
    let title = match purpose {
        Purpose::Installer => "Choose an installer",
        Purpose::Icon => "Choose an icon",
    };
    let chooser = gtk::FileChooserNative::new(
        Some(title),
        window.as_ref(),
        gtk::FileChooserAction::Open,
        Some("_Open"),
        Some("_Cancel"),
    );
    if let Purpose::Icon = purpose {
        let images = gtk::FileFilter::new();
        images.set_name(Some("PNG and SVG images"));
        images.add_mime_type("image/png");
        images.add_mime_type("image/svg+xml");
        chooser.add_filter(images);
    }
    if let Some(dir) = start {
        chooser.set_current_folder(dir);
    }
    let picked = (chooser.run() == gtk::ResponseType::Accept)
        .then(|| chooser.filename())
        .flatten();
    chooser.destroy();
    picked.map(|path| path.to_string_lossy().into_owned())
}

/// What a file would install and how, for the user to review; carried out by `install` with its number.
#[derive(Serialize)]
struct FileReview {
    review: u64,
    inspection: Inspection,
    title: String,
    /// Why it cannot be installed; `install` refuses it.
    refusal: Option<String>,
    /// Why a step that needs root would fail here (the root helper cannot be reached).
    root_helper: Option<String>,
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
        let housekeeper = backend.housekeeper()?;
        let inspection = housekeeper
            .inspect(&path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{} is no installer format Housekeeper knows", path.display()))?;
        let (title, refusal) = (inspection.display_name(), inspection.refusal());
        let root_helper = inspection
            .install
            .as_ref()
            .and_then(|plan| helper_problem(housekeeper, &plan.steps));
        let review = backend.reviews().keep(Reviewed::Install(Box::new(inspection.clone())));
        Ok(FileReview {
            review,
            inspection,
            title,
            refusal,
            root_helper,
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

/// A new icon for an app's menu entry, or its own put back, for the user to review; carried out by `change_icon` with
/// its number (D56).
#[derive(Serialize)]
struct IconChangeReview {
    review: u64,
    #[serde(flatten)]
    icon: IconReview,
    /// Why it cannot be carried out; `change_icon` refuses it.
    refusal: Option<String>,
}

/// Plans giving the menu entry `launcher` (its id) of the item `key` (`source:id`) the image at `image` (absolute), or
/// its own icon back when `image` is `None`, and keeps the plan for `change_icon`.
#[tauri::command]
async fn plan_icon(
    backend: State<'_, Handle>,
    key: String,
    launcher: String,
    image: Option<String>,
) -> Result<IconChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let choice = match image.map(PathBuf::from) {
            Some(path) if path.is_absolute() => IconChoice::Image { path },
            Some(path) => return Err(format!("{} is not an absolute path", path.display())),
            None => IconChoice::Original,
        };
        let icon = backend.housekeeper()?.plan_icon(&key, &launcher, choice)?;
        let refusal = icon.refusal();
        let review = backend.reviews().keep(Reviewed::Icon(Box::new(icon.clone())));
        Ok(IconChangeReview { review, icon, refusal })
    })
    .await
}

/// Queues the icon change reviewed as `review`.
#[tauri::command]
fn change_icon(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Icon(icon)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; choose the icon again".into());
    };
    if let Some(why) = icon.refusal() {
        return Err(format!("the icon of {} cannot be changed: {why}", icon.title));
    }
    backend.changes.queue(Reviewed::Icon(icon), Vec::new())
}

/// One source of this system, and whether it is here.
#[derive(Serialize)]
struct SourceAvailability {
    info: SourceInfo,
    availability: Availability,
}

/// What the first-run setup and Settings show about Housekeeper on this computer.
#[derive(Serialize)]
struct About {
    version: &'static str,
    system: SystemInfo,
    sources: Vec<SourceAvailability>,
    /// Why steps that need root cannot run here; `None` when they can.
    root_helper: Option<String>,
    files: KeptFiles,
}

/// Housekeeper's version, the system, which sources are here, whether the root helper can be reached, and where
/// Housekeeper keeps its files. Reads no package database.
#[tauri::command]
async fn about(backend: State<'_, Handle>) -> Result<About, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        Ok(About {
            version: env!("CARGO_PKG_VERSION"),
            system: housekeeper.system().clone(),
            sources: housekeeper
                .probe()
                .into_iter()
                .map(|(info, availability)| SourceAvailability { info, availability })
                .collect(),
            root_helper: housekeeper.root_helper_problem(),
            files: housekeeper.kept_files(),
        })
    })
    .await
}

/// How many icons one call answers, so a page cannot make the backend read without end.
const ICONS_PER_CALL: usize = 512;

/// The icons named (icon-theme names or absolute paths, as launchers give them) that were found, as `data:` URIs.
#[tauri::command]
async fn icons(backend: State<'_, Handle>, names: Vec<String>) -> Result<HashMap<String, String>, String> {
    if names.len() > ICONS_PER_CALL {
        return Err(format!("ask for at most {ICONS_PER_CALL} icons at a time"));
    }
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let base64 = base64::engine::general_purpose::STANDARD;
        Ok(names
            .into_iter()
            .filter_map(|name| {
                let icon = housekeeper.icon(&name)?;
                let uri = format!("data:{};base64,{}", icon.media_type, base64.encode(&icon.bytes));
                Some((name, uri))
            })
            .collect())
    })
    .await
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
            choose_file,
            inspect_file,
            install,
            plan_icon,
            change_icon,
            tasks,
            cancel_task,
            history,
            about,
            icons
        ])
        .run(tauri::generate_context!())
}
