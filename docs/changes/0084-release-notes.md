# 0084: Show what is new in an update

- **Date:** 2026-12-03
- **Branch / PR:** `feat/release-notes`, #N
- **Plan chunks:** 7.6 (see [plan](../planning/plan.md))
- **Commits:** short hashes, oldest first (fill in before merging)

## What changed
`housekeeper notes <name>` shows what is new in an update, as plain text, from where its package manager keeps it
(D61).

- **Core:**
  - `Updater::notes(host, package, update)` gives `ReleaseNotes` (where they come from, and the text), or none; the
    default is none.
  - New `notes.rs`: `Housekeeper::release_notes(query)` finds the update in the last check (a fresh check when there
    is none), by `source:id`, id or name, reads the source's inventory for the installed package and asks its updater.
    The answer is a `NotesLookup`: the update with its notes or why they could not be read, several updates, or none.
  - The text is made plain in core, whatever the source: control characters (a terminal's escape sequences) are
    dropped, trailing spaces and surrounding blank lines removed, and it is cut at 64 KiB (`NOTES_LIMIT`).
- **Tools and sources:**
  - **apt:** `apt-get changelog <package>`, against Housekeeper's own copy of the lists when the check fetched one,
    so the changelog is the checked version's. Only the entries newer than the installed version are kept, matched
    without the epoch and a `+bN` rebuild suffix, which changelogs leave out; at most 20 when it is not found.
  - **dnf:** `dnf --quiet advisory info --contains-pkgs=<package>` on dnf5, `dnf --quiet updateinfo info <package>`
    on dnf4; what comes before the first advisory and each advisory's `Collection` package list are left out.
  - **Flatpak:** the `appstream.xml` flatpak keeps for the app's remote in its installation
    (`<installation>/appstream/<remote>/<arch>/active/`), for system and per-user installations.
  - **pacman:** Arch's AppStream catalogs in `/usr/share/swcatalog/xml` (`archlinux-appstream-data`), for the app the
    package ships (`<pkgname>`).
  - **zypper:** the `*-appdata.xml.gz` zypper downloads with each repository into `/var/cache/zypp/raw`.
  - **AppStream** (`appstream.rs`): a component by app ID (or `ID.desktop`) or by package name; its releases from the
    update's version (the newest when the catalog does not list it) down to the installed one, at most ten, each as
    `version (date)` and its description (`<p>` paragraphs, `<li>` as `- ` lines, inline markup dropped,
    translations skipped). Package versions are compared without epoch and release. Gzipped catalogs are read with
    `gzip -dc`.
- **CLI:** `housekeeper notes <id or name> [--json]`. Exit codes: 0 notes shown, 1 several updates match, 2 no update
  has that name, 3 no notes or they could not be read.
- **Docs:** D61 gains what 7.6 decided; the `Updater` row and a paragraph under "Updates" in the architecture; the plan
  (7.6 ✅), README ("What's new before updating") and CHANGELOG.

## Why
Plan chunk 7.6, following D61: release notes come from where each source keeps them, and front ends show them as
plain text (D9).

Decisions taken while building it:

- **Snaps have no notes.** D61 named "the Snap Store's listing through snapd", but snapd's `/v2/find` result has the
  snap's description, contact and links and no release notes; showing the description as "what's new" would mislead.
- **The distribution's catalogs are read only where the tool keeps no notes of its own** (Arch, openSUSE). Debian
  and Ubuntu publish their catalogs as DEP-11 YAML and Fedora's comes as a package; apt's changelog and dnf's
  advisories say more about a package update than an app's upstream release notes.
- **Text is cleaned in core, not in each source**, so no front end can receive a control character from a changelog
  or a remote's catalog.
- **apt's changelog is matched without the epoch:** on Ubuntu 26.04 `bsdutils` is installed as
  `1:2.41.3-3ubuntu2.2` while its changelog names `2.41.3-3ubuntu2.2`; the first run of `housekeeper notes bsdutils`
  showed the whole changelog until this was added.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check`: clean, all pass.
  New tests:
  - **core:** a name finds its update and a source without notes has none; control characters are dropped and long
    text is cut.
  - **apt:** the entries newer than an installed version with an epoch; the latest entries when it is not named.
  - **dnf:** dnf5's advisory without its package list and dnf4's without the repository lines, as printed in Fedora
    45 and AlmaLinux 9; no advisories, no notes.
  - **AppStream:** releases from the update down to the installed one, as plain text, with translations skipped; an
    update older than the catalog's newest release; an ID with `.desktop`; a component by package name.
  - **Flatpak, pacman, zypper:** where each finds its catalog; a package that ships no app has none.
- **Formats observed before writing the readers:** `apt-get changelog rsync` on this machine; `dnf advisory info
  --contains-pkgs=curl` on Fedora 45; `dnf updateinfo info expat` as a user on AlmaLinux 9; the release entries of
  Flathub's `appstream.xml` on this machine; Arch's `extra.xml.gz` (1,462 releases with a description) and
  Tumbleweed's `repo-oss` appdata (6,801), in containers.
- **`housekeeper notes` with the musl build in containers**, after `housekeeper updates`:
  - **Ubuntu 24.04 (apt), as a user, `bsdutils`:** without `ca-certificates`, exit 3 with apt's own "No system
    certificates available" error. With them, exit 0 and only the `2.39.3-9ubuntu6.7` entry (installed
    `1:2.39.3-9ubuntu6.6`). `--json` gave the update and the error; `notes no-such-thing` exited 2.
  - **Fedora 45 (dnf5), `curl`:** exit 0, advisory FEDORA-2026-f2ecc7c470 without its 30-line package list.
  - **AlmaLinux 9 (dnf4), `expat`:** exit 0, advisory ALSA-2026:100679 without the repository lines.
  - **Arch, as a user, with `archlinux-appstream-data`:** `htop` downgraded to 3.5.2-1 exited 3: htop is not in the
    catalog. `elementary-icon-theme` downgraded to 8.2.0-2 exited 0 with the 9.0.0 release notes ("Additions:", then
    `- ` items), and `diffuse` 0.10.0-3 exited 0 with 0.11.0's (summary, "Changed:", "Fixed:" lists).
  - **Tumbleweed:** each of the 20 updates (base packages such as `glibc`, `openssl-3`, `shadow`) exited 3: none ships
    an app in the catalogs.
- **This machine (Ubuntu 26.04), as the user:** `housekeeper notes bsdutils` exited 0 with the one entry newer than
  the installed version; `notes firefox` (a snap) exited 3; `notes nope` exited 2.

## Known limits and follow-ups
- **Not run for real:** Flatpak notes (no Flatpak update was available here) and openSUSE notes for an app (no app
  had an update in the Tumbleweed container); their tests use the catalogs' formats as observed.
- **Snap, Homebrew, npm and rpm-ostree** have no notes.
- **apt's changelog** needs the network and `ca-certificates`; a package from a third-party repository usually has
  none.
- **The desktop app** shows notes in 7.9.
