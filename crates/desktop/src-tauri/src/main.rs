//! The Housekeeper desktop app: a Tauri window whose web page calls a small set of typed commands (D9). They run core's
//! synchronous services on blocking workers (D13); the page never reaches the machine any other way, and never hands
//! the backend a plan to carry out: it names a review the backend made and kept (D51).

mod changes;
mod instance;
mod opened;
mod restart;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine;
use changes::{Changes, Reviewed, Reviews, Task};
use housekeeper_core::history::{HistoryEntry, KeptFiles};
use housekeeper_core::{
    Actor, Availability, Caches, Clean, DefaultReview, Defaults, EnvChange, EnvReview, Environment, FilesFrom,
    HoldReview, Host, Housekeeper, IconChoice, IconReview, Inspection, LastSign, Leftovers, Lookup, MEASURE_BUDGET,
    NotesLookup, Orphans, OwnCheck, Package, RemovalPlan, Removed, STORAGE_BUDGET, Scan, Selection, Shared, SourceId,
    SourceInfo, Startup, StartupReview, Step, Storage, Suggestions, SystemInfo, UndoReview, UpdateCheck, UpdateChoice,
    UpdateReview, UpdaterInfo, Which,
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
    /// Held while updates are checked (alone or to plan them), so two checks never run at once.
    checking: Mutex<()>,
    reviews: Mutex<Reviews>,
    changes: Changes,
    /// The user's home folder, which the page shows paths from as `~`.
    home: String,
    /// The installer the desktop asked the app to open ("Open with"), until the page takes it.
    opened: Mutex<Option<String>>,
}

type Handle = Arc<Backend>;

impl Backend {
    fn housekeeper(&self) -> Result<&Housekeeper, String> {
        self.housekeeper.as_ref().map_err(Clone::clone)
    }

    fn reviews(&self) -> MutexGuard<'_, Reviews> {
        self.reviews.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the first of `files` for the page, which reads it with `take_opened_file`. Only one is read, as when
    /// several files are dropped on the window.
    fn open(&self, files: &[PathBuf]) -> bool {
        let Some(first) = files.first() else { return false };
        *self.opened.lock().unwrap_or_else(PoisonError::into_inner) = Some(first.to_string_lossy().into_owned());
        true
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
    /// The startup-file lines a removal takes out unless the user says otherwise (D66).
    preselected_lines: Vec<usize>,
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
        let preselected_lines = (0..details.leftovers.shell_lines.len())
            .filter(|&at| details.leftovers.shell_lines[at].preselected())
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
            preselected_lines,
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
/// Trash and the startup-file lines at `lines` out once it is done.
#[tauri::command]
fn remove(backend: State<'_, Handle>, review: u64, leftovers: Vec<usize>, lines: Vec<usize>) -> Result<Task, String> {
    let Some(Reviewed::Removal(details)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan the removal again".into());
    };
    if let Some(why) = removal_refusal(details.removal.as_ref()) {
        return Err(format!("{} cannot be removed: {why}", details.package.display_name()));
    }
    let mut chosen = Leftovers::default();
    for at in leftovers {
        let folder = details
            .leftovers
            .folders
            .get(at)
            .ok_or_else(|| format!("the review lists no leftover folder {at}"))?;
        chosen.folders.push(folder.clone());
    }
    for at in lines {
        let line = details
            .leftovers
            .shell_lines
            .get(at)
            .filter(|line| line.stays.is_none())
            .ok_or_else(|| format!("the review lists no line {at} that can come out"))?;
        chosen.shell_lines.push(line.clone());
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

/// The installer the desktop asked the app to open, once: the page reviews it like a dropped file. It asks when it
/// starts and again on the `open-file` event, which says another one arrived while it runs.
#[tauri::command]
fn take_opened_file(backend: State<'_, Handle>) -> Option<String> {
    backend.opened.lock().unwrap_or_else(PoisonError::into_inner).take()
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
        Ok(keep_inspection(&backend, housekeeper, inspection))
    })
    .await
}

/// Keeps `inspection`'s install plan for `install` and gives its review.
fn keep_inspection(backend: &Backend, housekeeper: &Housekeeper, inspection: Inspection) -> FileReview {
    let (title, refusal) = (inspection.display_name(), inspection.refusal());
    let root_helper = inspection
        .install
        .as_ref()
        .and_then(|plan| helper_problem(housekeeper, &plan.steps));
    let review = backend.reviews().keep(Reviewed::Install(Box::new(inspection.clone())));
    FileReview {
        review,
        inspection,
        title,
        refusal,
        root_helper,
    }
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
    backend
        .changes
        .queue(Reviewed::Install(inspection), Leftovers::default())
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
    backend.changes.queue(Reviewed::Icon(icon), Leftovers::default())
}

/// The last stored update check, shown at once on start; `None` before the first.
#[tauri::command]
async fn last_update_check(backend: State<'_, Handle>) -> Result<Option<UpdateCheck>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || Ok(backend.housekeeper()?.last_update_check())).await
}

/// Asks every source which of its packages have updates (D57); core stores the result as the last check.
#[tauri::command]
async fn check_updates(backend: State<'_, Handle>) -> Result<UpdateCheck, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let _one_at_a_time = backend.checking.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(housekeeper.check_updates())
    })
    .await
}

