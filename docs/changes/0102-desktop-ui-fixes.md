# 0102: Fix the layout, count and wording problems found walking the desktop app

- **Date:** 2026-12-07
- **Branch / PR:** `fix/desktop-ui-issues`, #92
- **Plan chunks:** none (fixes to the views of Phases 6 to 8 before the next phase)
- **Commits:** `a23b084`, `9df14d5`, and the commit list

## What changed
Desktop page only (`crates/desktop/src`); no Rust, no new dependency, no decision changed.

- **Source badge** (`parts.tsx`, `styles.css`): the label is its own element, cut with an ellipsis when it does not fit
  its cell, and the full label is the tooltip. `text-overflow` never worked on the `inline-flex` badge itself.
- **Installed table** (`Library.tsx`, `styles.css`): the grid is `.tr.lib-row`. Below 1100px wide the Scope and
  Installed columns go (`.col-wide`), so Version and Size no longer overprint each other at the 900px minimum.
- **Environment tables** (`Environment.tsx`, `styles.css`): *Added by* is a second line under *Set in*, so Value and
  Set in get the width; paths break after a `/` (`Breakable`), not inside a word. Below 1200px each row stacks its
  cells, labelled, and the header row is hidden.
- **Views open at their top** (`App.tsx`): the one `main` container is scrolled to the top when the view changes.
- **Install from file** (`Install.tsx`): when the file's version is the one installed, the contradictory "Replaces
  version …" note is dropped, the button is a plain "Install again", and core's caution is capitalised.
- **Counts** (`Library.tsx`, `Updates.tsx`, `library.ts`, `updates.ts`):
  - the "installed more than once" card says how many copies the chip counts ("4 apps … 8 copies");
  - Updates says what "Update all" takes and how many updates come from sources updated only when chosen;
  - the chips count what the search matches (`rowCounts`), and a line says "N matches for “q”" with Clear search.
- **Search** (`App.tsx`): the box is on Installed alone; `/` from another view goes there first.
- **Name order** (`library.ts`): the collator is given the page's language. A webview started in the C locale compared
  by code point, so capitals came before small letters (the "apps first, then tools" order seen in the first walk was
  this, not a grouping).
- **No jitter**: the Rescan button has a fixed width; a picked chip or tab is no longer bold, which widened it.
- **Update rows** (`Updates.tsx`, `updates.ts`): two installs of one name show their IDs; a Snap revision reads
  `1.2 → revision 184` rather than the same version twice.
- **Waiting** (`parts.tsx`): a wait over 4 seconds says "Still working… N s"; the reading of a file says it takes the
  whole file's checksum. Reviews open from the top of the window, not its middle, so they no longer jump as the plan
  arrives.
- **Polish:**
  - `ListCallout` capitalises core's clauses and sets `backquoted` parts as code;
  - package-manager steps read as commands ("Update bluez with apt");
  - the variable, alias and PATH forms ask for their fields by disabling Review, not with the browser's bubble;
  - the drawer says a shared name ignores case and punctuation;
  - fixes are listed on the Environment tab they are about, with a count on the tab;
  - the keyboard-cursor bar shows only while the list has focus;
  - table headers stick while the list scrolls;
  - Settings cards fill the view;
  - the sidebar's source labels have a tooltip.

## Why
The owner asked for the problems seen on a walk through the running app to be fixed before the next phase. Each was
seen in the real app (WebKitGTK, real machine data) before it was changed.

## How it was verified
- `npm test` (69 tests, 6 files, with new ones for `rowCounts`, `describeShared`, `versionText`, `repeatedNames`,
  `leftOutOfAll`, `sentence`, the reworded steps and `fixTab`) and `npm run build` (`tsc` and Vite) pass.
- The debug build of the desktop app was run on a virtual display (Xvfb, `LANG=C.UTF-8`) against the real machine and
  looked at again at 1280×820 and at the 900×560 minimum: Installed (badges, narrow columns, search with counts, sort
  order), Updates (opens at the top, the "Update all" note, `→ revision 184`), Environment (all three tabs, a narrow
  window, fix and variable forms), Install from file (an installed `.deb`), a removal review (not carried out) and
  Settings.
- Not run: `cargo` checks (no Rust file changed).

## Known limits and follow-ups
- **Planning progress is a clock, not stages.** The backend commands (`plan_updates`, `inspect_file`) answer once, so
  the page can only count seconds; real stages would need events from them.
- Two rows of one name in Updates (the IDs) could not be seen on the real machine this time, because the second Node
  install no longer had an update; the rule is covered by a test only.
- `Intl.Collator` follows `navigator.language`; where the webview reports a language the engine does not accept, names
  sort as English.
