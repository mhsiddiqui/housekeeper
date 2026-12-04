# 0088: Updates and holds in the desktop app

- **Date:** 2026-12-04
- **Branch / PR:** `feat/desktop-updates`, #78
- **Plan chunks:** 7.10 (see [plan](../planning/plan.md))
- **Commits:** `d5fce67`, and the commit list

## What changed
The desktop app gets an Updates view, holds in an item's details, and the install of new AppImage builds from
Activity.

- **Core:**
  - `check_updates` is split. `check_sources(wanted)` checks the sources picked and stores nothing;
    `check_updates` checks them all and stores the result as before.
  - `plan_updates` plans from a check (`plan_from`).
  - `updates_still_as_reviewed` checks again only the sources of the review, and does not store that check over the
    last full one.
  - `Housekeeper::update` takes its updates out of the stored last check once it is done (`forget_updates`); each
    source's count is updated with them.
  - `Housekeeper::updaters()` gives each source's `UpdaterInfo`: whether "Update all" takes it, whether its tool keeps
    holds, whether it takes an update source.
- **Desktop backend (`src-tauri`):** new commands, each allowed in `capabilities/default.json` and listed in
  `build.rs`:
  - `last_update_check` and `check_updates`. Checks, and the check inside planning, run one at a time.
  - `plan_updates(items)` (`null` for "Update all") keeps the `UpdateReview` and answers with a refusal, as the CLI
    gives it, and the root helper's state.
  - `update(review)` queues one change per source, each with that source's plan alone.
  - `release_notes(key)`.
  - `plan_hold(key, hold)` and `hold(review)`.
  - `inspect_download(task, index)` inspects a file a finished update downloaded with `inspect_replacing`, and keeps
    its install review.
  - `about` lists the `updaters`.
  - Change queue:
    - `Reviewed::Update` and `Reviewed::Hold` are checked again with `updates_still_as_reviewed` and
      `hold_still_as_reviewed`, then run by `update` and `hold`.
    - A task carries its update's `installs`; `Changes::downloaded` gives one only after the update is done.
    - An update task is named after its item when there is one, else "Source (N updates)".
  - `inspect_file` and `inspect_download` share `keep_inspection`.
