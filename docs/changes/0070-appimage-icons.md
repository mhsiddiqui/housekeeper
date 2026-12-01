# 0070: Icons for DwarFS AppImages, a generic icon otherwise

- **Date:** 2026-12-01
- **Branch / PR:** `fix/appimage-icons`, see the pull request
- **Plan chunks:** none (a fix to 5.3)
- **Commits:** see the pull request

## What changed
- **DwarFS AppImages get their icon** (`sources/appimage.rs`; decision D55, new). When the image after the AppImage's
  ELF part starts with `DWARFS`, the install plan:
  1. makes `~/.local/share/icons/appimage/<name>/`;
  2. writes the menu entry, which names `<name>.png` in that folder;
  3. runs the AppImage's own runtime there, with `env -C <folder> <AppImage> --appimage-extract .DirIcon`;
  4. moves `squashfs-root/.DirIcon` to `<name>.png`.

  A caution says, before anything runs, that the AppImage's own program will be run.
- **`inside`** now tells a DwarFS image (the runtime can extract it) from what stops reading otherwise: no
  `unsquashfs`, a type 1 image, a damaged one. Those keep the plain entry, and their caution now says the entry has a
  generic icon.
- **A generic icon:** an entry with no icon of its own now has `Icon=application-x-executable`, the desktop's program
  icon. `desktop::appimage_entry` always takes an icon, and replaces the one the carried entry names.
- **`Host::read_at`** (core, new): bytes from an offset. It reads the image's first bytes without reading the whole ELF
  part.
- **"anylinux" is a platform word in file names:** `Pinta-3.1.2-anylinux-x86_64.AppImage` is Pinta 3.1.2.
- **Packages** (`packaging/nfpm.yaml`): squashfs-tools is recommended by the `.deb` and `.rpm` and optional on Arch. The
  `PKGBUILD` already listed it.
- **Docs:**
  - D55 and the install paragraph in the [architecture](../architecture/README.md#decisions);
  - the README's install section, whose line about Snap files being installed as the user was out of date since
    [0066](0066-snap-root-helper.md);
  - the CHANGELOG.

## Why
Pinta installed from `Pinta-3.1.2-anylinux-x86_64.AppImage` (pkgforge-dev) had no icon in the menu. The file's image,
at offset 1507016 right after its ELF part, starts with `DWARFS`: uruntime packs it as DwarFS, not SquashFS. So
`unsquashfs -lls` failed ("Can't find a valid SQUASHFS superblock"), and the plan fell back to an entry named after the
file with no `Icon`. It said so only in an unsquashfs error.

The owner chose running the AppImage's own extractor once after confirmation over the alternatives: a DwarFS reader
in Rust, or using `dwarfsextract` only where installed. The DwarFS tools are in the AUR but not in Debian, Ubuntu or
Fedora. The generic icon, the clearer note, the version and the squashfs-tools recommendation were chosen with it.

## How it was verified
- `cargo fmt`, `rustfmt` on the source files, `cargo clippy --workspace --all-targets --all-features -D warnings`:
  clean.
- `cargo test --workspace --all-features`: all pass. New or changed tests:
  - `a_dwarfs_appimage_gives_its_icon_to_its_own_extractor_after_the_menu_entry`: the steps in order, the entry naming
    `krita.png`, and the extractor run only after the entry is written;
  - `without_unsquashfs_…`: the plain entry now has the generic icon;
  - the file-name case for `anylinux`;
  - `appimage_entry`'s test, with an icon always given.
- On this machine (Ubuntu 26.04, squashfs-tools installed), with the Pinta file named above (SHA-256 `d47cbfb7…`):
  - Running `Pinta.AppImage --appimage-extract .DirIcon` in a scratch folder by hand took 0.2 s. It made `AppDir/` with
    `.DirIcon` (a 96 × 96 PNG) and the link `squashfs-root -> ./AppDir` (uruntime 0.8.1).
  - `housekeeper inspect` showed the six steps and the caution, with version `3.1.2`.
  - `housekeeper install --yes` did all six steps. `~/.local/share/icons/appimage/pinta/pinta.png` is the PNG, the entry
    names it, and `desktop-file-validate` passed on the entry.
  - `housekeeper list --json` gives Pinta 3.1.2 with that icon.
  - `housekeeper remove --dry-run` lists the AppImage, its entry and the icon folder.
  - Pinta was left installed.
- **Not run:**
  - an AppImage with uruntime's metadata sidecar; it is read by the existing `unsquashfs` path at the same offset;
  - an AppImage built with the classic type 2 runtime and DwarFS (none is known);
  - the package recommendation in a distribution container (CI's package jobs install with recommends).

## Known limits and follow-ups
- **The entry of a DwarFS AppImage is plain:** named after the file, without the carried entry's categories, MIME types
  or actions. Plan steps are fixed when reviewed, and the carried entry cannot be read before the extractor runs.
- **The extractor's own failure** leaves the app installed with its menu entry, but the install is recorded as failed.
- **`.DirIcon` is taken to be a PNG,** as the AppImage specification says. One that is an SVG would be named `.png`;
  desktops sniff the content, but Housekeeper's own icon reader goes by the name.