/// Checks only Housekeeper's own releases (D76, D80): no package manager is asked about anything. When a last check is
/// stored, Housekeeper's entry in it is brought up to date.
#[tauri::command]
async fn check_own_update(backend: State<'_, Handle>) -> Result<OwnCheck, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let _one_at_a_time = backend.checking.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(housekeeper.check_own_update())
    })
    .await
}

/// Updates checked afresh and planned, one plan per source, for the user to review; carried out by `update` with its
/// number (D58, D59).
#[derive(Serialize)]
struct UpdatesReview {
    review: u64,
    #[serde(flatten)]
    updates: UpdateReview,
    /// Why it cannot be carried out; `update` refuses it.
    refusal: Option<String>,
    /// Why a step that needs root would fail here (the root helper cannot be reached).
    root_helper: Option<String>,
}

/// Why reviewed updates cannot be carried out, as the CLI says it.
fn update_refusal(review: &UpdateReview) -> Option<String> {
    let blocked: Vec<&str> = review
        .plans
        .iter()
        .filter(|planned| !planned.plan.blockers.is_empty())
        .map(|planned| planned.info.label.as_ref())
        .collect();
    if let Some(gone) = review.unmatched.first() {
        Some(format!("{gone} has no update now"))
    } else if review.plans.is_empty() {
        Some("there is nothing to update".into())
    } else if !blocked.is_empty() {
        Some(format!("the plan for {} is blocked", blocked.join(" and ")))
    } else {
        None
    }
}

/// Checks for updates and plans `items` (`source:id` keys), or every update "Update all" takes when `None`, allowing
/// the plans the root helper carries out to remove `allow_removals` (as the helper named them when it refused an
/// earlier try, D59), and keeps the plans for `update`.
#[tauri::command]
async fn plan_updates(
    backend: State<'_, Handle>,
    items: Option<Vec<String>>,
    allow_removals: Vec<String>,
) -> Result<UpdatesReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let review = {
            let _one_at_a_time = backend.checking.lock().unwrap_or_else(PoisonError::into_inner);
            match &items {
                Some(items) => housekeeper.plan_updates_allowing(&UpdateChoice::Only(items), &allow_removals),
                None => housekeeper.plan_updates_allowing(&UpdateChoice::All, &allow_removals),
            }
        };
        let steps: Vec<Step> = review
            .plans
            .iter()
            .flat_map(|planned| planned.plan.steps.clone())
            .collect();
        let root_helper = helper_problem(housekeeper, &steps);
        let refusal = update_refusal(&review);
        let number = backend.reviews().keep(Reviewed::Update(Box::new(review.clone())));
        Ok(UpdatesReview {
            review: number,
            updates: review,
            refusal,
            root_helper,
        })
    })
    .await
}

