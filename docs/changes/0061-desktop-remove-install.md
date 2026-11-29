# 0061: Remove and install from the desktop app, with Activity and History

- **Date:** 2026-11-29
- **Branch / PR:** `feat/desktop-remove-install`, #51
- **Plan chunks:** 6.2 (see [plan](../planning/plan.md)); removal was added to 6.2 at the owner's request
- **Commits:** `b29c4af`, `2e73537`, `fa056e4`, and the commit list

## What changed
- **Removing an item:**
  - The details drawer has a "Remove…" button. It opens a review built by the backend's `plan_removal`, which uses
    `Housekeeper::show`, then `measure_leftovers`.
  - The review shows how the item is removed (the tier), each step and who runs it ("You", or "Administrator (asks
    for your password)"), the simulation, blockers, whether a restart is needed, and what needs the item. It also
    shows its files, and the leftover folders as checkboxes, ticked when D38 preselects them. Shell lines are listed
    read-only.
  - "Remove" is disabled with the reason when the plan is blocked, empty or missing.
- **Install from file:**
  - A drop zone, fed by Tauri's own drag-and-drop events.
  - The installer files in the user's download folder, listed by the backend's `downloads`.
  - Picking or dropping a file shows its review from `inspect_file`: format, source, package, path, SHA-256, whether
    it fits, the plan (steps, what it replaces, simulation, cautions, blockers) and warnings.
  - "Install" is disabled with the reason when `Inspection::refusal` says so.
- **Activity view:**
  - Each change and its state: waiting its turn, checking the plan again, waiting for a named program holding a
    package manager's lock, running, finished (each step's outcome), refused because the system changed, or
    cancelled.
  - A change that has not started can be cancelled.
  - The sidebar shows a badge with the number of active changes.
  - When a change ends, the Library scans again and the Downloads list is read again.
- **History view:** `history.jsonl`, newest first, each entry's steps expandable.
- **Backend** (`src-tauri/src/main.rs`, new `changes.rs`; decision D51, new):
  - Commands `plan_removal`, `remove`, `downloads`, `inspect_file`, `install`, `tasks`, `cancel_task` and `history`,
    each allowed by name in the capability, plus a `task` event.
  - Reviews are kept in the backend by number (the last 32) and are single-use. `remove` takes a number and the
    indexes of the ticked leftovers; `install` takes a number.
  - One worker thread runs changes in order. Each is checked again with `still_as_reviewed` or `still_as_inspected`,
    then carried out by `Housekeeper::remove` or `install`.
- **Core:**
  - `Platform::download_dir`, returning `None` by default.
  - `Housekeeper::downloaded_installers` lists the files directly in that folder that the platform recognises, newest
    first, without inspecting them.
  - New type `Downloaded`.
- **Linux:** `xdg::download_dir` returns `XDG_DOWNLOAD_DIR` from `$XDG_CONFIG_HOME/user-dirs.dirs` (`$HOME/…` or an
  absolute path; `$HOME` alone turns it off), or else `~/Downloads` when it exists.
- **Page:**
  - New `changes.ts` holds the logic: step descriptions, task state text, merging task events (a state never goes
    back), the badge count, history order and leftover size text. Tests are in `changes.test.ts`.
  - New components: `Plan.tsx`, `RemoveModal.tsx`, `Install.tsx`, `Activity.tsx`, `History.tsx`, `Toasts.tsx`.
- **Docs:**
  - Architecture: a "The desktop app" section, D51, and the `Platform` row.
  - Plan 6.2 now includes removal. AGENTS.md (D1–D51), CHANGELOG and README are updated.

## Why
Plan 6.2 is installing from a file, Activity and History. Removal had no chunk in Phase 6, though v1 is "see every
app, remove it the right way, install downloaded files", so it was added here. The page is a web page (D9), so it
never sends a plan or a command: it names a review the backend made (D51).

Tauri's dialog plugin, for a file chooser, was tried and dropped. It pulls Tauri back to 2.12, which brings in the
unmaintained `proc-macro-error`, and `cargo deny` refuses it. The Downloads list takes its place. No new dependencies.

## How it was verified
- Root workspace:
  - `cargo fmt --all --check` and the `rustfmt --check` of sources and tools: clean.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
  - `cargo test --workspace --all-features`: all pass, including the new
    `inspect::tests::{lists_only_installer_files_in_downloads_newest_first, no_download_folder_lists_nothing}` and
    `xdg::tests::download_folder_follows_user_dirs_and_falls_back_to_downloads`.
  - `cargo doc` with `-D warnings`: clean.
- Desktop:
  - `npm run build`, and `npm test` (25 tests).
  - In `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test
    --locked`. The latter covers `changes::tests::{a_review_is_carried_out_once_and_old_ones_are_forgotten,
    only_a_change_that_has_not_started_can_be_cancelled}`.
  - `npm run tauri -- build --no-bundle -- --locked`: built.
  - The lock files did not change. `cargo deny check` passed on both: `advisories ok, bans ok, licenses ok, sources
    ok`.
- End to end, with the release binary under Xvfb and `HOME` and the XDG folders pointed at a throwaway folder, so
  nothing of the real user's changed:
  - The Downloads list showed a `.deb` and a test AppImage, newest first.
  - The `.deb`'s review showed apt as administrator, "Replaces version 0.0.20 installed now", and the caution that
    nothing would change. It was not installed.
  - Installing the AppImage showed a toast, and Activity showed all three steps done. The file was in
    `~/Applications` and the menu entry was written.
  - The Library rescanned and showed it. "Remove…" planned the format's convention (both files to the Trash), and
    "Remove" moved both to `~/.local/share/Trash/files`.
  - History listed the install and the removal, both done, and `history.jsonl` held them.
  - A second install left the Downloads list with only the `.deb`.
- Earlier, the page was checked in headless Chromium with the strict CSP and a fake backend. That covered every task
  state, cancel, the refused and blocked reviews, the drag highlight, and focus handling in the removal window.

## Known limits and follow-ups
- **Not tried end to end:**
  - Steps that need root (pkexec and the root helper). They need the installed helper, which a source build does not
    have, and they would change the real system. They are the same core code the CLI uses, which CI tests by removing
    Housekeeper's own package on every distribution.
  - Real drag and drop, which Xvfb cannot produce.
  - Waiting for a held package-manager lock.
- **No file chooser** (see Why). A file outside Downloads has to be dropped on the window.
- **One change at a time:** changes run one at a time, even for different package managers (D51).
- **Activity forgets on restart:** it lists only what was asked since the app started. History keeps everything.
