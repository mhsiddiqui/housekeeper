# 0132: Split the documentation into a user README and developer docs

- **Date:** 2026-12-09
- **Branch / PR:** `docs/cleanup-user-dev-docs`, #122
- **Commits:** see the pull request

## What changed
- **README.md** rewritten for users: what it does and why, what it finds, install (packages, AppImage, tarball),
  a quick start, the desktop app, safety and privacy, a one-table command reference, supported distributions. About
  150 lines instead of about 1,060. The long per-command walkthroughs, sample outputs, exit-code lists and JSON notes
  are gone from it; `housekeeper <command> --help` carries the same detail (checked against the built binary).
- **Removed from `docs/`:** `planning/plan.md` (phase and chunk status), `design/mockup/` (the pre-implementation
  HTML mockup) and `product/spec.md` (a pre-implementation wishlist that no longer matches the product: it still
  described a tracked terminal, Discover, backup and a Roadmap, all dropped or put off in changes 0114, 0120 and 0123).
  The decisions it held are in [architecture](../architecture/README.md); the removed files stay in git history
  (`git show 5e3ba2e:docs/planning/plan.md`).
- **`docs/` now holds** the architecture and decisions, the development guides, and these records.
- **Links fixed:** `AGENTS.md` (no plan step or chunk-status checkbox; decisions are D1–D77, not D1–D66),
  `CONTRIBUTING.md`, `docs/README.md`, `docs/changes/TEMPLATE.md` (no "Plan chunks" line), the decision D50 text and a
  comment in `crates/desktop/src/styles.css` that named the mockup. The "Plan chunks" column of the records table is
  now "Area".
- **Not changed:** older change records still link to the removed files. Records are not rewritten after merging; the
  note in the records index says how to read them.

## Why
The README had grown into a second manual that was hard to scan, and `docs/` mixed what developers need with design
material from before the code existed. Agents that read the old spec or plan would have been told about features that
do not exist.

## How it was verified
- `grep` for `planning/plan`, `design/mockup`, `product/spec`, `plan.md` and `mockup` outside `docs/changes/0*`: no
  matches left.
- Every flag and command in the README's command table checked against `housekeeper --help` and each subcommand's
  `--help` from the built binary.
- Run after the last code-adjacent edit: see the pull request's CI (`ci-ok`). Only a CSS comment changed in code.

## Known limits and follow-ups
- About 57 older change records contain links to the removed files; they are history and were left alone.
- The README states no version number; the release badge shows it.
