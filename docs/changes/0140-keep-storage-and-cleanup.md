# 0140: Keep the results of Storage and Cleanup between visits

- **Date:** 2026-12-12
- **Branch / PR:** `feat/keep-storage-and-cleanup-results`
- **Commits:** see the pull request

## What changed
- `useKept` (`useKept.ts`) keeps what a slow read returns in the app while other views are open, and `needsLoad`
  (`kept.ts`) decides when it is read again: when there is none, the last read failed, a change ended (the history
  version) or a refresh was asked for since it was read, or it is older than ten minutes. Decision D79.
- **Storage:** the measurement is kept; the view opens on it (first on the stored result, `storage(false)`) and measures
  again only under those rules. It used to measure again on every visit.
- **Cleanup:** leftovers, caches and orphans are kept by the app and shared with Home, which read the same three
  listings separately. Cleanup used to read them again, blank, on every visit; each list now shows "Checked N ago".
  A read in progress keeps the previous list on screen ("Refreshing…").
- **Home:** `useHomeData` reads only the quick things (storage result, history, startup, environment); the three
  listings come from the kept results (`slotOf`), and Home's reload also refreshes them.

## Why
Reported: every visit to Storage or Cleanup starts loading. On the reporter's machine the CLI equivalents took about
10 s (storage), 4 s (caches), 2 s (orphans) and 1 s (leftovers). Home already kept its listings; these two views did not.

## How it was verified
- `kept.test.ts` (3 tests, the freshness rule) and a `slotOf` test; `npx tsc --noEmit`, `npm test` (136 passed).
- Release build under Xvfb, clicking Storage, Home, Storage, Cleanup, Home, Cleanup, with screenshots: the second visit
  to Storage showed the result at once with "Measure again" enabled (not "Measuring…"), and the second visit to Cleanup
  showed its lists at once with "Checked 1 minute ago" instead of loading again.

## Known limits and follow-ups
- Not seen on screen: a refresh after a change ended, the ten-minute rule, and the "Refreshing…" label with a list
  already shown. They follow `needsLoad` (tested), not the hook (not tested: no React test library is set up).
- A change made outside Housekeeper (an app installed with apt in a terminal) shows in Cleanup after ten minutes or
  Refresh, not at once.
- The backend keeps the last 32 reviews; a kept Cleanup list whose review was pushed out by 32 later reviews asks to
  list again when something is chosen from it.
- Home's storage tile still reads the stored result each time Home is shown, as before.
