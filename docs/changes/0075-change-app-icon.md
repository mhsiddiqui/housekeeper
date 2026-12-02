# 0075: Change an app's menu icon, and put it back

- **Date:** 2026-12-02
- **Branch / PR:** `feat/desktop-app-icon`, see the pull request
- **Plan chunks:** none (asked for by the owner before Phase 7)
- **Commits:** see the pull request

## What changed
- **Desktop app:**
  - An app's details have **"Change icon…"** for its first menu entry the menus show. It opens the desktop's file
    chooser, limited to PNG and SVG images.
  - A review follows: the icon now, the new one, what stands in the way, and the steps. "Change icon" queues it.
  - **"Restore original icon"** shows when a user's copy of the entry hides another; its review puts the app's own icon
    back.
  - Activity, History and the toast name the change ("Icon", "Icon changed", "Changing the icon of…").
- **How it is done** (decision D56, new), on Linux (`desktop::icon_plan`):
  - The image is copied into `~/.local/share/icons/housekeeper/<entry id>/<first 12 of its SHA-256>.<png|svg>`.
  - A copy of the app's entry is written into `~/.local/share/applications/<entry id>`, which menus read before every
    other entry with that id. Its first line is `# Made by Housekeeper with another icon, from <the app's entry>…`.
    The main group's `Icon` names the copied image, its localised `Icon[…]` lines go, and everything else stays.
  - What is in the way goes to the Trash first: an earlier icon's folder, and an earlier copy of the entry (Housekeeper's,
    or the user's own, which the plan names).
  - Putting the icon back moves Housekeeper's copy and the icon's folder to the Trash. It is only planned when the copy
    is Housekeeper's and hides an entry of the app.
  - Only PNG and SVG files of at most 512 KiB are taken; anything else blocks the plan with the reason.
- **Removal:** an app's removal plan now also moves those two to the Trash, after its own steps, so no menu entry is
  left that starts nothing. This is added only when the plan has steps, and not when a step takes them already.
  `Platform::made_for_launcher` names them; `Housekeeper::show` adds them.
- **Core:**
  - `IconChoice`, `IconPlan`, `IconReview`.
  - `Housekeeper::plan_icon`, `icon_still_as_reviewed`, `change_icon`.
  - `Platform::icon_plan` and `made_for_launcher`.
  - A new step, `CopyFile`: it copies, never over anything, and removes the copy when its checksum is not the one
    planned.
  - A new history change, `icon`.
- **Desktop backend:**
  - `plan_icon` and `change_icon` (new commands, with their permissions).
  - `choose_file` takes a purpose: `installer` (any file, from Downloads) or `icon` (PNG and SVG).
  - The worker checks an icon review again (a fresh scan, the same plan) before it runs.
- **CLI:** `housekeeper history` shows `icon`, and plans print `copy … to …`.
- **Docs:**
  - D56, and the desktop section of the [architecture](../architecture/README.md#decisions);
  - the README's desktop and safety sections;
  - the CHANGELOG.

## Why
The owner asked to be able to change an app's icon. The icon is named by the app's menu entry, which its package owns.
Editing that entry would be undone by the next update, and would change a file Housekeeper does not own (D42). A copy
in the user's applications folder is the freedesktop way to change an entry for one user, as menu editors do. The
original stays untouched, and putting the icon back is moving the copy to the Trash.

## How it was verified
- **Rust:** `cargo fmt`, `rustfmt` on the source and tool files, `cargo clippy -D warnings` (workspace and desktop
  crate), `cargo test --workspace`, `cargo doc -D warnings` and `cargo deny`: clean. New tests:
  - `another_icon_goes_into_a_copy_of_the_entry_that_menus_read_first_and_can_be_put_back`, on a fixture:
    - the GIMP entry's plan, carried out, makes the copy the entry menus read, hiding the system's;
    - the icon is the copied image;
    - `Icon[de]` goes, while other groups keep their own `Icon`;
    - `made_for_launcher` names the copy and the folder;
    - putting it back trashes both, after which the system entry and its icon are back and nothing more can be put
      back.
  - `only_a_small_png_or_svg_becomes_an_icon_and_a_users_own_entry_is_named`: a JPEG, a file over 512 KiB and a missing
    file are refused; an `.SVG` is taken; a user's own entry is named as a caution and trashed first.
  - `an_icon_change_copies_only_the_image_reviewed_and_is_recorded`: a copy whose checksum differs from the plan's
    fails and is removed again; with the right checksum both steps are done, and the history records an `icon`
    change.
- **Page:** `tsc --noEmit` clean, `npm test` passes.
- **The release build,** run under Xvfb with a separate home (`HOME=/tmp/hk-home`) and driven with xdotool, with
  screenshots taken:
  - Brave's details showed "Change icon…". The chooser opened as "Choose an icon", filtered to "PNG and SVG images".
  - Picking a 128 × 128 PNG showed the review: the icon now → the new one, and two steps (copy the image, write the
    entry).
  - "Change icon" ran both. The list and the details then showed the new icon, and "Restore original icon" appeared.
  - The written entry starts with the Housekeeper line, its `Icon=` names the copy, and `desktop-file-validate`
    passed on it.
  - `housekeeper history` listed `icon  Brave Web Browser  dpkg:brave-browser  done`.
  - `housekeeper remove --dry-run dpkg:brave-browser` listed, after `apt-get remove --yes brave-browser`, both files
    moved to the Trash.
  - "Restore original icon" showed a review with the two Trash steps. "Put it back" ran them: the applications and
    icon folders were empty again, both items were in the Trash, and the app showed Brave's own icon.

## Known limits and follow-ups
- **The desktop app only:** the CLI cannot change an icon; it only lists the change in the history.
- **One entry per app:** the first entry the menus show. An app with several menu entries keeps the others' icons.
- **A copy is a snapshot:** if the app's own entry changes in an update (a new `Exec`, actions), the copy keeps the old
  text until the icon is put back or changed again.
- **AppImages Housekeeper installed:** changing the icon replaces the entry it wrote with a copy naming the new icon. The
  icon taken out at install stays in `~/.local/share/icons/appimage/<name>` and is no longer trashed with the AppImage.
