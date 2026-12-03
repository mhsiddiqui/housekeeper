# 0086: Find updates of AppImages, and let the user name where they are published

- **Date:** 2026-12-03
- **Branch / PR:** `feat/downloaded-app-checks`, #N
- **Plan chunks:** 7.8 (see [plan](../planning/plan.md))
- **Commits:** short hashes, oldest first (fill in before merging)

## What changed
`housekeeper updates` now checks AppImages (D61). An AppImage is looked up where its own update information says
(the AppImage specification's `zsync` and `gh-releases-zsync`), or where the user says with the new `housekeeper
update-source`.

- **Core:**
  - New `update_source.rs`: `UpdateSource` (a GitHub repository `owner/name` and a file name pattern).
    - Kept by `source:id` in `$XDG_STATE_HOME/housekeeper/update-sources.json` (schema 1).
    - Read with `update_sources(host)` and `update_source(host, package)`.
    - Set with `Housekeeper::set_update_source`, refused as `Housekeeper::refuses_update_source` says.
  - `Updater::takes_update_source` (default false): only such an updater accepts a source.
  - `Host::fetch_start(url, bytes)`: the start of a file, asked for with `Range` and cut when the whole comes.
    Cached like `fetch`, under its own key.
  - `HttpsClient` reads an answer as bytes and makes text of it lossily, so a `.zsync` header with binary after it is
    readable.
- **Linux, shared:**
  - New `elf.rs`: the section header table of 32- and 64-bit ELF files of either byte order, and one named section's
    bytes. `elf_end` moved here from `squashfs.rs` as `elf::end`.
  - New `zsync.rs`: the `.zsync` header (`Filename`, `URL`, `SHA-1`), the new build's address (`URL` relative to
    the `.zsync` file), and a file's SHA-1, read 1 MiB at a time.
  - `published::github_release`: a release, latest or by tag, with its files. `Lookups::answered` records a lookup that
    decides for itself.
- **AppImage source:**
  - **Update information:** the `.upd_info` section (up to its first NUL) of a type 2 AppImage.
    - `zsync|<https URL>` and `gh-releases-zsync|owner|repo|tag|pattern` are looked up (`latest` is the latest
      release).
    - A `.zsync` file's header gives the build's SHA-1. The build is an update when it differs from the installed
      file's.
    - The version shown is the release's tag (without `v`), else the version in the build's file name.
  - **A source the user set** takes the place of the update information.
    - The latest GitHub release's file matching the pattern is used. When several match, files for another processor
      (`arm64`, `aarch64`, `armhf`, `i686`…, against the AppImage's ELF machine) are dropped.
    - It is an update when the tag's version is newer than the one in the file's name, or, when the name has none,
      when the names differ.
  - **Warnings:** an `http://` address or an unknown kind of update information, a file that cannot be read, and, in
    one warning, the AppImages that say nowhere, pointing at `update-source`.
  - **Plans:** each update's plan is blocked with the new build's address, saying to download it, install it with
    `housekeeper install` and remove the old file. Downloading and installing it is 7.9.
- **CLI:** `housekeeper update-source <id or name> [--github owner/name [--pattern GLOB]] [--clear]`.
  - Without options, shows what is set.
  - The default pattern is the file's name with its version as `*`.
  - Items whose source finds its own updates are refused (exit 1).
- **Dependencies:** `sha1` 0.10 (RustCrypto, MIT OR Apache-2.0, the family of the `sha2` already used): zsync names
  builds by SHA-1.
- **Docs:** plan 7.8 ✅; D61 gains what 7.8 decided; the `Updater` row now lists every updater looked up on the web
  (7.7's were missing) and the paragraph under "Updates" names AppImages; README ("What can be updated?" and the usage
  list) and CHANGELOG.

## Why
Plan chunk 7.8, split from 7.7 in change 0085: apps from downloaded files have no package manager to ask, and many
AppImages say in their own file where their builds are published.

Decisions taken while building it:

- **A build is new when its SHA-1 differs, not when its version is higher.** That is how AppImageUpdate decides.
  Builds of one version are often republished (the pkgforge-dev builds tagged `3.1.2@<date>`), and many file names
  carry no version.
- **Only the `.zsync` header is fetched.** The block checksums after it run to megabytes. The full update itself is
  for 7.9.
- **The user's source is a GitHub repository and a file name pattern**, as D61 decided. A version in the tag is
  compared with the one in the file name, the only installed version an AppImage has. Files for another processor are
  dropped because projects publish an `arm64` build beside the x86_64 one under the same name (Obsidian does).
- **The plan is blocked until 7.9**, with the address of the new file, so `update --dry-run` already says where it
  is.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check` (both
  workspaces): clean, all pass (94 core and 239 Linux tests). The desktop crate's `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings` pass. New tests:
  - **core:** a source is kept for an app whose updater takes one and cleared again; a source that finds its own
    updates takes none; repository and pattern checks; the start of a file is asked for with `Range` and cut.
  - **elf:** the section header table's end (moved); a section found by name, a missing one, a file that is no ELF.
  - **zsync:** a header as zsyncmake writes it; the build's address resolved against the `.zsync` file's; a file's
    SHA-1.
  - **AppImage:**
    - A `gh-releases-zsync` AppImage whose build's SHA-1 differs is an update, with the release's tag.
    - A chosen repository's newer tag is an update, and its `arm64` file is dropped.
    - An AppImage without update information is named in one warning.
    - The plans are blocked with each new file's address.
    - The installed build itself is no update; an `http://` address is a warning.
- **This machine (Ubuntu 26.04), as the user, debug build:** `housekeeper updates` found Pinta
  (`~/Applications/Pinta-3.1.2-anylinux-x86_64.AppImage`, `gh-releases-zsync` of pkgforge-dev/Pinta-AppImage)
  3.1.2 → `3.1.2@2026-12-03_1796288121` from github.com. `update --dry-run Pinta` was blocked with the new build's
  address. It took about 70 seconds, most of it hashing the file in the debug build. Nothing was changed.
- **Ubuntu 24.04 container, as a user, musl release build**, with two downloaded AppImages in `~/Applications`:
  `Pinta-3.1.2-anylinux-x86_64.AppImage` from the 2026-11-02 build, and `Obsidian-1.15.0.AppImage`.
  - **`housekeeper updates`:**
    - Pinta was found: its file's SHA-1 differed from the latest build's.
    - Warning: "Obsidian says nowhere where newer releases are, so it is not checked; `housekeeper update-source` can
      name the GitHub repository that publishes one".
  - **`housekeeper update-source Obsidian`:** "No update source is set for Obsidian.", exit 0.
  - **`--github obsidianmd/obsidian-releases`:** exit 0. The pattern was `Obsidian-*.AppImage`, and the state file
    held it under `appimage:/home/u/Applications/Obsidian-1.15.0.AppImage`.
  - **The next check:** found Obsidian 1.15.0 → 1.15.1 from `github.com/obsidianmd/obsidian-releases`. The release also
    has `Obsidian-1.15.1-arm64.AppImage`, which the pattern matches too.
  - **`update --dry-run Pinta Obsidian`:** exit 1, both plans blocked with the new files' addresses
    (`…/download/v1.15.1/Obsidian-1.15.1.AppImage`).
  - **`--clear`:** "No update source is set for Obsidian now.", exit 0.
  - **Found in that run:** `update-source dpkg:bash --github a/b` complained about bash's file name instead of saying
    that dpkg finds its own updates. The check now comes first (`Housekeeper::refuses_update_source`). On this machine,
    after the change, the same command said "bash comes from dpkg, which finds its own updates" and exited 1.

## Known limits and follow-ups
- **Type 1 AppImages** keep their update information elsewhere (in the ISO 9660 image) and are not read.
- **Only GitHub** can be named with `update-source`; `pling-v1-zsync` and other kinds of update information are not
  read.
- **A renamed or replaced file loses its source**, since the source is kept by the file's path; 7.9, which replaces
  the file, carries it over.
- **Hashing a large AppImage** takes a moment on every check (a few hundred megabytes are read).
- **Installing the new build** is 7.9.
