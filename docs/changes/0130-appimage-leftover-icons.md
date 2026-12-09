# 0130: Removing an AppImage after changing its icon left a folder that blocked installing it again

- **Date:** 2026-12-09
- **Branch / PR:** `fix/appimage-leftover-icons`, #120
- **Plan chunks:** none (a fix to the AppImage source, [D48](../architecture/README.md), [D55](../architecture/README.md) and the icon change, D56)
- **Commits:** `b2954a5`, and the commit list

## What changed
- **Removal (`sources/appimage.rs`):** besides the folder its menu entry's icon names, removing an AppImage also trashes
  `~/.local/share/icons/appimage/<name>`, the folder installing it made. It found that folder only through the
  entry's `Icon`; after "Change icon…" (D56) the entry points into `icons/housekeeper/…`, so the extracted folder was
  never found and stayed.
- **Install:** an icon folder in the way is a blocker only when the menu entry that names it exists (another install's).
  When the entry is gone, the folder is an earlier install's leftover: the plan puts it in the Trash first and says so in
  a caution. This unblocks everyone who removed an AppImage after changing its icon with an earlier version.

## Why
The owner removed Pinta (an AppImage) after changing its icon, then tried to install it again and got "It cannot be
installed. The plan is blocked: …/icons/appimage/pinta is there already; remove what is there first". The history shows
the order: install (December 1), change icon and remove (December 5); the folder from the install was still there, dated
the install.

## How it was verified
- `cargo test -p housekeeper-linux appimage`: removal after an icon change trashes the extracted folder too; installing
  over a leftover folder plans its trash before the icon is extracted and cautions, and with the app's menu entry
  present it still blocks.
- `housekeeper inspect` on the owner's downloaded Pinta AppImage, with the leftover folder on disk: the plan no longer
  blocks and reads "move …/icons/appimage/pinta to the Trash" first, with the caution. Nothing was installed.

- CI: three runs of this branch failed in `scripts/test-desktop.sh`, the step that installs the `.deb` with `apt-get` in
  an Ubuntu container (a different container each time: 22.04 x86_64, latest aarch64, latest x86_64), with apt's exit
  code 100. `apt-get update` in a fresh `ubuntu:latest` container run here at that time printed "Some index files
  failed to download" (the archive's index was out of step with its mirrors) and ran clean 90 minutes later, so it is
  taken for the archive and not for this change, which touches no packaging; the commit that adds this line runs them
  again.

## Known limits and follow-ups
- An installed 0.7.1 still blocks; the folder can be moved to the Trash by hand
  (`gio trash ~/.local/share/icons/appimage/pinta`) until this is released.
- Not run: installing and removing a real AppImage through the desktop app with this build.
