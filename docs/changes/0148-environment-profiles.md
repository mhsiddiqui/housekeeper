# 0148: Profiles of the environment

- **Date:** 2026-12-14
- **Branch / PR:** `feat/environment-profiles`
- **Commits:** see the pull request

## What changed
- **Core** (`environment/change.rs`, new `environment/change/profiles.rs`): Housekeeper's record of its entries
  (`environment.json`) gains `profiles` (each with a stable `id`, a name, a note and its own entries) and `active`.
  The files are written from the default entries and then the active profile's, whose variable, alias or folder
  replaces the default's of the same thing. `EnvChange` gains `CreateProfile`, `DeleteProfile`, `RenameProfile` and
  `UseProfile`, and a `profile` field on `SetVariable`, `UnsetVariable`, `SetAlias`, `UnsetAlias`, `AddPath` and
  `RemovePath`: with it the change is to that profile's entry alone and no line of the user's is touched. A secret in a
  profile goes into the keyring under `profile-<id>:<NAME>`. `Housekeeper::profiles()` reads the record for front ends
  (`Profiles`, `ProfileView`, `ProfileEntry`; a secret has no value). The record's schema is 2 only once it holds a
  profile. `Entry::Secret` gains an optional keyring `key`.
- **CLI:** `housekeeper profile` (list, or one profile's entries), `profile new|rename|delete|use`, and `--profile` on
  `env set`, `env unset`, `alias set`, `alias unset`, `path add` and `path remove`.
- **Desktop:** the Environment view opens with a Profiles section: a card for the default and one per profile (its own
  hue, an "In use" mark, what it sets, Use / Stop using / Edit), an empty state before the first profile, and an editor
  under the cards with a group each for variables (marking what a value replaces and what is new), PATH folders and
  aliases, plus Rename, Copy and Delete. A variable or alias line that the profile in use wrote carries its tag in the
  tables and is changed in the profile. New `profile` command for the page (`profiles`, also in the self-test), forms
  for a profile's name and note, contextual button labels in the review. Helpers in `profiles.ts` (hue, summary,
  name check, what the default holds, who wrote a line) are tested.
- **Docs:** D81, the README's command table, CHANGELOG. D80 is in change 0147; this branch does not have it yet.

## Why
Asked for: several profiles in Environment; when one is active only then are its variables used, otherwise the
default. A profile is Housekeeper's own record rather than another file the user edits, so switching is one reviewed,
undoable change (D63) instead of hand edits.

## How it was verified
- Core: five new tests in `profiles.rs` (a profile writes nothing while inactive and replaces the default's value
  while active, then the default comes back; switching and undoing a switch put files and record back; a profile
  secret's keyring key, no value in the JSON, and renaming keeps it; deleting the active profile and copying without
  secrets; clashing, missing and invalid names). `cargo fmt --check`, `rustfmt --check` on sources and tools,
  `clippy -D warnings`, `cargo test --workspace --all-features` (core 175, linux 267) and `cargo doc` all passed.
- CLI, in a private home folder: `env set` of a default value; `profile new work --note …`; `env set`, `path add` and
  `alias set` with `--profile work` changed nothing but the record while inactive; `profile use work --dry-run` showed
  the replaced and added lines; `profile use work` wrote `env.sh` and `60-housekeeper.conf` with the profile's values;
  `profile use default` brought the default's value back; `profile`, `profile work` and `history` showed it.
- Desktop: `npx tsc --noEmit`, `npm test` (144 passed); `src-tauri` `fmt`, `clippy`, `test` (8 passed). The page was
  looked at in headless Chromium with a temporary page that mocked the backend (deleted afterwards): the cards with one
  in use, the editor, the empty state, the new-profile form and the review of using a profile, in the dark and light
  themes.
- Not run: the real desktop window with profiles (the WebKitGTK build), and the menu apps picking a profile up after a
  login.

## Known limits and follow-ups
- A running shell keeps its environment; shells started afterwards get the profile, the menu apps after the next login
  (as for every change, D63).
- A line of the user's that comes after the one loading Housekeeper's file in a startup file still wins over the
  profile; using a profile names the variables such lines set.
- The desktop reads the profiles each time Environment opens and after a change; they are one small file, so they are
  not kept as Storage and Cleanup are (D79). Change 0146 keeps the environment itself; the two merge cleanly.
- Per-terminal profiles (`eval "$(housekeeper profile …)"`) and several profiles at once are not made.
- Profiles are not shown on Home or in the sidebar yet.
