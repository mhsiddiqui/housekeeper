# 0146: Keep the result of Environment between visits

- **Date:** 2026-12-14
- **Branch / PR:** `feat/keep-environment-result`
- **Commits:** see the pull request

## What changed
- The Environment view no longer reads the startup files each time it is opened. The app keeps the result with
  `useKept` (D79, as for Storage and Cleanup): it is read when Environment or Home is first shown, and again after a
  change to the environment, an undo or a removal ends (`envVersion`), after "Read again", after a failed read, or when
  it is older than ten minutes. The view shows "Checked N ago".
- Home shares that result instead of reading the environment on its own each time it is shown; its "Read again" also
  reads the environment again.

## Why
Reported: the Environment tab loads every time it is opened. Change 0140 fixed the same for Storage and Cleanup.

## How it was verified
- `npx tsc --noEmit` and `npm test` (138 passed). The freshness rule is `needsLoad` (tested in 0140); the hook is the
  same one.
- Not run: the window. A visit that shows the kept result at once, and the refresh after a change, follow the same
  hook as Storage and Cleanup (seen on screen in 0140) but were not looked at for this view.

## Known limits and follow-ups
- A change made outside Housekeeper (editing `~/.bashrc` in an editor) shows after ten minutes or "Read again".
- Home's refresh used to follow every change (`housekeepingVersion`); the environment now follows only changes that
  touch it, as the Environment view did.
