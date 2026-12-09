# 0123: Plan Home instead of Discover

- **Date:** 2026-12-09
- **Branch / PR:** `docs/plan-home`, #113
- **Plan chunks:** 9.1, 9.2 (new), Discover moved to "Later" (see [plan](../planning/plan.md))
- **Commits:** `e064c42`, and the commit list

## What changed
- **[Plan](../planning/plan.md):** Phase 9 is now Home, in two chunks: 9.1 the Home view built from local data, 9.2
  Housekeeper's own updates. Discover is "Later (not planned)". The phase-order paragraph says so.
- **[Architecture](../architecture/README.md):** D75.
- **[Spec](../product/spec.md) §17:** marked as put off.
- Documentation only.

## Why
The owner asked for Discover as the home page, and then, after the challenges below were laid out, for a generic home
page for now. What was found, kept here for whoever builds Discover later:

- **Install by name does not exist.** `housekeeper install` takes a downloaded file only. Discover needs a reviewed
  install from a repository for each tool: Flatpak and snap as the user (snap through polkit), apt, dnf, pacman and
  zypper through the root helper. The owner's idea was to run each tool's own install command and download nothing
  itself, which suits D41 and D46.
- **Local catalogs avoid web access.** On the Ubuntu machine used: Flathub's catalog is on disk and
  `appstreamcli search firefox` reads it (4,861 components in `/var/lib/flatpak/appstream/flathub/x86_64/active/appstream.xml`);
  snapd answers `/v2/find?q=vlc` and `/v2/find?section=games` on `/run/snapd.socket` without root and carries
  `common-ids` (an AppStream ID) for most apps; AppStream data for the distribution is under `/usr/share/swcatalog`.
  `flatpak search` timed out after 60 seconds there, so a catalog read should not call it.
- **Merging sources:** one card per app with a badge per source, merged on the AppStream ID compared without case
  (snap `org.videolan.vlc`, Flatpak `org.videolan.VLC`) and with a trailing `.desktop` stripped; no merge by name; only
  `desktop-application` components (a search for "vlc" also returns plugins and runtimes). Installed state uses the same
  match, and installing a second copy from another source is flagged.
- **Categories:** Flatpak and distribution apps carry freedesktop categories (`Utility`, `Game`, `AudioVideo`…); snaps
  use the Snap Store's own 20 sections (`photo-and-video` for VLC where Flatpak says `AudioVideo`). A fixed table maps
  both to about ten tiles, an app appears under each tile it matches, and uncategorised apps go under "Other".
- **Not available locally:** popularity, screenshots and editorial content, which only Flathub's web API serves.
- **Differences between distributions:** Arch and openSUSE ship AppStream data only when an extra package is installed,
  snapd is rarely present outside Ubuntu, Fedora enables Flathub only on request. Each catalog would be a source that
  says it is unavailable, with a one-line note. Only Ubuntu was looked at.

## How it was verified
Documentation only; every link added resolves (checked by reading the files). The Ubuntu observations above were read
from this machine with `appstreamcli`, `curl --unix-socket /run/snapd.socket` and `grep` on the catalog file.

## Known limits and follow-ups
- Nothing is built by this change: Home (9.1) and Housekeeper's own updates (9.2) follow in their own pull requests.
