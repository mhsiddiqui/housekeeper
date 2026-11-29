# 0062: Settings, first-run setup, light theme and app icons in the desktop app

- **Date:** 2026-11-29
- **Branch / PR:** `feat/desktop-settings-themes`, #52
- **Plan chunks:** 6.3 (see [plan](../planning/plan.md))
- **Commits:** `5515d3c`, `dc681d5`, `a13c3e4`, and the commit list

## What changed
- **Themes:** every colour the page uses is a CSS variable, in one dark set and one light set, chosen by `data-theme`
  on `<html>`. "Follow system" follows `prefers-color-scheme` live. The saved theme is applied in `main.tsx` before
  the first render.
- **Settings view** (sidebar, gear icon), only what can be changed:
  - Appearance: follow system, dark or light, as three buttons in a row with icons (a radio group underneath, so the
    arrow keys and screen readers work as for radios).
  - Installed list, one row per setting with a switch on the right:
    - Components can be shown by default.
    - Each available source can be shown in Installed or not. A hidden source drops out of the counts, chips, table,
      stats and "installed twice", but it is still scanned and still shows in Activity and History.
  - Controls: on/off settings (these and the Library's "Show components") are switches (`role="switch"`); choices of
    things (a removal's leftover folders) are checkboxes, drawn as a rounded box with the theme's check mark. Both are
    plain inputs styled with CSS, in both themes; the switch's knob is a gradient, which every engine draws.
  - The two cards are stacked in one column (at most 760 px wide); side by side, the short one left a gap.
  - Settings live in `localStorage`; unreadable values fall back to the defaults (`settings.ts`).
- **Help & about view** (sidebar, below Settings), what there is to read:
  - Keyboard shortcuts, on the page (the same list as the `?` dialog).
  - Getting started: show the welcome again, and the version.
  - Safety and privacy (facts), with the root helper's status.
  - Files Housekeeper keeps.
  - Command line: every `housekeeper` command with what it is for, `--json` on all of them, and `--help`.
  - This computer: the system and every source, available or not and why, in two columns.
  - Layout: two stacks of cards of about equal height, then the command line and this computer across the width.
    Below 900 px everything is one column.
- **First-run setup:** shown until done. It covers:
  - what Housekeeper does;
  - what it found on this system;
  - whether the root helper is ready, and what fails until it is;
  - privacy;
  - the theme.

  It can be shown again from Help & about.
- **Keyboard shortcuts dialog:** `?`. `/` now focuses search from every view.
- **App icons:**
  - Each icon name is asked of the backend once, in batches of at most 512, and kept for the session (`icons.ts`).
  - A package without an icon uses its first visible menu entry's icon.
  - Menu entries in the drawer show their icons too.
  - Letter tiles remain the fallback.
- **Root helper warning:** the removal and file reviews warn when a step needs the root helper and it cannot be
  reached. The button stays enabled.
- **Accessibility:**
  - One dialog component for setup, shortcuts and the removal review: focus is trapped, returned on close, and Escape
    closes it.
  - One polite live region for scan and change status.
  - `h2` for dialog and card headings.
  - Transitions are off under `prefers-reduced-motion`.
  - The active chip and nav item are bold as well as coloured.
  - Contrast fixes: the dark theme's dim text and several source colours were below 4.5:1 and are lighter now, and
    letter tiles are darker.
- **Simulation labels:** the package manager's command in review labels ("`apt-get --simulate remove` would remove")
  is now shown as code, not with its backquotes.
- **Backend:**
  - `about`: version, system, every source with its availability, root helper status, and kept files.
  - `icons`: names in, `data:` URIs of the found images out; at most 512 per call. It uses the `base64` crate, which
    was already in the lock file through Tauri.
  - `RemovalReview` and `FileReview` gain `root_helper`.
  - The capability allows the two new commands by name.
- **Core:**
  - `RootHelper::unavailable` (default `None`) and `Housekeeper::root_helper_problem`.
  - `Housekeeper::kept_files` (`history::KeptFiles`).
  - `Platform::icon_file` (default `None`) and `Housekeeper::icon` (new `icon` module), which reads PNG or SVG, at most
    `ICON_LIMIT` (512 KiB).
- **Linux:**
  - `Pkexec` gives its reasons through `unavailable` before anything is asked, and `ask` uses the same checks.
  - New `icons.rs` looks a name up in `hicolor`: under `~/.icons` and each XDG data directory's `icons`, scalable
    first, then the large sizes, then `/usr/share/pixmaps`. An absolute name is used only if it is a PNG or SVG file;
    a relative name with a `/` is refused.
- **Docs:**
  - Architecture: D52 (new); the `Platform` and `RootHelper` rows; the desktop app section.
  - AGENTS.md (D1–D52), README (settings folder, setup, Settings) and CHANGELOG.

## Why
Plan 6.3 is first-run setup, settings, accessibility and the light and dark themes. Apps' own icons were left open by
6.1 for this chunk. D52 records where the settings live (the page's own storage, since no setting changes what
Housekeeper does) and how icons reach a page whose CSP allows no images from disk.

## How it was verified
- Root workspace:
  - `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
    `cargo test --workspace --all-features` and `cargo doc` with `-D warnings`: all pass.
  - New tests:
    - `icon::tests::reads_png_and_svg_icons_and_refuses_other_or_oversized_files`
    - `icons::tests::{prefers_scalable_then_large_icons_then_pixmaps,
      absolute_paths_must_be_images_and_relative_paths_are_refused}`
    - `elevate::tests::a_dismissed_password_prompt_or_a_missing_helper_is_said_plainly`, extended for `unavailable`
  - `cargo deny check` on both lock files: all ok.
- Desktop:
  - `npm run build`, `npm test` (40 tests, including the new `settings.test.ts` and `icons.test.ts`) and
    `npm audit --omit=dev` (0 vulnerabilities).
  - In `src-tauri`: `cargo fmt --check`, `clippy --locked -D warnings` and `cargo test --locked`.
  - `npm run tauri -- build --no-bundle -- --locked`.
- Accessibility: axe-core, run by the page's author in headless Chromium against the built page with a fake backend,
  over every view and dialog in both themes. It found 11 violations before and 0 after in each theme. The harness was
  deleted, and axe-core is not a dependency.
- The release binary under Xvfb, with a throwaway `HOME` and XDG folders, checked by screenshot:
  - The welcome listed the sources (Debian packages 1.23.7, Flatpak 1.16.6, Snap 2.77.1, AppImage and by hand
    available; the others not here). It said the root helper is not installed (`/usr/lib/housekeeper/housekeeper-helper`)
    and what fails until it is.
  - Installed showed real icons (App Center, AppFlowy, ArtCraft, Baandar), with letter tiles for packages without one.
  - Settings rendered in dark. Choosing Light switched at once, and the choice was still in effect after a restart.
  - The drawer showed AppFlowy's icon in its header and beside its menu entry.
  - "Remove…" on a Debian package (planned only, not carried out) showed the steps with "Administrator (asks for your
    password)", the simulation and the root helper warning.

## Known limits and follow-ups
- **Icon themes:** only `hicolor` and `/usr/share/pixmaps` are searched, not the user's own icon theme (D52). An app
  that ships its icon only in another theme, or only as XPM, keeps its letter tile.
- **Install review:** the file review has no icon, since inspecting a file does not read its icon.
- **Theme on start:** someone whose saved theme differs from the system's could see one frame of the other theme
  before the page's script runs. Avoiding that needs an inline script, which the CSP forbids.
- **Language:** English only. Translations are not in Phase 6.
