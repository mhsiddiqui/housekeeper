# 0136: One Activity view instead of Activity and History

- **Date:** 2026-12-10
- **Branch / PR:** `feat/merge-activity-and-history`
- **Commits:** see the pull request

## What changed
- Desktop app: the History view is gone from the sidebar; Activity holds both. It lists **Now** (changes that are
  queued, running, waiting, cancelled or refused, one whose history entry could not be written, and a finished update
  that still offers its download's install review or "Update again, allowing this…"), then **Past changes**: the
  saved history, newest first, with each change's steps, versions and Undo.
- A finished change is its history entry and is listed once, below (`tasksShownNow`, `entriesNotInTasks` in
  `changes.ts`); a finished update that still offers something to do stays under Now, and its entry is left out of
  Past changes until then.
- `History.tsx` now exports `PastChanges` (the list, without its own page); `Activity` renders it. The "Open History"
  link on Home became "Open Activity"; the texts that said "History can undo" or "see History" say Activity.
- README and architecture text name the merged view. The CLI's `housekeeper history` is unchanged.

## Why
The two views listed the same changes at different stages: a change was in Activity while it ran and in History once
it ended, so it appeared twice and it was unclear which page to open. One list is simpler.

## How it was verified
- `changes.test.ts`: 3 new tests for which tasks stay under Now and which entries are left out of Past changes
  (25 passed there). `npx tsc --noEmit` and `npm test` (131 passed).
- Release build under Xvfb with a copy of a real history file: the sidebar has no History, Activity shows the title,
  the sentence and "Past changes" with entries, steps and outcomes.

## Known limits and follow-ups
- Not seen on screen: the **Now** section with a running change, and Undo from the merged view (the code is the old
  History's, moved). Only the logic that decides what is under Now is tested.
- The count on the sidebar badge still counts changes not over; unchanged.
