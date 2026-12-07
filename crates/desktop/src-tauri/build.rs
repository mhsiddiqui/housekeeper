//! Generates Tauri's context, and permissions for exactly the app's own commands, so the window's capability
//! (`capabilities/default.json`) has to name each command it may call.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "last_scan",
        "scan",
        "plan_removal",
        "remove",
        "choose_file",
        "inspect_file",
        "install",
        "plan_icon",
        "change_icon",
        "tasks",
        "cancel_task",
        "history",
        "about",
        "icons",
        "last_update_check",
        "check_updates",
        "plan_updates",
        "update",
        "release_notes",
        "plan_hold",
        "hold",
        "inspect_download",
        "environment",
        "which",
        "plan_environment_change",
        "plan_fix",
        "change_environment",
        "plan_undo",
        "undo",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