/// Queues the updates reviewed as `review`: one change per source, in the order planned.
#[tauri::command]
fn update(backend: State<'_, Handle>, review: u64) -> Result<Vec<Task>, String> {
    let Some(Reviewed::Update(review)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan the updates again".into());
    };
    if let Some(why) = update_refusal(&review) {
        return Err(format!("nothing was updated: {why}"));
    }
    let UpdateReview { check, plans, .. } = *review;
    plans
        .into_iter()
        .map(|planned| {
            let one = UpdateReview {
                check: check.clone(),
                plans: vec![planned],
                unmatched: Vec::new(),
                warnings: Vec::new(),
            };
            backend
                .changes
                .queue(Reviewed::Update(Box::new(one)), Leftovers::default())
        })
        .collect()
}

/// What is new in the update of the item `key` (`source:id`), from the last check, as plain text (D61).
#[tauri::command]
async fn release_notes(backend: State<'_, Handle>, key: String) -> Result<NotesLookup, String> {
    let backend = Arc::clone(&backend);
    blocking(move || Ok(backend.housekeeper()?.release_notes(&key))).await
}

/// Holding or releasing one item, for the user to review; carried out by `hold` with its number (D60).
#[derive(Serialize)]
struct HoldChangeReview {
    review: u64,
    #[serde(flatten)]
    hold: HoldReview,
    /// Why it cannot be carried out; `hold` refuses it.
    refusal: Option<String>,
    /// Why a step that needs root would fail here (the root helper cannot be reached).
    root_helper: Option<String>,
}

/// Plans holding the item `key` (`source:id`) at its version (`hold`) or releasing it, and keeps the plan for `hold`.
#[tauri::command]
async fn plan_hold(backend: State<'_, Handle>, key: String, hold: bool) -> Result<HoldChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let package = match housekeeper.show(&key) {
            Lookup::Found(details) => details.package,
            Lookup::Several(_) => return Err(format!("several installed items answer to {key}")),
            Lookup::NotFound => return Err("it is no longer installed".into()),
        };
        let review = housekeeper.plan_hold(&package, hold);
        let refusal = review.refusal();
        let root_helper = helper_problem(housekeeper, &review.plan.steps);
        let number = backend.reviews().keep(Reviewed::Hold(Box::new(review.clone())));
        Ok(HoldChangeReview {
            review: number,
            hold: review,
            refusal,
            root_helper,
        })
    })
    .await
}

/// Queues the hold or release reviewed as `review`.
#[tauri::command]
fn hold(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Hold(review)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan it again".into());
    };
    if let Some(why) = review.refusal() {
        return Err(format!("{} cannot be changed: {why}", review.package.display_name()));
    }
    backend.changes.queue(Reviewed::Hold(review), Leftovers::default())
}

/// The last stored storage result, or a fresh measurement (`fresh`), which also stores it (D67).
#[tauri::command]
async fn storage(backend: State<'_, Handle>, fresh: bool) -> Result<Option<Storage>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        if !fresh {
            return Ok(housekeeper.last_storage());
        }
        let scan = housekeeper.scan(&Selection::All);
        Ok(Some(housekeeper.storage(&scan, STORAGE_BUDGET)))
    })
    .await
}

/// The latest sign that the item `key` (`source:id`) was used (D74), or `None` when there is none.
#[tauri::command]
async fn last_sign(backend: State<'_, Handle>, key: String) -> Result<Option<LastSign>, String> {
    let backend = Arc::clone(&backend);
    blocking(move || Ok(backend.housekeeper()?.last_sign_of(&key))).await
}

