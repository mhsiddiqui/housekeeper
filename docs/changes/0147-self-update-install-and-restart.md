# 0147: Install and restart when Housekeeper updates itself

- **Date:** 2026-12-14
- **Branch / PR:** `feat/self-update-install-and-restart`
- **Commits:** see the pull request

## What changed
- **Downloads go to a folder of Housekeeper's own**, `$XDG_CACHE_HOME/housekeeper/downloads` (`Host::update_downloads`),
  not `~/Downloads`: Housekeeper's own update (`own.rs`) and an AppImage's (`appimage.rs`).
- **The file is removed once installed.** `Housekeeper::install` removes the inspected file when the install was done
  and the file is in that folder (`discard_download`). A file the user chose elsewhere stays; an install that failed
  keeps its file, so another try needs no new download. The desktop app empties the folder when it starts
  (`Housekeeper::clear_downloads`), which removes what a run closed between download and install left.
- **Install and restart** (desktop): for Housekeeper's own update the install review opens by itself when the download
  is done (as since 0139), its button says "Install and restart", and the window then stays on the install: waiting,
  installing (a note that the system may ask for a password), and "Installed", after which the app starts the new
  version by itself and ends (`restart_app`, `restart.rs`; D81). If another change is still running it waits, with a
  "Restart now" button. A failed install says why in the window. `Task` gains `own` (the update is Housekeeper's).
- Any other install of Housekeeper that finishes (Install from file) shows a toast with "Restart now" instead of "Close
  it and open it again".
- Text: the update review and the Updates banner say the file is removed and Housekeeper starts again.
- **Docs:** D81 (new), D61 and D76 point at it.

## Why
Reported: the downloaded package stayed in Downloads, and after the install the app asked to be closed and opened by
hand. It should install after the download, ask "install and restart" in a window like other applications do, and leave
no file behind.

## How it was verified
- `cargo test -p housekeeper-core carry` (3 new tests: a downloaded file goes once installed and one the user chose
  stays; a failed install keeps its file; `clear_downloads` empties its folder and nothing else),
  `cargo test -p housekeeper-linux` (the plan tests now expect the new folder; 267 passed).
- Desktop: `cargo test` in `src-tauri` (the AppImage an install put in place is read from the task's record;
  `restart::program` for a package replaced under the running file and for an AppImage; a process waiting to be
  collected is not running), `npx tsc --noEmit`, `npm test`.
- The restart handover, with the debug desktop binary under Xvfb and a private D-Bus session: a second process started
  with no variable ended at once (it handed over to the first, as before); one started with
  `HOUSEKEEPER_RESTARTED_FROM=<first's pid>` stayed running while the first was alive and, once the first was killed,
  kept running as the new window.
- `cargo fmt --check`, `rustfmt --check` on the sources and tools, `clippy -D warnings`, `cargo test --workspace
  --all-features`, `cargo doc` with warnings denied; in `src-tauri` `fmt`, `clippy`, `test` (12 passed).
- Not run: installing a real new release. There is none newer than the installed version to download, and the install
  needs the root helper, so the whole path (download, review, helper install, restart) was not seen end to end.

## Known limits and follow-ups
- The restart waits for the old process to end (up to 20 s, then it carries on and, if the old window is still
  there, hands over to it). A window that hangs on closing would stop the restart.
- A file `housekeeper update` downloads is in the same folder. The CLI installs it right after, but a desktop app started
  in between would empty it.
- A failed install keeps its file until the app starts again or an install succeeds.
