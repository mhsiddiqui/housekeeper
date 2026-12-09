# 0120: Drop Phase 12 (backup and other platforms) from the plan

- **Date:** 2026-12-09
- **Branch / PR:** `docs/drop-phase-12`, #110
- **Plan chunks:** Phase 12 (removed; see [plan](../planning/plan.md))
- **Commits:** `5d14932`, and the commit list

## What changed
- **Plan:** Phase 12 is removed; Discover (Phase 9) is the only phase left.
- **Docs:** D15 no longer promises an optional Gist backup; the architecture diagram's "later" macOS/Windows crates
  are "if someone writes it"; the product spec marks section 19 dropped; README's "Next" says discovery.

## Why
Decided with the owner. A "secret" Gist is unlisted, not private, and holds a list of what the computer runs; it needs
a GitHub sign-in, which D15 rules out; and `housekeeper list --json` already gives a list to keep anywhere. macOS and
Windows crates would be shallow next to the Linux depth that is the point of the project, and cannot be tested here.
Core still builds on any OS, so a platform crate can be added by someone who wants it.

## How it was verified
Documentation only: no code changed. The links added or moved were checked to resolve.

## Known limits and follow-ups
- Earlier change records that mention Phase 12 are not rewritten.