/// What the Cleanup view lists, kept as a review so a change can name an item of it (D51).
#[derive(Serialize)]
struct LeftoversView {
    review: u64,
    removed: Removed,
}

/// The folders apps that are no longer installed left behind, measured (D68).
#[tauri::command]
async fn leftovers_found(backend: State<'_, Handle>) -> Result<LeftoversView, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let scan = housekeeper.scan(&Selection::All);
        let mut removed = housekeeper.find_removed(&scan);
        housekeeper.measure_removed(&mut removed, STORAGE_BUDGET);
        let review = backend.reviews().keep(Reviewed::LeftoversListed(removed.clone()));
        Ok(LeftoversView { review, removed })
    })
    .await
}

/// Queues moving the chosen folders (indexes into the `item`th app's `folders`) of the apps listed as `review` to the
/// Trash. Each folder is checked again just before it goes.
#[tauri::command]
fn clean_leftovers(backend: State<'_, Handle>, review: u64, item: usize, folders: Vec<usize>) -> Result<Task, String> {
    let (app, chosen) = {
        let reviews = backend.reviews();
        let Some(Reviewed::LeftoversListed(removed)) = reviews.peek(review) else {
            return Err("that list is no longer at hand; list them again".into());
        };
        let app = removed
            .items
            .get(item)
            .ok_or("there is no such app in the list")?
            .clone();
        let chosen = folders
            .iter()
            .map(|index| {
                app.folders
                    .get(*index)
                    .cloned()
                    .ok_or("there is no such folder in the list")
            })
            .collect::<Result<Vec<_>, _>>()?;
        (app, chosen)
    };
    if chosen.is_empty() {
        return Err("no folder is chosen".into());
    }
    backend.changes.queue(
        Reviewed::Leftovers(Box::new(app)),
        Leftovers {
            folders: chosen,
            shell_lines: Vec::new(),
        },
    )
}

/// The caches, measured (D69), and why the system tool's cannot be cleaned here.
#[derive(Serialize)]
struct CachesView {
    review: u64,
    caches: Caches,
    /// Why a cache the root helper cleans would fail here (the root helper cannot be reached).
    root_helper: Option<String>,
}

/// Every package manager's cache and the folders in the cache folders that nothing installed is named after, measured.
#[tauri::command]
async fn caches_found(backend: State<'_, Handle>) -> Result<CachesView, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let scan = housekeeper.scan(&Selection::All);
        let caches = housekeeper.caches(&scan, STORAGE_BUDGET);
        let root_helper = caches
            .entries
            .iter()
            .any(|cache| matches!(cache.clean, Clean::Tool { .. }))
            .then(|| housekeeper.root_helper_problem())
            .flatten();
        let review = backend.reviews().keep(Reviewed::CachesListed(caches.clone()));
        Ok(CachesView {
            review,
            caches,
            root_helper,
        })
    })
    .await
}

