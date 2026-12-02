# 0074: Choose a file to install from anywhere; sort Installed by any column

- **Date:** 2026-12-02
- **Branch / PR:** `feat/desktop-file-picker-sorting`, see the pull request
- **Plan chunks:** none (changes to 6.2 and 6.1 the owner asked for)
- **Commits:** see the pull request

## What changed
- **Install from file:**
  - Dropping a file on the window stays.
  - Next to it, "Choose a file…" opens the desktop's own file chooser over the window. It starts in the download
    folder, and any file on the computer can be picked. The file picked is inspected like a dropped one.
  - The list of installer files in Downloads, and its Refresh button, are gone.
- **Installed:**
  - Every column header (Name, Source, Version, Size, Scope, Installed) sorts the table. Size and Installed start
    largest and newest first, the rest A to Z; a second click turns the order around.
  - The active column shows ▲ or ▼, and its button says how it is sorted.
  - Unknown sizes, versions and dates stay last either way, and ties go by name.
  - Versions compare by their numbers (`1.9.2` before `1.10.0`).
  - The "Sort:" menu is gone.
- **Backend** (`crates/desktop/src-tauri`):
  - `choose_file` (new) runs GTK's `FileChooserNative` on the main thread, which uses the desktop portal's chooser
    where there is one, and returns the path, or nothing when cancelled.
  - The `downloads` command and its permission are removed.
  - New direct dependency: `gtk` 0.19, the GTK 3 bindings Tauri's window already uses. The lock file gains no new crate.
- **Core:**
  - `Housekeeper::downloaded_installers` and `Downloaded` are removed; the desktop app was their only user.
  - `Housekeeper::download_dir` gives the chooser its starting folder.
- **Page:** `library.ts` replaces `SortKey` with `Sort` (column and direction), `nextSort` and `firstDirection`;
  `Install.tsx` and `Library.tsx` follow, and their CSS.
- **Docs:** the architecture's desktop paragraph, the README's desktop section, the CHANGELOG.

## Why
The owner asked for both. The Downloads list only offered files in one folder, while installers are often elsewhere.
A single sort menu hid the columns it sorted by. Showing a file chooser changes nothing and runs nothing; the page
gets a path back and asks for the same `inspect_file` it uses for a dropped file (D51).

GTK's chooser was taken over `tauri-plugin-dialog`. The plugin's current release needs Rust 1.94, above the desktop
crate's 1.92 (D50), and brings `rfd` and `tauri-plugin-fs`. The `gtk` crate is already in the dependency tree.

## How it was verified
- `npm test` (vitest): 42 tests pass. The sorting tests now cover:
  - largest first, then smallest first on a second pick;
  - newest first;
  - names A to Z, then Z to A;
  - versions by their numbers;
  - scope and source, by name within each;
  - unknown values last.
- `tsc --noEmit`: no errors.
- `cargo fmt --check`, `cargo clippy --all-targets -D warnings` in both workspaces: clean. `cargo test` in
  `crates/desktop/src-tauri`: passes.
- The release build (`npm run tauri -- build --no-bundle`) was run under Xvfb on this machine and driven with
  `xdotool`, with screenshots taken:
  - Installed opened sorted by Name ▲.
  - Clicking Size sorted the largest first (Visual Studio Code 1.1 GB, Zoom, ONLYOFFICE…), with Size ▼ shown.
  - Install from file showed the drop area with "or Choose a file…" and no Downloads list.
  - "Choose a file…" opened GTK's chooser in Downloads.
  - Typing `/tmp/zz/hk.deb` (a copy of the 0.4.2 `.deb`, outside Downloads) and choosing Open showed its review:
    Debian package, fits this system, `apt-get install --yes /tmp/zz/hk.deb` by the administrator.

## Known limits and follow-ups
- **Linux only:** the chooser uses GTK 3, like the rest of the desktop app (D50).
- **No file-type filter:** the chooser lists every file, and a file Housekeeper does not know is refused when it is
  read, as a dropped one is.
- **The order is not remembered:** it starts at Name ▲ each time the app opens.
