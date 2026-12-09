# 0129: Tidier Startup and Environment tables, and a quieter update list

- **Date:** 2026-12-09
- **Branch / PR:** `feat/tidy-tables`, #119
- **Plan chunks:** none (the review after 0125)
- **Commits:** `9e84d3f`, and the commit list

## What changed
- **Updates:** the list shows the updates of apps only. Libraries, runtimes and components (116 of 124 on the machine
  tried) wait behind "Show libraries and components", with a line saying how many there are and that "Update all"
  takes them too. "Security fixes only" keeps the updates that fix a security problem. A list emptied by either says
  why and offers "Show everything" instead of "Everything is up to date". The page classifies an update by the scan's
  package (the rule Installed uses, `isUsersChoice`); an update of something the scan does not list is shown.
- **Startup & defaults:** the login table has four columns, not seven: the name (with "yours" or "systemd unit" tags, its
  ID and who made it), the command (long ones cut at three lines, whole on hover), whether it starts, and the button.
  Your own entries come before the system's. IDs and paths wrap instead of breaking inside words.
- **Environment:** variables and aliases show those set in your own startup files first and alone; the system's files'
  (17 of 18 variables here, mostly computed shell snippets) wait behind "Show the system's files" and a line saying how
  many there are.
- Frontend only: `updates.ts` (`updateFilter`), `environment.ts` (`scopeSettings`), `startup.ts` (yours first;
  `originText` removed), `Updates.tsx`, `StartupView.tsx`, `Environment.tsx`, `startup.css`, `App.tsx`.

## Why
The owner asked for these three after the review: a seven-column Startup table that wrapped words, an Environment list
led by the system's computed lines, and an update list where 119 of 124 rows were libraries.

## How it was verified
- `npx tsc --noEmit`, `npm test` (the update filter in its four combinations, your settings before the system's and the
  home folder unknown, your startup entries first), `npm run build`.
- The release build in a real X window with a temporary home holding a `.bashrc` and an autostart entry: the update list
  showed 5 apps with the note about 119 more, "Security fixes only" showed the one app with a security fix and 71
  libraries behind it, and both together listed the 72; the Startup table has the new columns; Environment showed
  only `EDITOR` from `~/.bashrc` with "17 more are set by the system's own files".

## Known limits and follow-ups
- "Update all" still takes every update, libraries included, whatever is shown; the line under the toolbar says so.
- The first update check on a new home took over two minutes (the package manager's lists are fetched), with no
  progress but a timer. Not changed here.
- The Startup row of an entry of yours was not seen in the window (it ran against the stored list of a home without
  one); its order is tested.
