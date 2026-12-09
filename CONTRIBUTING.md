# Contributing

## One branch per task
Every task is done on its own branch and merged through a pull request, so each
change can be tracked and reviewed on its own.

1. Start from an up-to-date `main`: `git switch main && git pull`.
2. Create a branch named after the task: `<type>/<short-description>`, for example
   `feat/desktop-entries`, `fix/snap-timeout`, `ci/release-pipeline`, `docs/install-guide`.
   Types: `feat`, `fix`, `refactor`, `test`, `ci`, `docs`, `chore`.
3. Commit in small steps with [Conventional Commits](https://www.conventionalcommits.org/) subjects
   (`feat(linux): …`, `ci: …`).
4. Update the documentation the change affects, in the same branch (the full table is in
   [docs/README.md](docs/README.md#which-document-to-update)):
   - [docs/changes/](docs/changes/README.md): a new change record. **Every branch has one.**
   - [CHANGELOG.md](CHANGELOG.md): an entry under **Unreleased** when users would notice.
   - [README.md](README.md): when usage or installation changes.
   - [docs/architecture/README.md](docs/architecture/README.md): when a design decision is made or changed.
5. Push the branch and open a pull request **against `main`**, never against another branch. CI runs only for pull
   requests into `main` and pushes to `main`; a pull request into another branch is merged untested and does not reach
   `main`. Merging is blocked until the `ci-ok` check is green, which requires every CI job to pass
   ([repository settings](docs/development/repository-settings.md)). If your work needs another branch that is not
   merged yet, wait for it to land in `main` and start from there.

AI coding agents follow the same rules, summarised in [AGENTS.md](AGENTS.md).

## Licence of contributions
Housekeeper is licensed under [GPL-3.0-or-later](LICENSE). By submitting a contribution you agree that it is
licensed under the same terms. Do not copy code from projects under licences that are incompatible with the GPL.

## Build from source
You need Rust 1.85 or newer (the minimum the workspace promises, `rust-version` in `Cargo.toml`).

```sh
git clone https://github.com/mhsiddiqui/housekeeper.git
cd housekeeper
cargo build --release -p housekeeper-cli
./target/release/housekeeper list
```

`scripts/build-desktop.sh` then `scripts/package.sh` build the same packages and AppImage as a release; what they need
is under "Packages on real distributions" below. The desktop app alone is under "The desktop app".

## Checks
CI runs all of these on every pull request into `main` ([ci.yml](.github/workflows/ci.yml)). To run them locally:

```sh
cargo fmt --all --check
# cargo fmt cannot see these files (build.rs declares them):
rustfmt --check crates/platform/linux/src/sources/*.rs crates/platform/linux/src/tools/*.rs
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
cargo deny check                       # https://github.com/EmbarkStudios/cargo-deny
```

### The desktop app
`crates/desktop` is its own Cargo workspace (decision D50): a React page built by Vite, and the Tauri crate in
`crates/desktop/src-tauri`, which needs Rust 1.92 or newer. You need Node.js 22 and WebKitGTK's development files
(`sudo apt install libwebkit2gtk-4.1-dev librsvg2-dev` on Debian and Ubuntu, `sudo dnf install webkit2gtk4.1-devel
librsvg2-devel` on Fedora). CI runs:

```sh
cd crates/desktop
npm ci && npm test && npm audit --omit=dev
(cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)
cargo deny --manifest-path src-tauri/Cargo.toml --config ../../deny.toml check
npm run tauri build -- --no-bundle     # the release binary, src-tauri/target/release/housekeeper-desktop
```

`npm run tauri dev` starts the app with the page served by Vite, reloading as you edit.

### Packages on real distributions
CI builds the desktop app on Ubuntu 22.04 and the packages ([packages.yml](.github/workflows/packages.yml)) and, inside
a container per distribution and architecture, installs them with the native package manager, checks Housekeeper
against the real package database and removes them again ([scripts/test-package.sh](scripts/test-package.sh)), then
installs them again with the libraries they recommend and checks the desktop app finds them all
([scripts/test-desktop.sh](scripts/test-desktop.sh)). It also starts the AppImage on a virtual display
([scripts/test-appimage.sh](scripts/test-appimage.sh)) and builds the AUR package from the checkout
([scripts/test-aur.sh](scripts/test-aur.sh)). To reproduce them locally:

```sh
rustup target add x86_64-unknown-linux-musl   # once
scripts/build-desktop.sh                       # the desktop app and its AppImage, into dist-desktop/
scripts/package.sh                             # needs nfpm (https://nfpm.goreleaser.com) and musl-gcc (musl-tools)
docker run --rm -v "$PWD/dist:/dist:ro" -v "$PWD/scripts:/scripts:ro" fedora:latest \
  sh -c 'sh /scripts/test-package.sh /dist && sh /scripts/test-desktop.sh /dist'
sh scripts/test-appimage.sh dist               # needs xvfb-run
```

A desktop app built on a newer system than the one you test on fails `test-desktop.sh` (its glibc is too old); CI
builds it on Ubuntu 22.04 for that reason (decision D53).

## Code
- Read [docs/architecture/README.md](docs/architecture/README.md) first. A new way of installing software is one new
  file in `crates/platform/linux/src/sources/` implementing `Source` and `LinuxSource` and calling
  `register!(<Type>);`; it registers itself, nothing else changes ([how](docs/architecture/guide.html#new-provider)).
  Sources never import from each other; code they share lives outside `sources/`.
- Sources read the machine only through `Host` (logical paths, injected command runner), so every source is tested
  with fixture files and recorded command output.
- Tests should catch bugs a user would notice: wrong install reason, missed packages, crashes on unusual input.
