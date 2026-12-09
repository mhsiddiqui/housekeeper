# Releasing

A release is a GitHub release with a `vX.Y.Z` tag. Publishing it runs [release.yml](../../.github/workflows/release.yml),
which:

1. checks that the tag matches `version` in the root `Cargo.toml`;
2. builds the desktop app and its AppImage on Ubuntu 22.04 and static CLI binaries, for x86_64 and aarch64, and
   packages them ([packages.yml](../../.github/workflows/packages.yml));
3. installs, runs and removes the packages on every supported distribution, starts the AppImage, and builds the AUR
   package from source (same tests as CI);
4. signs `SHA256SUMS` with the release key and attaches the packages, the AppImages, `SHA256SUMS` and
   `SHA256SUMS.minisig` to the release.

If any distribution fails, nothing is attached; fix it, then re-run the workflow from the Actions tab. A release is
signed or it is not published: without the repository secret below, the workflow stops before attaching anything.

## The release key (once)
Housekeeper installs a newer Housekeeper only from a release whose `SHA256SUMS` carries a valid
[minisign](https://jedisct1.github.io/minisign/) signature, `SHA256SUMS.minisig`, by a key built into it (decision D77,
`RELEASE_KEYS` in `crates/platform/linux/src/own.rs`). The public key is
[packaging/release/housekeeper-release.pub](../../packaging/release/housekeeper-release.pub); the secret key is kept by
the maintainer and the repository secret `MINISIGN_SECRET_KEY` holds a copy: the whole text of the key file, two lines,
**Settings → Secrets and variables → Actions → New repository secret**. The key has no password, so the secret is all
there is to protect.

```sh
cargo install rsign2 --locked        # a minisign-compatible tool; minisign itself works too
rsign generate -W -p housekeeper-release.pub -s minisign.key
```

To replace the key, add the new public key to `RELEASE_KEYS` **before** the first release signed with it, keep the old
one for as long as installed versions that know only it should still update, and change the file and the secret. A lost
or leaked key is replaced the same way, with the old key removed from `RELEASE_KEYS` once the new one is out.

Anyone can check a download: `rsign verify -p housekeeper-release.pub -x SHA256SUMS.minisig SHA256SUMS`, or
`minisign -Vm SHA256SUMS -p housekeeper-release.pub`, and then `sha256sum -c SHA256SUMS`.

## Steps
1. On a branch `chore/release-X.Y.Z`:
   - set `version = "X.Y.Z"` under `[workspace.package]` in `Cargo.toml` and run `cargo check` to update `Cargo.lock`;
     set the same `version` in `crates/desktop/src-tauri/Cargo.toml`, its own workspace (D50), and run `cargo check`
     there to update its `Cargo.lock`; set `pkgver=X.Y.Z` (and `pkgrel=1`) in `packaging/aur/PKGBUILD` (CI checks it
     matches); add `<release version="X.Y.Z" date="YYYY-MM-DD"/>` at the top of `<releases>` in
     `packaging/linux/io.github.mhsiddiqui.housekeeper.metainfo.xml`;
   - in `CHANGELOG.md`, rename **Unreleased** to `X.Y.Z (YYYY-MM-DD)` and add a new empty **Unreleased** section;
   - add a change record in [docs/changes/](../changes/README.md) for the release.
2. Open a pull request, wait for CI, merge. Note the merge commit: the release is built from it, even if other pull
   requests are merged after it.
3. Tag that commit and push the tag (pushing a tag runs no workflow):

   ```sh
   git fetch origin
   git tag -a vX.Y.Z <merge-commit> -m "Housekeeper X.Y.Z"
   git push origin vX.Y.Z
   ```

   Do not let GitHub create the tag: it tags the tip of `main`, which may already hold work the changelog lists under
   **Unreleased** (0.2.0 was first published that way and withdrawn, change 0052).
4. On GitHub: **Releases → Draft a new release → Choose a tag →** the existing `vX.Y.Z`. Title `Housekeeper X.Y.Z`,
   the changelog section as the description, **Publish release**.
5. Watch the **Release** workflow; the assets appear on the release when it finishes. Then download them, check
   `sha256sum -c SHA256SUMS` and the binary's `--version`, and record the release in a change record.
6. Publish to the AUR: in `packaging/aur`, run `updpkgsums` (it downloads the tag's source tarball and puts its
   checksum in `sha256sums`) and `makepkg --printsrcinfo > .SRCINFO`, commit the `PKGBUILD` change to `main` through a
   pull request, and push `PKGBUILD` and `.SRCINFO` to `ssh://aur@aur.archlinux.org/housekeeper.git` (needs the
   maintainer's AUR account and SSH key).

If a published release turns out to be wrong, delete the release on GitHub (with its assets), then delete and recreate
the tag (`git push origin :refs/tags/vX.Y.Z`), and publish again. Anyone who downloaded in between has the old build,
so say so in the change record.

Versions follow [Semantic Versioning](https://semver.org/). Before 1.0, minor versions may change the JSON output
(its `schema` field is bumped when they do).

## What gets attached
| File | For |
|---|---|
| `housekeeper_X.Y.Z-1_amd64.deb`, `…_arm64.deb` | Debian, Ubuntu and derivatives |
| `housekeeper-X.Y.Z-1.x86_64.rpm`, `….aarch64.rpm` | Fedora, RHEL/AlmaLinux/Rocky, openSUSE |
| `housekeeper-X.Y.Z-1-x86_64.pkg.tar.zst` | Arch Linux and derivatives |
| `housekeeper-X.Y.Z-<arch>.AppImage` | The desktop app on any distribution, portable (no root helper) |
| `housekeeper-X.Y.Z-<arch>-linux.tar.gz` | Anything else, including image-based systems (Silverblue) |
| `SHA256SUMS` | Checksums of all of the above |
| `SHA256SUMS.minisig` | Its signature, by the release key |

The CLI and the root helper are statically linked (musl), so one build runs on all distributions regardless of their
glibc. The desktop app links the system's WebKitGTK 4.1 and glibc 2.35 or newer; the packages recommend its libraries
(decision D53).

## Not yet automated
- Signing the packages themselves (the `.deb`, `.rpm` and Arch package carry no signature of their own; the signed
  `SHA256SUMS` vouches for them, which Housekeeper's own updates check).
- Publishing to a Fedora COPR or an apt repository: packages are attached to the release only. The AUR is updated by
  hand (step 6).
