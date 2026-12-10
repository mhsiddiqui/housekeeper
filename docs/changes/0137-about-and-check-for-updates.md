# 0137: Show the version, and check for updates, in Help & about

- **Date:** 2026-12-10
- **Branch / PR:** `feat/about-and-check-for-updates`
- **Commits:** see the pull request

## What changed
- Desktop app, Help & about: the "Getting started" card is now **About Housekeeper**, the first card. It shows the
  version, what the last update check found about Housekeeper itself (none checked yet, a newer version, or none found
  and when), a **Check for updates** button, **Update Housekeeper…** when a newer version is found (the same review as
  in Updates), and "Show the welcome again", the one thing the old card had.
- `ownVersion` (`updates.ts`) reads the last check for Housekeeper's own release (`OWN_ORIGIN`, D76).

## Why
The version was a dim line at the bottom of a card named "Getting started", and nothing offered a check for updates
from there, as other applications do.

## How it was verified
- `updates.test.ts`: `ownVersion` unchecked, available and none. `npx tsc --noEmit`, `npm test` (129 passed).
- Release build under Xvfb (Help & about, screenshots): the card shows "Version 0.8.0" and "Not checked yet."; with a
  stored check copied from a real one it shows "No newer version was found 10 minutes ago."; with a newer Housekeeper
  added to that check it shows "Version 0.9.0 is available." and "Update Housekeeper…". Clicking "Check for updates"
  shows "Checking for updates…" with the button disabled.
- Not seen: a real check finishing. In this sandbox (no usable network for the package managers) it was still running
  after 80 seconds. The 10px gap above the card's last paragraph (`about-note`) was added after the last screenshot.

## Known limits and follow-ups
- "Check for updates" runs the same check as Updates ("Check now"): it asks every source, reaches the network and takes
  as long. A check of Housekeeper's release alone would need a core change; the card says what it does.
- Housekeeper only looks for its own new versions when it is installed as a package or an AppImage it keeps (D76), so
  "no newer version was found" is not "up to date" for a tarball or `cargo install`; the card says so and names the
  releases page.
