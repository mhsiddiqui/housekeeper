# 0060: Start the desktop app with the Library view

- **Date:** 2026-11-29
- **Branch / PR:** `feat/desktop-shell`, #50
- **Plan chunks:** 6.1 (see [plan](../planning/plan.md))
- **Commits:** `7018494`, `75d6dd0`, `a7b5d57`, `53494f9`, `181ebae`, `ded6182`, and the commit list

## What changed
- **Desktop app** in `crates/desktop` (decision D50, new):
  - The page is React and TypeScript built by Vite (`src/`). `src/library.ts` holds the logic and `src/library.test.ts`
    tests it with Vitest. What ships is `react`, `react-dom` (with `scheduler`) and `@tauri-apps/api`, all MIT or
    Apache-2.0. The build tools (Vite, `@vitejs/plugin-react`, TypeScript, Vitest, `@tauri-apps/cli`) only build and
    test it.
  - The Tauri 2 crate is `crates/desktop/src-tauri` (`housekeeper-desktop`): its own Cargo workspace and lock file,
    `rust-version` 1.92, excluded from the root workspace (`exclude` in `Cargo.toml`).
  - Two commands run core on a blocking worker. `last_scan` returns the stored scan, when it was stored, and the
    sources whose database changed since. `scan` scans every source and emits `scan-progress` with each source's
    report as it finishes; one scan runs at a time.
  - `build.rs` generates a permission per command. `capabilities/default.json` allows the main window only those two
    commands plus listening for events.
  - The CSP in `tauri.conf.json` allows only the app's own scripts, styles and images (plus `data:` images); there is
    no `withGlobalTauri` and the prototype is frozen. `bundle.active` is false: packaging is 6.4.
  - The app's icon (`src-tauri/icons/`), chosen by the owner from four concepts: a white house with a keyhole on the
    mockup's orange-to-pink gradient, for a home for every app and the key to changing it safely. `icon.svg` is the
    source; `icon-small.svg` is drawn for 16–32 px (less margin, a bigger keyhole); `icon-symbolic.svg` is the
    one-colour version for panels. PNGs at 16, 24, 32, 48, 64, 128, 256 (`128x128@2x`) and 512 (`icon.png`) px were
    rendered from them with headless Chromium. The sidebar shows `icon-small.svg` (Vite inlines it as a `data:` image,
    which the CSP allows).
- **Library view**, ported from the mockup's dark theme:
  - The sidebar has the item count, one entry per source with its count, and the system with a bar of known sizes.
  - Search covers name, title, summary and ID. `/` focuses it.
  - Stats: items and sources; disk used, saying for how many items the size is known; apps installed more than once.
  - Source chips and an "Installed twice" chip, a "Show components" toggle (the CLI's `--all`), and sorting by name,
    size, install date or source.
  - The table has pills for CLI, installed twice, protected, and the kind when components are shown.
  - The details drawer shows the source and how it knows, the IDs, origin, location, commands, menu entries, AppStream
    IDs, size, scope, install date, why it is installed, kind and sandboxing, plus the item's other installs (each
    opens) and why it is protected.
  - Keyboard: `j`/`k`/arrows, Enter, Escape. While the drawer is open the rest of the window is `inert`.
  - Items shown by default are the ones `housekeeper list` shows without `--all`.
- **Start-up (D39):**
  - With a stored scan, the app shows it at once, with "Showing the scan from … Refreshing…" and "Changed since then:
    …". It then scans in the background, counting "Scanning… k of n" on the button, and swaps in the fresh scan.
  - Without a stored scan, it lists each source as it reports.
  - A failed scan keeps what is shown and offers to try again.
- **Core:**
  - `Source::fingerprint` (default `None`), and `SourceReport::fingerprint`, read just before the source's inventory.
    It is omitted from JSON when absent, so the scan `schema` stays 2.
  - New `cache` module: `Housekeeper::scan_with` stores every scan of all sources in
    `$XDG_CACHE_HOME/housekeeper/scan.json` (`Host::cache_home`); a scan of chosen sources never replaces it. A file
    that cannot be written becomes a scan warning.
  - `Housekeeper::last_scan` reads the file back, ignoring one that is damaged or of another `schema`.
  - `Housekeeper::changed_since` names the sources whose fingerprint differs now, in either direction. It never names
    a source that has no fingerprint then or now.
- **Linux fingerprints** (`files::mtime_token`: modification times, with a marker for a missing path):
  - dpkg: `/var/lib/dpkg/status` and `/var/lib/apt/extended_states`.
  - rpm: the database file in each format and place (`rpmdb.sqlite`, `Packages.db`, `Packages`, under
    `/usr/lib/sysimage/rpm` and `/var/lib/rpm`), plus `/var/lib/zypp/AutoInstalled`.
  - pacman: the `local` folder under `DBPath`.
  - Flatpak: the system and user installations' `.changed` files, or else the installation folders.
  - Snap: the highest ID in snapd's `GET /v2/changes?select=all`.