- **Page:**
  - **Updates view** (`Updates.tsx`, new sidebar item with the number of updates):
    - Shows the last check at start and "Check now".
    - The updates are grouped by source, with each source's data age or failure and "updated only when chosen" for
      sources "Update all" leaves out.
    - Each row has a check box, "What's new" and "Update…"; the toolbar has "Update chosen (N)…" and
      "Update all (N)…".
  - **What's new** shows the notes as preformatted plain text, saying where they come from.
  - **Update review** (`UpdateModal.tsx`): each source's updates, steps, what its package manager says they take,
    blockers, cautions, restart, and the files it will install afterwards. "Install N updates" queues them.
  - **Activity:**
    - A finished update that downloaded a file offers "Review install…", which opens that file's install review
      (`DownloadModal`, reusing the Install view's review card).
    - The offer goes once its install is queued or done (`downloadsToInstall`).
    - A toast says when such a download is ready.
  - **Item details:** "Hold at this version…" or "Release hold…" when the item's tool keeps holds, with a review
    (`HoldModal.tsx`).
  - **History:** shows an update's version changes.
  - **Help and first-run setup:** no longer say Housekeeper makes no network connections.
  - **New module** `updates.ts` (grouping, "Update all" keys, report text).
- **Docs:** plan 7.10 ✅ and a new 7.11; D57 and D59 gain what 7.10 changed and the owner's choice for 7.11; the
  architecture's desktop section describes the Updates view; README (desktop app, privacy, roadmap) and CHANGELOG.

## Why
Plan chunk 7.10: updates and holds could only be used from the command line.

Decisions taken while building it:

- **No check at start.** A check reaches the network and can take minutes (apt fetches its lists), so the app shows the
  stored one and checks only when asked (D57).
- **One change per source.** Activity follows one change at a time, and each is checked again just before it runs.
  Checking again used to check every source, so it now checks only the sources reviewed; the CLI gains this too.
- **Done updates leave the stored check**, so neither the app nor `housekeeper updates --last` offers what was just
  installed before the next check.
- **A downloaded build waits for its own review in Activity** (D61): it is installed only after its install plan has
  been shown, as `housekeeper update` does on a terminal.
- **The Tumbleweed question from 7.4** (a `zypper dup` that now removes packages is refused): the owner chose
  "accept on a second run", in its own chunk, 7.11. The helper will report which packages it would remove, and the
  same update can run again allowing just those.

## How it was verified
- **Checks:**
  - `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
    `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
    `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check` (both
    workspaces): clean, all pass (96 core and 240 Linux tests).
  - The desktop crate's `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` (3 tests)
    pass, as do `npx tsc --noEmit -p .` and `npm test` (48 tests).
- **New tests:**
  - **core:** checking a review again keeps the stored full check, and `updaters` says which sources "Update all"
    takes; a done update is gone from the stored check, with its source's count at 0.
  - **desktop backend:** a download is offered for install only after its update is done, and only by its index.
  - **page:** grouping by source without empty sources, "Update all" keys, chosen keys dropped when a new check no
    longer lists them, report text, version text; downloads offered until their install is queued or done.
- **The release build (`npm run tauri build -- --no-bundle`), on this machine:**
  - **Set-up:** run under Xvfb with a separate home (`/tmp/hk-home`, no other `XDG_` variables), driven with xdotool,
    with screenshots taken. An old Pinta build (the 2026-11-02 one) was installed into that home's `~/Applications`
    with `housekeeper install`.
  - **The first opening:** the setup dialog's Privacy line still said "No network connections", now changed. Updates
    first said "Command last_update_check not allowed by ACL": the commands were missing from the capability, now
    added.
  - **Check now:** 209 updates. 201 Debian packages ("against data from just now", security fixes marked), 7 snaps,
    and Pinta under AppImage ("updated only when chosen").
  - **What's new:**
    - binutils showed `apt-get changelog`'s entry for 2.46-3ubuntu2.1 as plain text.
    - Pinta said its package manager keeps no release notes.
    - The source's backquotes were shown raw, and now show as code.
  - **Pinta's "Update…":** one step, "Download … to /tmp/hk-home/Downloads/…, checked against the SHA-256 the
    GitHub release gives", and the install that follows. "Install 1 update" queued it.
    - Activity showed it done, with "Review install…" and a toast. The badge went from 209 to 208.
  - **Review install:** the AppImage review card, with the old file, its menu entry and its icon folder going to the
    Trash first, the new file moved into the same place, and the caution naming the replaced copy. "Install" ran all
    eight steps.
    - `~/Applications` then held the new build (SHA-1 `0e40af91…`); the Trash held the old file, entry and icons;
      `~/Downloads` was empty.
    - The menu entry starts the new file.
  - **Found in that run, fixed and run again** after putting the old file back:
    - The task, once "AppImage (1 update)", is named "Pinta".
    - "Review install…" stayed after the install, and now goes once it is installed.
    - At start, Updates showed the stored check ("Checked 4 minutes ago", 208, without Pinta); "Check now" found
      Pinta again.
  - **History:** "Updated · AppImage" with `Pinta 3.1.2 → 3.1.2@2026-12-03_1796288121`, and "Installed · Pinta".
  - **"Update all (208)…":**
    - The review listed both plans: Debian packages with `apt-get --simulate install --only-upgrade`'s extra
      installs (the new kernel's packages) and its one removal, and Snap with one `snap refresh` through the root
      helper.
    - Cancelled: nothing was updated on this machine.
  - **Hold:** ArtCraft Launcher's details showed "Hold at this version…"; its review showed `apt-mark hold
    artcraft-launcher` through the root helper. Cancelled.

## Known limits and follow-ups
- **Updates the root helper refuses** because they would now remove packages (Tumbleweed's `zypper dup`) are still
  refused; 7.11.
- **A long list** (hundreds of system updates) has no filter or collapsing; the sources come one after another.
- **No progress while checking:** the check reports nothing until every source has answered.
- **An update source** (`housekeeper update-source`) can only be set from the command line.
