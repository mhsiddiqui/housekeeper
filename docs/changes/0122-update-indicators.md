# 0122: Search in Updates, and show which apps have an update

- **Date:** 2026-12-09
- **Branch / PR:** `feat/update-indicators`, #112
- **Plan chunks:** none (the owner's feedback on the desktop app)
- **Commits:** `290253e`, and the commit list

## What changed
- **Updates view:** a search box (words match the update's name, ID, origin or source's name, without case) and a
  "Choose all N" box that picks everything shown, or everything matching the search.
- **Installed view:** a row whose app has an update in the last check carries an "update available" tag (or "security
  update"), with the versions on hover; an "Updates available" chip lists only those; the item's details open with the
  versions, an "Update…" button (the same review as in Updates) and "What's new".
- The details' buttons wrap onto a second line instead of running off the window's edge.
- Frontend only: `library.ts` (`SourceFilter` gains `updates`, `LibraryOptions.updatable`, `RowCounts.updates`),
  `updates.ts` (`matchesUpdate`), `Library.tsx`, `Drawer.tsx`, `Updates.tsx`, `App.tsx`, `styles.css`.

## Why
The owner asked for a search in Updates (119 updates came back on a normal machine, nearly all libraries) and for a
sign in the list of installed software that an app can be updated; the check's result was only visible in Updates.

## How it was verified
- `npx tsc --noEmit`, `npm test` (the new tests: the updates filter and its counts, and searching updates) and
  `npm run build`.
- The release build run in a real X window (Xvfb, a temporary home): after "Check now" the search box appears, a search
  with no match says so with "Clear search", Installed shows the chip with the count and the "update available" tag on
  a row, and the details of that row show "Update available" with its versions and the two buttons.

## Known limits and follow-ups
- The tag shows only after a check: Housekeeper still checks for updates only when asked.
- Libraries are hidden in Installed unless "Show components" is on, so its "Updates available" count (5 in the run
  above) is smaller than the Updates badge (123).