- **Policy and CI:**
  - `deny.toml` also allows MPL-2.0, BSD-3-Clause, Zlib and Apache-2.0 WITH LLVM-exception, which Tauri needs.
    `unused-allowed-license = "allow"` lets one list serve both workspaces.
  - CI adds a second `cargo-deny-action` run for the desktop lock file, plus two jobs, both required by `ci-ok`:
    - `desktop`: WebKitGTK, `npm ci`, `npm test`, `npm audit --omit=dev`, `fmt`, `clippy`, `cargo test`, and
      `tauri build --no-bundle --locked`.
    - `desktop-msrv`: `cargo check` with Rust 1.92.
- **Docs:**
  - Architecture: D50 is new. D39 now describes what was built. D21 lists the licences. The layer diagram and the
    `Source` sketch are updated, and so is the guide's diagram box.
  - Also updated: AGENTS.md (crates, D1–D50, files Housekeeper writes, Rust versions, dependency rule, desktop
    checks), CONTRIBUTING.md (desktop checks), README (status, `scan.json`, building the app), releasing.md (bump the
    desktop crate's version too), the plan and the CHANGELOG.

## Why
Plan 6.1 starts the desktop app. Its first view needs the whole inventory, so it opens on the last scan instead of
waiting for a fresh one, as D39 planned.

The owner chose four things up front, when asked:
- the desktop crate in its own workspace;
- loosening the licence list for Tauri;
- React with Vite;
- updating the local Rust toolchain.

The reasons are recorded in D50. Tauri releases that still build with Rust 1.85 pull in `time` and `quick-xml`
versions with open RustSec advisories, plus unmaintained `unic-*` and `proc-macro-error`. The newest Tauri, which
needs Rust 1.92, passes `cargo deny` advisories. In the root workspace, every CI job would need WebKit and the CLI
would have to move to Rust 1.92.

New dependencies:
- Rust: `tauri` and `tauri-build` 2 (the shell), and `serde` (already used).
- npm: listed above.

## How it was verified
- Root workspace:
  - `cargo fmt --all --check` and the `rustfmt --check` on sources and tools: clean.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
  - `cargo test --workspace --all-features`: all pass, including the new
    `cache::tests::{a_full_scan_is_shown_on_next_start_and_a_partial_one_never_replaces_it,
    a_damaged_or_older_stored_scan_is_ignored, names_the_sources_whose_database_changed_since_the_scan}` and one
    fingerprint test per source (dpkg, rpm, pacman, flatpak, snap).
  - The same tests pass with `cargo +1.85 test --workspace --all-features --locked`.
  - `RUSTDOCFLAGS="-D warnings" cargo doc`: clean.
  - `cargo deny check`: `advisories ok, bans ok, licenses ok, sources ok`.
- Desktop, run locally on Ubuntu 26.04 with Rust 1.100.1 and Node 22.18:
  - `npm ci`, `npm test` (12 tests) and `npm audit --omit=dev` (0 vulnerabilities) pass.
  - In `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`
    pass.
  - `cargo deny --manifest-path crates/desktop/src-tauri/Cargo.toml check`: all ok.
  - `npm run tauri -- build --no-bundle -- --locked` built `housekeeper-desktop` (9.4 MB). The built `index.html` has
    no inline script or style.
  - `cargo +1.92 check --all-targets --locked` in `src-tauri` (what `desktop-msrv` runs): clean.
- Release binary run under Xvfb (X11 backend), with screenshots:
  - With no stored scan, the first-scan list filled in source by source and ended on the Library: 209 items from 9
    sources, 9.1 GB with sizes known for 173 of 209, 4 apps installed more than once. `scan.json` appeared in
    `~/.cache/housekeeper` (931 KB).
  - On the next start the stored scan showed with "Showing the scan from just now. Refreshing…" and "Scanning… 0 of
    11". After `touch ~/.local/share/flatpak/.changed` it said "Changed since then: Flatpak."
  - Under Xvfb's software rendering, the window drew about 1.6 s after launch and the stored scan about 0.6–0.8 s
    after that. On that machine a fresh scan took a few seconds.
  - Clicking a row opened the drawer with the item's details. Escape closed it.
  - Typing `firefox` in search left the one snap.
  - `npm run tauri dev` (the page served by Vite, the same CSP) started the debug build, which opened on the Library
    the same way.

## Known limits and follow-ups
- **Icons:**
  - Apps show coloured letter tiles, not their icons.
  - Theme icons would need a freedesktop icon-theme lookup in the backend and a way to serve those files to the page
    within the CSP.
  - This is left for 6.3 (themes, accessibility).
- **Not ported from the mockup:**
  - The mockup's columns layout and web preview, which need app metadata and websites from Discover (Phase 9).
  - Selection checkboxes and bulk actions.
  - The Open, Remove, Update and Export buttons.
- **Removing from the app is not in any Phase 6 chunk.** 6.2 covers installing, Activity and History. Removal (the
  plan from `show`, leftovers, the operation queue) should be added to 6.2 or a new chunk before v1.
- **Packaging is 6.4:**
  - `bundle.active` is false.
  - The icons are not installed into the `hicolor` theme yet.
  - The app is built from source only.
- **Fingerprint gaps:**
  - Flatpak installations other than the system and user ones (custom `installations.d`) have no fingerprint.
  - The RPM database's SQLite `-wal` file is not part of its fingerprint.
  - Sources without a fingerprint (npm, pipx, cargo…) are refreshed but never named as changed.
