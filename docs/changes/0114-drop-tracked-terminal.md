# 0114: Drop the tracked terminal (Phase 11) from the plan

- **Date:** 2026-12-08
- **Branch / PR:** `docs/drop-tracked-terminal`, #104
- **Plan chunks:** Phase 11 (removed; see [plan](../planning/plan.md))
- **Commits:** `0bda7bd`, and the commit list

## What changed
- **Plan:** Phase 11 (tracked terminal) is removed; the phase order is now 12, then 9. Chunk 5.4's row says the tracked
  terminal that was to run archives and scripts was dropped.
- **Docs:** README no longer says script recording "comes with the tracked terminal"; D49 and D8 say the tracked
  manifest tier is not recorded by anything; the product spec marks the tracked terminal and tier 5 as dropped.
- **Code (text only):** the refusal text for archives, scripts and installer programs no longer promises "the tracked
  terminal (plan Phase 11)"; the doc comment of `Tier::Manifest` says nothing records one today. The tier itself stays,
  since it is part of the JSON the CLI and the page read.

## Why
Decided with the owner: people run install scripts in their own terminal, so an embedded one is a worse copy of it, and
it is the riskiest piece of the plan (a pty, arbitrary scripts, a decision about root) for a feature most users would not
use. Reviewed recipes (D34) already cover the common script installers. A command-line `track -- <command>` that
snapshots files around a command could be added later; nothing is planned.

## How it was verified
`cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --all-features` and `cargo doc` with warnings denied
(the manual source's test now checks the new wording); the results are in the pull request.

## Known limits and follow-ups
- `docs/design/mockup/` is the early design mockup and still shows the tracked terminal; it is history, not a plan.
- Earlier change records that mention Phase 11 are not rewritten.
