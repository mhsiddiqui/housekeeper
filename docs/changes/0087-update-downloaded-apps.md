# 0087: Update AppImages by downloading the new build and installing it in place of the old one

- **Date:** 2026-12-03
- **Branch / PR:** `feat/update-downloaded-apps`, #77
- **Plan chunks:** 7.9 (see [plan](../planning/plan.md))
- **Commits:** `26923a8`, and the commit list

## What changed
`housekeeper update` now updates AppImages (D61). The update downloads the new build into the download folder and
checks it against the checksum its publisher gives. The new file is then installed through the install review, in
place of the old copy.

- **Core:**
  - `WebClient::download(url, to)`. `HttpsClient` streams the body; a download may take up to two hours and 8 GiB.
    `Offline` refuses; `FakeWeb` writes the scripted body.
  - `Host::download(url, to)`: HTTPS only, into a new file (never over one). The file is removed when the download
    fails or the answer is not `200`.
  - `Host::sha1(path)` beside `Host::sha256`; both share one hashing loop. `sha1` moved from the Linux crate to core.
  - New step `Action::Download { url, to, digest }` with `FileDigest` (`algorithm` SHA-256 or SHA-1, `hex`, `from`)
    and `Step::download`.
    - Carried out as the user: refused when something is at `to`; a download whose checksum differs is removed again
      and the step fails, naming both checksums.
    - The root helper never downloads.
  - `UpdatePlan::installs`: `InstallAfter { file, replacing }`, the files the steps download and the package each
    replaces.
  - `InstallFile::replacing` and `Inspection::replacing`: the installed package a file is a newer build of.
    - `Housekeeper::inspect_replacing(path, package)` makes such an inspection; `still_as_inspected` checks it again
      the same way.
    - `install::check` does not list the replaced package among the copies that stay.
  - Update sources are kept by `source:name` (`appimage:Obsidian`) instead of `source:id`.
- **Linux:**
  - **AppImage update plans** are no longer blocked. Each update is a `Download` step into the download folder
    (`XDG_DOWNLOAD_DIR`, else `~/Downloads`) and an `InstallAfter`.
    - The file name is the last part of the address with `%XX` undone; a taken name becomes `name (2).AppImage`.
    - The checksum, in order: GitHub's `digest` for the release file; a `<file>.sha256`, `<file>.sha256sum`,
      `SHA256SUMS`, `sha256sums.txt`, `checksums.txt` or `checksums.sha256` in the same release; the SHA-1 in the
      `.zsync` header. Without one, a caution says only the HTTPS connection vouches for the download.
    - A caution says each download is then installed after its plan is shown, and that the old copy goes to the
      Trash.
  - **AppImage install plans** for a file that replaces a package start with that package's removal steps (its file,
    the launchers that start it and its icon folder go to the Trash). What those steps free is not "in the way", and
    a caution names the copy being replaced.
  - `published::Asset` reads GitHub's `digest`. `zsync::sha1_of` is gone (`Host::sha1`).
- **CLI:** after a source's update is done, `housekeeper update` takes each `InstallAfter`:
  - It finds the replaced package, inspects the download with `inspect_replacing`, shows the install plan as
    `housekeeper install` does, and asks ("Install Pinta in place of /home/u/Applications/Pinta-….AppImage?") unless
    `--yes`.
  - It checks the file again, installs it and records the install in the history.
  - A download that is not installed (refused, not confirmed, changed) stays where it is and is named. It counts as
    not done (exit 3).
  - Update plans list each download's `then: install … in place of …`. `--json` adds the installs' history entries.
  - `step_text` describes a download and its checksum.
- **Desktop page:** the `download` step kind and its text (`types.ts`, `changes.ts`); the backend's test inspection
  has the new field.
- **Docs:** plan 7.9 ✅; D61 gains what 7.9 decided; "Updates" in the architecture mentions the download and install;
  README ("What can be updated?") and CHANGELOG.

## Why
Plan chunk 7.9: AppImage updates found since 7.8 had to be downloaded and installed by hand.

Decisions taken while building it:

