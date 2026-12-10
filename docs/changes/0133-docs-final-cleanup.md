# 0133: Finish the documentation split: stale phase references, security policy

- **Date:** 2026-12-10
- **Branch / PR:** `docs/remove-stale-phase-refs`
- **Commits:** see the pull request

## What changed
- `SECURITY.md`: how to report a vulnerability privately (the root helper is the sensitive part), supported versions,
  how to verify a download.
- `README.md`: Help section links CONTRIBUTING.md and SECURITY.md and says what to include in a bug report (this was in
  the old README's Contributing section and was lost in 0132); states that the AUR package is not published yet.
- `docs/architecture/guide.html`: no more "Phase 4", "Phase 12" or "D1–D49" (decisions are D1–D77); `README.md` of the
  architecture: "Plans only until Phase 4" removed from the `Remover` row. Phases no longer exist outside the old records.
- `AGENTS.md`: "chunk" is now "task".

## Why
Review of `main` after 0132 found the README had no route to contributing or security reporting, and the architecture
documents still described a build order that is gone.

## How it was verified
- `grep` for `Phase [0-9]`, `D1–D49`, `planning/plan`, `mockup` in live docs (outside `docs/changes/`): none left.
- Links in live docs resolve (script over README, AGENTS, CONTRIBUTING, SECURITY, docs).

## Known limits and follow-ups
- Before going public: enable GitHub private vulnerability reporting (Settings → Code security), or SECURITY.md's link
  404s; scan the full git history for secrets.
