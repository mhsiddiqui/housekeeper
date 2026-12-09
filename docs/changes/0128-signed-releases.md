# 0128: Sign releases, and install Housekeeper's own updates only from signed ones

- **Date:** 2026-12-09
- **Branch / PR:** `feat/signed-releases`, #118
- **Plan chunks:** none (a finding of the review after 0125; hardens 9.2, [0124](0124-self-update.md))
- **Commits:** `09523a2`, and the commit list

## What changed
- **Release key:** a minisign key pair made with `rsign2` (no password). The public key is
  `packaging/release/housekeeper-release.pub` and `RELEASE_KEYS` in `crates/platform/linux/src/own.rs` (a test keeps
  them equal). The secret key is a file in the maintainer's `~/.config/housekeeper-release/` and has to be added as the
  repository secret `MINISIGN_SECRET_KEY` (see "Before the next release").
- **`release.yml`:** the upload job installs `rsign2` 0.6.7, signs `SHA256SUMS` into `SHA256SUMS.minisig`, verifies the
  signature against the public key in the repository, and attaches both. Without the secret the job stops before
  attaching anything: a release is signed or not published.
- **Housekeeper (`own.rs`, new dependency `minisign-verify` 0.3, no dependencies of its own):** `signed_digest` fetches
  `SHA256SUMS` and `SHA256SUMS.minisig` from the release, checks the signature against `RELEASE_KEYS`, and takes the
  file's SHA-256 from that list. A release without the two files, with a signature by another key or over other text,
  or whose list does not name the file, makes the plan blocked with the reason. GitHub's own digest of the file and the
  unsigned `SHA256SUMS` are not trusted for this any more.
- **Docs:** D77, [releasing.md](../development/releasing.md) (the key, replacing it, verifying a download), README,
  plan 9.2's text, CHANGELOG, the Updates banner's wording.

## Why
0124 checked the download against a checksum from the same GitHub release as the file. That catches a corrupted download
and nothing else: whoever can replace a release's files can replace its checksums, and the file is installed as root.
A signature made with a key that never leaves the maintainer (and the release workflow) turns a stolen account or a
replaced release into a refused update.

## How it was verified
- `cargo test -p housekeeper-linux`: with a key made for the tests, the plan takes the digest from the signed list (rpm
  and deb), and is refused for another key, a value that is not a key, no trusted key, no signature file, checksums
  changed after signing, a signed list that does not name the file, and a source the release has no file for.
- The workflow's signing lines run here with the real key and `rsign` 0.6.7 on a copy of 0.7.1's `SHA256SUMS`:
  "Signature and comment signature verified"; and the signature they produced verified in Housekeeper's own code with
  `RELEASE_KEYS[0]` (a scratch test, deleted), failing when one byte of the list changed.
- `cargo deny check` (no new licence), `cargo clippy -D warnings`, `cargo fmt`.

## Before the next release
- Add the secret: **Settings → Secrets and variables → Actions → New repository secret**, name `MINISIGN_SECRET_KEY`,
  value the whole content of `~/.config/housekeeper-release/minisign.key`. Keep a copy of the key somewhere safe: it
  cannot be recovered from the secret.
- Not run: the workflow itself (it runs when a release is published); the first signed release is its test.

## Known limits and follow-ups
- Housekeeper 0.7.1 and earlier do not update themselves, so nothing of this reaches them.
- The packages are not signed one by one; the signed `SHA256SUMS` vouches for them.
- The key has no password: whoever gets the secret can sign.
