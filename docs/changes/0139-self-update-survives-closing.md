# 0139: An update that only downloaded its file is not done

- **Date:** 2026-12-12
- **Branch / PR:** `fix/self-update-lost-on-close`
- **Commits:** see the pull request

## What changed
- `Housekeeper::update` (core, `carry.rs`) no longer takes an update out of the stored last check when the update
  only downloaded a file that still waits for its install review (`UpdatePlan::installs`): Housekeeper's own update,
  and an AppImage's. `installed_by_the_steps` decides which updates are done.
- `Housekeeper::install` takes the update of the package a file replaced (`Inspection::replacing`) out of the stored
  check once that install is done (`forget_replaced`, `forget_where` in `update.rs`).
- Desktop app: when an update's download finishes and it has exactly one file to install, the install review opens at
  once instead of a toast that pointed at Activity. Several files still wait in Activity ("Review install…").

## Why
Reported: "it shows the update, I click install, it installs, but after closing and opening Housekeeper it shows the old
version." The journal and apt log of the machine it was seen on show what happened on 2026-12-10: the update task
(download only) ended at 23:41:11; the app was closed and started again at 23:41:25, 23:41:56 and 23:42:59; the
`apt-get install` of the new package ran at 23:43:13. Updating Housekeeper is two steps (download, then an install review
offered in Activity, D61), the first one removed the update from the stored check, and the second existed only in the
running window's task list. Closing the window between them left version 0.8.0 installed and nothing offering the
update.

## How it was verified
- `cargo test -p housekeeper-core carry`: 14 passed, 2 new. With the fix reverted at the install call site the new
  install test fails (`left: ["app", "other"]`, `right: ["other"]`).
- `npx tsc --noEmit`, `npm test` (132 passed).

## Known limits and follow-ups
- The `update()` call site (which updates it forgets) has no test through the whole job: only `installed_by_the_steps`,
  which it uses, is tested, because a download needs a stub with web access.
- The page change (the review opening by itself) was not seen on screen: a real update needs the root helper and a
  newer release than the one installed.
- Installing any file that replaces a package with an offered update also stops offering it, even a file older than the
  offered version; the next check offers it again.
- The two steps remain two steps: after closing the app between them the downloaded file stays in Downloads and the
  update is offered again, and downloading it again gives a numbered copy.
