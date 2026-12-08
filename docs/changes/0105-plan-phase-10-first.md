# 0105: Do Phase 10 (Housekeeping) before Phase 9 (Discover), and break Phase 10 into chunks

- **Date:** 2026-12-08
- **Branch / PR:** `docs/plan-reorder-phase-9`, #95
- **Plan chunks:** Phase 9 (moved to the end), Phase 10 (chunks 10.1 to 10.8 written; none started)
- **Commits:** `cd32dc1`, `ed72bac`, and the commit list

## What changed
- **[plan.md](../planning/plan.md):**
  - a **Phase order** section says the order is 10, 11, 12, then 9;
  - Phase 9 (Discover) moved below Phase 12 and is marked "(last)", with why;
  - Phase 10 has its goal and eight chunks, 10.1 to 10.8, all ⬜.
- **Docs:** this record and its row in [changes](README.md).
- Phases keep their numbers. Code comments (`history.rs`, `remove.rs`, `sources/manual.rs`) and merged change records
  refer to "Phase 10" and "Phase 11" by number, and merged records are not rewritten, so renumbering would leave them
  pointing at the wrong phase.

## Why
The owner asked for Phase 9 to go last and Phase 10 to start first. Discover is the one phase that needs the network to
be useful, so what it should feel like, and what D15 and D61 let it fetch, is a decision to take before building it.
Phase 10 needs no new network access and reuses what exists: the leftover rules (D36 to D38), the record of items seen
(4.3), the Trash (D43), carrying out a reviewed plan (D37, D44), the root helper (D40) and backed-up, undoable changes
(D63).

The chunks go from read-only to changing, and from the CLI to the desktop app, as Phases 7 and 8 did:
storage (10.1), leftovers of removed apps (10.2), caches (10.3), orphaned dependencies (10.4), startup and default apps
read (10.5) then changed (10.6), the desktop views (10.7).

**Unused apps (10.8) needs a decision before any code.** Linux keeps no dependable "last launched" for an app, and a
wrong answer would point at something someone uses. The chunk says what it may use and that it may be dropped.

## How it was verified
Documentation only. The references in the new text were looked up: D5 and D32 (protected packages), D36 to D38
(leftovers), D39 and change 0043 (the size cache left for this phase), D40, D41, D43, D44, D63, 4.3. Nothing was built
or run.

## Known limits and follow-ups
- The chunk list is a plan; each chunk may be split or reworded when it starts, in its own change record.
- **Next:** 10.1 (storage), on its own branch after this one is merged.