/// Queues cleaning the caches (indexes into the listing `review`): the system tool's own, each as one change, and
/// the folders in the home folder together as one. Each folder is checked again just before it goes.
#[tauri::command]
fn clean_caches(backend: State<'_, Handle>, review: u64, caches: Vec<usize>) -> Result<Vec<Task>, String> {
    let chosen = {
        let reviews = backend.reviews();
        let Some(Reviewed::CachesListed(listed)) = reviews.peek(review) else {
            return Err("that list is no longer at hand; list them again".into());
        };
        caches
            .iter()
            .map(|index| {
                listed
                    .entries
                    .get(*index)
                    .cloned()
                    .ok_or("there is no such cache in the list")
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    if chosen.is_empty() {
        return Err("no cache is chosen".into());
    }
    let needs_root = chosen.iter().any(|cache| matches!(cache.clean, Clean::Tool { .. }));
    if let Some(why) = needs_root
        .then(|| backend.housekeeper().map(Housekeeper::root_helper_problem))
        .transpose()?
        .flatten()
    {
        return Err(format!("the system's cache cannot be cleaned here: {why}"));
    }
    let (tools, folders): (Vec<_>, Vec<_>) = chosen
        .into_iter()
        .partition(|cache| matches!(cache.clean, Clean::Tool { .. }));
    let mut tasks = Vec::new();
    for tool in tools {
        tasks.push(
            backend
                .changes
                .queue(Reviewed::Caches(vec![tool]), Leftovers::default())?,
        );
    }
    if !folders.is_empty() {
        tasks.push(backend.changes.queue(Reviewed::Caches(folders), Leftovers::default())?);
    }
    Ok(tasks)
}

/// What the Cleanup view lists as orphans.
#[derive(Serialize)]
struct OrphansView {
    review: u64,
    orphans: Orphans,
    root_helper: Option<String>,
}

/// The packages nothing needs any more, as each package manager says (D70).
#[tauri::command]
async fn orphans_found(backend: State<'_, Handle>) -> Result<OrphansView, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let scan = housekeeper.scan(&Selection::All);
        let orphans = housekeeper.orphans(&scan);
        let steps: Vec<Step> = orphans
            .sets
            .iter()
            .flat_map(|set| set.plan.steps.iter().cloned())
            .collect();
        let root_helper = helper_problem(housekeeper, &steps);
        let review = backend.reviews().keep(Reviewed::OrphansListed(orphans.clone()));
        Ok(OrphansView {
            review,
            orphans,
            root_helper,
        })
    })
    .await
}

/// Queues removing the orphans of `source` as listed in `review`; planned again just before it starts.
#[tauri::command]
fn remove_orphans(backend: State<'_, Handle>, review: u64, source: String) -> Result<Task, String> {
    let set = {
        let reviews = backend.reviews();
        let Some(Reviewed::OrphansListed(listed)) = reviews.peek(review) else {
            return Err("that list is no longer at hand; list them again".into());
        };
        listed
            .sets
            .iter()
            .find(|set| set.source.as_str() == source)
            .ok_or("that source lists no orphans")?
            .clone()
    };
    if let Some(why) = set.plan.blockers.first() {
        return Err(format!("{} cannot be removed: {why}", set.label));
    }
    if let Some(why) = helper_problem(backend.housekeeper()?, &set.plan.steps) {
        return Err(why);
    }
    backend
        .changes
        .queue(Reviewed::Orphans(Box::new(set)), Leftovers::default())
}

/// What starts at login, and what owns each (D71).
#[tauri::command]
async fn startup(backend: State<'_, Handle>) -> Result<Startup, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        Ok(housekeeper.startup(&housekeeper.scan(&Selection::All)))
    })
    .await
}

/// Which app opens each kind of file and link (D71).
#[tauri::command]
async fn defaults(backend: State<'_, Handle>) -> Result<Defaults, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        Ok(housekeeper.defaults(&housekeeper.scan(&Selection::All)))
    })
    .await
}

/// Turning something that starts at login on or off, for the user to review; carried out by `change_startup`.
#[derive(Serialize)]
struct StartupChangeReview {
    review: u64,
    #[serde(flatten)]
    plan: StartupReview,
    refusal: Option<String>,
}

/// Plans turning the entry `id` (as `startup` lists it) on or off (D72), and keeps the plan for `change_startup`.
#[tauri::command]
async fn plan_startup(backend: State<'_, Handle>, id: String, enable: bool) -> Result<StartupChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let plan = backend.housekeeper()?.plan_startup(&id, enable)?;
        let refusal = plan.refusal();
        let review = backend.reviews().keep(Reviewed::Startup(Box::new(plan.clone())));
        Ok(StartupChangeReview { review, plan, refusal })
    })
    .await
}

/// Queues the change to what starts at login reviewed as `review`.
#[tauri::command]
fn change_startup(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Startup(review)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan it again".into());
    };
    if let Some(why) = review.refusal() {
        return Err(format!("{} cannot be changed: {why}", review.entry.name));
    }
    backend.changes.queue(Reviewed::Startup(review), Leftovers::default())
}

