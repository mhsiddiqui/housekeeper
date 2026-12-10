//! One window at a time. The desktop starts the app again for every "Open with" on an installer; the second process
//! hands its files to the first, which shows them, and ends. It is GLib's own `GApplication` (GTK, which the window
//! already uses, brings it), so it needs no new dependency: the first process owns the app's name on the session bus and
//! later ones reach it there. Without a session bus every process is the first and each opens its own window.

use std::path::PathBuf;
use std::sync::OnceLock;

use gtk::gio::{self, prelude::*};
use tauri::{AppHandle, Emitter, Manager};

use crate::Handle;

/// The running window, once it exists: a file that arrives is announced to its page and the window is raised.
static WINDOW: OnceLock<AppHandle> = OnceLock::new();

/// What this process is.
pub enum Claim {
    /// Another process already shows the window and now has the files this one was started with; exit with this status.
    HandedOver(i32),
    /// The first process: keep the value alive for as long as the window runs, so later ones can reach it.
    First(Option<gio::Application>),
}

/// Finds out whether a window is already open. When it is, the files named on the command line go to it.
pub fn claim(backend: &Handle) -> Claim {
    let app = gio::Application::new(
        Some("io.github.mhsiddiqui.housekeeper"),
        gio::ApplicationFlags::HANDLES_OPEN,
    );
    if app.register(None::<&gio::Cancellable>).is_err() {
        return Claim::First(None);
    }
    if app.is_remote() {
        let args: Vec<String> = std::env::args().collect();
        let status = app.run_with_args(&args);
        return Claim::HandedOver(i32::from(status));
    }
    let for_open = Handle::clone(backend);
    app.connect_open(move |_, files, _| {
        let paths: Vec<PathBuf> = files.iter().filter_map(|file| file.path()).collect();
        for_open.open(&paths);
        announce();
    });
    app.connect_activate(|_| announce());
    Claim::First(Some(app))
}

/// Tells the running window's page a file may be waiting, and brings the window forward.
fn announce() {
    let Some(handle) = WINDOW.get() else { return };
    let _ = handle.emit("open-file", ());
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Records the window, so that files arriving from now on reach its page.
pub fn window_ready(handle: &AppHandle) {
    let _ = WINDOW.set(handle.clone());
}
