# 0066: Remove and install snaps through the root helper

- **Date:** 2026-11-30
- **Branch / PR:** `fix/snap-root-helper`, #56
- **Plan chunks:** none (a fix to 4.5, 5.5 and 6.2)
- **Commits:** `e9bbd85`, and the commit list

## What changed
- **Snap plans name the root helper** instead of the user:
  - removal is one `RemovePackages` step with the tool `snap` (`snap remove <name>`);
  - installing a `.snap` is one `InstallPackageFile` step with the tool `snap`: `snap install <file>` when the
    store's `.assert` file is beside it (the plan says it is acknowledged first), `snap install --dangerous <file>`
    without one (the plan still flags it).
- **Sources can offer their own package tool to the helper** (`housekeeper-core`): `Source::package_removal` and
  `Source::package_install`, both `None` by default. The helper looks a request's tool up among the platform's tool
  and these, so the native tool's checks and messages are unchanged.
- **`PackageInstall` gains two optional methods:**
  - `companion`: the name ending of a file kept beside the package file that installing it needs too. The helper
    copies it beside its own checked copy and removes both afterwards.
  - `before_install`: a command run before the install command. The helper does not pass its output on (D54).
- **`SnapSource`** implements `PackageRemoval` (`snap list <name>` for "is it installed", `snap remove`) and
  `PackageInstall` (format `snap`, companion `assert`, `snap ack` before installing).
- **Docs:**
  - Decision D54 (new) and D25 (amended) in the [architecture](../architecture/README.md#decisions);
  - the trait table, the `Source` listing and the install-plan paragraph there;
  - the README's install section; the CHANGELOG.
- **`crates/desktop/src-tauri/Cargo.lock`:** `sha2` 0.11.2 → 0.11.3, the same change as #57 (record 0067).
  crates.io yanked 0.11.2 after this branch was opened, and cargo-deny's yanked-crate check failed this pull
  request's `dependencies` job for it.

## Why
Removing Pinta (`snap:pinta`) from the desktop app failed with `error: access denied (try with sudo)`. D25 ran snap
steps as the user so that snapd would ask for authorisation through polkit itself. But snapd's client sets
`Interactive: isStdinTTY` (`cmd/snap` in snapd), so it allows polkit to prompt only when standard input is a terminal.
Housekeeper runs every step with standard input closed, and the desktop app has no terminal at all. So every snap
removal and install failed this way, from the CLI as well.

As the owner asked, these changes now go through the root helper, the one path Housekeeper already uses for changes
that need root. `pkexec` asks for the password in the desktop session and on a terminal alike. The alternative is in
D54.

## How it was verified
- `cargo fmt --all --check`, `rustfmt --check` on the source and tool files, and
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
- `cargo test --workspace --all-features`: all pass. New or changed tests:
  - `the_root_helper_removes_and_installs_snaps_with_snap_itself` (Linux crate, on an Ubuntu fixture). The helper:
    - removes an installed snap with `snap remove`;
    - refuses one `snap list` does not know;
    - installs a `.snap` with its `.assert` from its own copies, without `--dangerous`, and removes both copies.
  - `removal_is_snap_remove_by_the_root_helper` and
    `a_snap_with_its_store_signatures_is_acknowledged_and_one_without_is_flagged_dangerous` (the snap source's
    plans).
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps`: clean.
- The desktop crate: `cargo clippy --all-targets -- -D warnings` in `crates/desktop/src-tauri`.
- On this machine (Ubuntu 26.04, snapd, Pinta installed as a snap), the freshly built CLI's
  `housekeeper remove --dry-run snap:pinta` printed `as root, by Housekeeper's helper: snap remove pinta`; before
  this change it said `as you`.
- **Not run:** removing or installing a snap for real through the new helper. It needs this branch's helper
  installed at `/usr/lib/housekeeper/` (the installed 0.4.0 helper would refuse the tool `snap`) and an
  administrator's password.

## Known limits and follow-ups
- **The AppImage can no longer change snaps.** It is portable and has no root helper (D16, D53); before this change
  it could not change them either, because of the same terminal check.
- **Flatpak system installations may have the same problem.** System Flatpaks are removed as the user with
  `flatpak uninstall --noninteractive --system`, relying on Flatpak's system helper to ask through polkit. Whether
  `--noninteractive` stops that prompt was not checked; it needs a test on a machine with a polkit agent.
- **A snap removal waits for no lock:** the queue knows no `snap` lock. snapd refuses a change that conflicts with
  one in progress, and the step reports that failure.