/// Choosing the app that opens a type, for the user to review; carried out by `change_default`.
#[derive(Serialize)]
struct DefaultChangeReview {
    review: u64,
    #[serde(flatten)]
    plan: DefaultReview,
    refusal: Option<String>,
}

/// Plans making `app` (a desktop entry ID) the app that opens `mime` (D72), and keeps the plan for `change_default`.
#[tauri::command]
async fn plan_default(backend: State<'_, Handle>, mime: String, app: String) -> Result<DefaultChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let scan = housekeeper.scan(&Selection::All);
        let plan = housekeeper.plan_default(&scan, &mime, &app);
        let refusal = plan.refusal();
        let review = backend.reviews().keep(Reviewed::Defaults(Box::new(plan.clone())));
        Ok(DefaultChangeReview { review, plan, refusal })
    })
    .await
}

/// Queues the choice of app reviewed as `review`.
#[tauri::command]
fn change_default(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Defaults(review)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan it again".into());
    };
    if let Some(why) = review.refusal() {
        return Err(format!("{} cannot be changed: {why}", review.mime));
    }
    backend.changes.queue(Reviewed::Defaults(review), Leftovers::default())
}

/// What the startup files set and the fixes suggested for it, for the Environment view.
#[derive(Serialize)]
struct EnvironmentView {
    environment: Environment,
    suggestions: Suggestions,
}

/// Every variable, `PATH` change and alias the startup files set, each shell's `PATH` and the running session's
/// (D62, D64), and the suggested fixes, each planned (D64). Reads the files and every source; runs none of them.
#[tauri::command]
async fn environment(backend: State<'_, Handle>) -> Result<EnvironmentView, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        Ok(EnvironmentView {
            environment: housekeeper.environment(),
            suggestions: housekeeper.suggestions(),
        })
    })
    .await
}

/// What runs for `command`: its aliases, and every program of that name on the `PATH` with who installed it (D64).
#[tauri::command]
async fn which(backend: State<'_, Handle>, command: String) -> Result<Which, String> {
    let backend = Arc::clone(&backend);
    blocking(move || Ok(backend.housekeeper()?.which(&command))).await
}

/// A change to the startup files, for the user to review; carried out by `change_environment` with its number (D63).
#[derive(Serialize)]
struct EnvChangeReview {
    review: u64,
    #[serde(flatten)]
    plan: EnvReview,
    /// Why it cannot be carried out; `change_environment` refuses it.
    refusal: Option<String>,
}

/// Keeps `plan` for `change_environment` and gives its review.
fn keep_environment_change(backend: &Backend, plan: EnvReview) -> EnvChangeReview {
    let refusal = plan.refusal();
    let review = backend.reviews().keep(Reviewed::Environment(Box::new(plan.clone())));
    EnvChangeReview { review, plan, refusal }
}

/// Plans `change` (a variable, an alias or a `PATH` folder set, moved or taken out) and keeps the plan.
#[tauri::command]
async fn plan_environment_change(backend: State<'_, Handle>, change: EnvChange) -> Result<EnvChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let plan = backend.housekeeper()?.plan_environment_change(change);
        Ok(keep_environment_change(&backend, plan))
    })
    .await
}

/// Plans the suggested fix `id` from the startup files as they are now, and keeps the plan.
#[tauri::command]
async fn plan_fix(backend: State<'_, Handle>, id: String) -> Result<EnvChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let suggestion = backend
            .housekeeper()?
            .suggestions()
            .suggestions
            .into_iter()
            .find(|suggestion| suggestion.id == id)
            .ok_or("the startup files changed, and this fix is no longer suggested")?;
        Ok(keep_environment_change(&backend, suggestion.review))
    })
    .await
}

