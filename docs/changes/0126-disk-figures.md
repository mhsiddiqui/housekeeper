# 0126: Say what each disk figure counts

- **Date:** 2026-12-09
- **Branch / PR:** `fix/disk-figures`, #116
- **Plan chunks:** none (a finding of the review after 0125)
- **Commits:** `798463b`, and the commit list

## What changed
- **Core:** `Package::is_users_choice` (the rule that decides what a list of installed apps shows, moved from the CLI's
  filter; the desktop page keeps its mirror `isUsersChoice`), `StorageItem::listed` set from it, and
  `Storage::listed_installed_bytes`. `STORAGE_SCHEMA` is 2, so an older stored result is measured again.
- **CLI:** `housekeeper storage` adds a line under the total: how much of the own files the apps and tools
  `housekeeper list` shows take, and how much the libraries, runtimes and components.
- **Desktop app:** the Storage view's "Own files" tile says the same; the sidebar says "in apps' own files", Home and
  Installed say "in their own files" (Installed adds that Storage counts settings, caches and what they need).
- **Docs:** README's storage section, CHANGELOG, this record.

## Why
The sidebar said 9.4 GB, Storage 26.5 GB and the command line 31.9 GB for the same machine, with nothing saying why.
They count different things: the first the own files of the listed apps, the second every item's, the third that plus
the folders in the home folder. Only the own files could be split cleanly (a folder two items name is counted for each
of them), so the split is of those.

## How it was verified
- `cargo test` for core (the listed flag and the sums, with a library and a dependency in the stub) and the CLI (the new
  line), `npm test` (the sum over listed items), `cargo clippy -D warnings`, `cargo fmt`.
- On this machine `housekeeper storage --last --json` summed the listed items' own files to 9,545,256,844 bytes, and
  `housekeeper list --json` summed the shown packages' sizes to the same number.

- The release build in a real X window (a temporary home): Storage's Own files tile says "9.4 GB are the apps and tools
Installed lists (the size in the sidebar and on Home); 16.8 GB are libraries, runtimes and other components", and the
sidebar and Home say 9.4 GB in own files. (The command line, run on the real home, has more items: 9.5 GB.)

## Known limits and follow-ups
- The page's rule and the core's are two copies of one four-line rule; a change to one needs the other.
