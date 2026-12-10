# 0135: Space the Storage notes from the tables above them

- **Date:** 2026-12-10
- **Branch / PR:** `fix/storage-note-spacing`
- **Commits:** see the pull request

## What changed
- Desktop app, Storage: the two notes under the tables ("N items no source reports a size for…" under the sources
  table, and "A folder shared by several items…" under the items) had a margin of -2px above them, so the text touched
  the table's border. They now have 12px (`.note.st-note` in `storage.css`, set on those two paragraphs in
  `Storage.tsx`). The shared `.note` rule, which modals and other views also use, is unchanged.

## Why
Reported while using the app: the text sat too close to the table.

## How it was verified
- Release build run under Xvfb, Storage opened and measured, before and after (screenshots): the gap between the
  sources table's bottom border and its note went from about 8px to about 22px, and "Items" below moved down with it.
- `npx tsc --noEmit` and `npm test` (128 passed).

## Known limits and follow-ups
- The note under the items table was changed the same way but is below the fold in the screenshots; not looked at.