/// Queues the change to the startup files reviewed as `review`.
#[tauri::command]
fn change_environment(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Environment(plan)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan the change again".into());
    };
    if let Some(why) = plan.refusal() {
        return Err(format!("the startup files cannot be changed: {why}"));
    }
    backend.changes.queue(Reviewed::Environment(plan), Leftovers::default())
}

/// Undoing a change from the history, for the user to review; carried out by `undo` with its number (D63).
#[derive(Serialize)]
struct UndoChangeReview {
    review: u64,
    #[serde(flatten)]
    undo: UndoReview,
    /// Why it cannot be carried out; `undo` refuses it.
    refusal: Option<String>,
}

/// Plans undoing the change `number` of the history (1 the oldest), and keeps the plan for `undo`.
#[tauri::command]
async fn plan_undo(backend: State<'_, Handle>, number: usize) -> Result<UndoChangeReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let undo = backend.housekeeper()?.plan_undo(Some(number))?;
        let refusal = undo.refusal();
        let review = backend.reviews().keep(Reviewed::Undo(Box::new(undo.clone())));
        Ok(UndoChangeReview { review, undo, refusal })
    })
    .await
}

/// Queues the undo reviewed as `review`.
#[tauri::command]
fn undo(backend: State<'_, Handle>, review: u64) -> Result<Task, String> {
    let Some(Reviewed::Undo(undo)) = backend.reviews().take(review) else {
        return Err("that review is no longer at hand; plan the undo again".into());
    };
    if let Some(why) = undo.refusal() {
        return Err(format!("change {} cannot be undone: {why}", undo.number));
    }
    backend.changes.queue(Reviewed::Undo(undo), Leftovers::default())
}

/// Inspects the `index`th file the finished update `task` downloaded, as the newer build of the package it replaces
/// (D61), and keeps its install plan for `install`.
#[tauri::command]
async fn inspect_download(backend: State<'_, Handle>, task: u64, index: usize) -> Result<FileReview, String> {
    let backend = Arc::clone(&backend);
    blocking(move || {
        let housekeeper = backend.housekeeper()?;
        let (source, after) = backend.changes.downloaded(task, index)?;
        let old = match housekeeper.show(&format!("{source}:{}", after.replacing)) {
            Lookup::Found(details) => details.package,
            _ => return Err(format!("{} is no longer installed", after.replacing)),
        };
        let inspection = housekeeper
            .inspect_replacing(&after.file, &old)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{} is no installer format Housekeeper knows", after.file.display()))?;
        Ok(keep_inspection(&backend, housekeeper, inspection))
    })
    .await
}

/// Starts the app again from what the finished install `task` put in place, and ends this process (D80). The page
/// asks once Housekeeper installed a new version of itself; which file starts is decided here, from the task's record.
#[tauri::command]
fn restart_app(app: AppHandle, backend: State<'_, Handle>, task: u64) -> Result<(), String> {
    let installed_as = backend.changes.installed_appimage(task)?;
    let exe = std::env::current_exe().map_err(|e| format!("could not tell which file is running: {e}"))?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let program = restart::program(&exe, appimage.as_deref(), installed_as.as_deref());
    restart::relaunch(&program).map_err(|e| format!("could not start {}: {e}", program.display()))?;
    app.exit(0);
    Ok(())
}

/// The environment variable that makes the app check itself (see [`smoke_report`]).
const SMOKE_VAR: &str = "HOUSEKEEPER_SMOKE";

/// Whether the app was started to check itself: the page then calls every command that only reads, and reports.
#[tauri::command]
fn smoke_mode() -> bool {
    std::env::var_os(SMOKE_VAR).is_some_and(|value| !value.is_empty())
}

