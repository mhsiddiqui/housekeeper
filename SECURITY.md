# Security policy

Housekeeper runs one small helper as root (`/usr/lib/housekeeper/housekeeper-helper`, started only by `pkexec`). A bug
that lets an unprivileged process make that helper do more than the reviewed change is the kind of problem to report
privately.

## Reporting a vulnerability
Use GitHub's private reporting: **Security → Report a vulnerability** on
[the repository](https://github.com/mhsiddiqui/housekeeper/security/advisories/new). Please do not open a public issue
for it. Say what you ran, what you expected and what happened; a reproduction on a named distribution helps most.

You can expect an answer within a week. Fixes are released as a new version and named in
[CHANGELOG.md](CHANGELOG.md) under **Security**.

## Supported versions
Only the latest release gets fixes.

## Verifying a download
Every release signs its `SHA256SUMS` with minisign; the public key is
[packaging/release/housekeeper-release.pub](packaging/release/housekeeper-release.pub). How the helper limits what it
does is described in decision D40 of [docs/architecture/README.md](docs/architecture/README.md).