- **Download, then the normal install review.** D61 says such an app is never updated in place. The update plan holds
  only the reviewed download. The new file gets its own install plan, shown and confirmed like any `housekeeper
  install`, because what is inside it (its menu entry, its icon) is known only once it is there.
- **The old copy is removed by the install plan, first.** The AppImage installer puts the old copy's removal steps
  before its own, so a new build with the same file name (pkgforge-dev's Pinta builds all share one name) takes the
  same place. The old copy goes to the Trash, so it can be restored.
- **The checksum the publisher gives, the strongest first.** GitHub records a SHA-256 for every release file (the
  `digest` field, seen on Pinta's and Obsidian's releases). A checksum file in the release comes next. The `.zsync`
  file's SHA-1 is what AppImageUpdate itself checks. With none, the plan says so instead of refusing: the file still
  came over HTTPS from the address the app or the user named.
- **Update sources are kept by name.** 0086 kept them by `source:id`, and an AppImage's id is its path, which an
  update changes (`Obsidian-1.15.0.AppImage` → `Obsidian-1.15.1.AppImage`). 0086 said 7.9 would carry the source
  over; keying by name does that without a migration, since 7.8 is not released yet.

## How it was verified
- **Checks:**
  - `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
    `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
    `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check` (both
    workspaces): clean, all pass (95 core and 240 Linux tests).
  - The desktop crate's `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass, as do
    `npx tsc --noEmit -p .` and `npm test` (42 tests).
- **New tests:**
  - **core:** a download kept when it matches its SHA-1 or SHA-256; one that does not match removed with both
    checksums named; a `404` leaving no file; a download never replacing a file.
  - **AppImage install:** a new build replacing an installed copy of the same name: the old file, its menu entry and
    its icon folder go to the Trash first, nothing is "in the way", and the old copy is not listed as staying.
  - **AppImage update plans:**
    - A `gh-releases-zsync` build is checked against GitHub's SHA-256.
    - A user-set source's file against the `SHA256SUMS` in its release; its percent-encoded name is decoded and made
      unique past a broken-off download of the same name.
    - Each download is listed with the package it replaces.
    - A plain `zsync` build is checked against the `.zsync` header's SHA-1.
- **Ubuntu 24.04 container, as a user, musl release build:**
  - **Set-up:** `housekeeper install --yes` of an old Pinta (`Pinta-3.1.2-anylinux-x86_64.AppImage`, the 2026-11-02
    build) and `Obsidian-1.15.0.AppImage`, then `housekeeper update-source Obsidian --github
    obsidianmd/obsidian-releases`. The state file held it under `appimage:Obsidian`.
  - **`housekeeper updates`:** Pinta 3.1.2 → `3.1.2@2026-12-03_1796288121`, Obsidian 1.15.0 → 1.15.1.
  - **`update --dry-run Pinta Obsidian`:** two downloads into `/home/u/Downloads`, each "checked against the SHA-256
    the GitHub release gives", and two `then: install … in place of …` lines.
  - **`update --yes Pinta Obsidian`:** exit 0.
    - Both downloads were done.
    - Pinta's install plan moved the old file, `appimage-pinta.desktop` and the icon folder to the Trash, then moved
      the new file into the same path. Obsidian's did the same with `Obsidian-1.15.1.AppImage`. Every step was done.
    - Afterwards `~/Applications` held `Obsidian-1.15.1.AppImage` and the new Pinta (SHA-1 changed from `de3a8b7c…`
      to `0e40af91…`); the Trash held the two old files, their entries and icon folders; `~/Downloads` was empty.
    - The menu entries started the new files (`Exec=/home/u/Applications/Obsidian-1.15.1.AppImage --no-sandbox %U`).
  - **`housekeeper history`:** the `update` of AppImage (2 packages) and an `install` each of Pinta and Obsidian, all
    done.
  - **The next `housekeeper updates`:** "AppImage: 0 updates"; the Obsidian source still applied, since it is kept by
    name.

## Known limits and follow-ups
- **No partial downloads:** zsync's block reuse is not used; the whole new build is downloaded.
- **A download that is not installed stays** in the download folder; installing it later with `housekeeper install`
  keeps the old copy beside it.
- **The desktop app** shows a `download` step but cannot run AppImage updates yet: its Updates view is 7.10.