/// Ends a self-check (CI's, `scripts/test-appimage.sh`): prints what the page called and what failed, and exits 0 when
/// nothing failed and 1 otherwise. Refused when the app was not started to check itself.
#[tauri::command]
fn smoke_report(checked: usize, failures: Vec<String>) -> Result<(), String> {
    if !smoke_mode() {
        return Err(format!("{SMOKE_VAR} is not set"));
    }
    if failures.is_empty() {
        println!("SMOKE OK: {checked} commands answered");
        std::process::exit(0);
    }
    println!("SMOKE FAILED: {} of {checked} commands:", failures.len());
    for failure in &failures {
        println!("  {failure}");
    }
    std::process::exit(1);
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
    /// What each source's updater can do: "Update all", holds, update sources.
    updaters: Vec<UpdaterInfo>,
    /// Why steps that need root cannot run here; `None` when they can.
    root_helper: Option<String>,
    files: KeptFiles,
    /// The user's home folder, which the page shows paths from as `~`.
    home: String,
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
            updaters: housekeeper.updaters(),
            root_helper: housekeeper.root_helper_problem(),
            files: housekeeper.kept_files(),
            home: backend.home.clone(),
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
    let home = host.home().to_string_lossy().into_owned();
    let housekeeper = housekeeper_platform::detect(&host)
        .map(|platform| Housekeeper::new(platform, host))
        .map_err(|e| e.to_string());
    let (changes, line) = Changes::new();
    let backend: Handle = Arc::new(Backend {
        housekeeper,
        scanning: Mutex::new(()),
        checking: Mutex::new(()),
        reviews: Mutex::new(Reviews::default()),
        changes,
        home,
        opened: Mutex::new(None),
    });
    if let Ok(cwd) = std::env::current_dir() {
        backend.open(&opened::files_from(std::env::args().skip(1), &cwd));
    }
    // Started by an app that is restarting: the window is that one's until it has ended.
    restart::wait_for_previous();
    // Another window may be open already: it then takes this process's files, and this one ends before showing anything.
    let _instance = match instance::claim(&backend) {
        instance::Claim::HandedOver(status) => std::process::exit(status),
        instance::Claim::First(app) => app,
    };
    // Files of updates downloaded by an earlier run and never installed.
    if let Ok(housekeeper) = backend.housekeeper() {
        housekeeper.clear_downloads();
    }
    tauri::Builder::default()
        .manage(Arc::clone(&backend))
        .setup(move |app| {
            let app = app.handle().clone();
            instance::window_ready(&app);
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
            take_opened_file,
            install,
            plan_icon,
            change_icon,
            tasks,
            cancel_task,
            history,
            about,
            smoke_mode,
            smoke_report,
            icons,
            last_update_check,
            check_updates,
            check_own_update,
            plan_updates,
            update,
            release_notes,
            plan_hold,
            hold,
            inspect_download,
            restart_app,
            environment,
            which,
            plan_environment_change,
            plan_fix,
            change_environment,
            plan_undo,
            undo,
            storage,
            last_sign,
            leftovers_found,
            clean_leftovers,
            caches_found,
            clean_caches,
            orphans_found,
            remove_orphans,
            startup,
            defaults,
            plan_startup,
            change_startup,
            plan_default,
            change_default
        ])
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests {
    /// The window may call a command only when `build.rs` declares it and the capability allows it; one missing from
    /// either fails in the running app ("Command … not allowed by ACL"), which no other test sees.
    #[test]
    fn every_command_the_window_can_call_is_allowed_by_its_capability() {
        let source = include_str!("main.rs");
        let handler = source
            .split("generate_handler![")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .expect("the handler list");
        let commands: Vec<&str> = handler
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        assert!(commands.len() > 40, "the list was read: {commands:?}");
        let manifest = include_str!("../build.rs");
        let capability = include_str!("../capabilities/default.json");
        for command in commands {
            assert!(
                manifest.contains(&format!("\"{command}\"")),
                "{command} is not in build.rs"
            );
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(
                capability.contains(&permission),
                "{command} is not allowed in capabilities/default.json"
            );
        }
    }
}
