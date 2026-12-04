# 0089: Let the user allow the removals the root helper stops an update for

- **Date:** 2026-12-04
- **Branch / PR:** `feat/accept-update-removals`, #79
- **Plan chunks:** 7.11 (see [plan](../planning/plan.md))
- **Commits:** `35f1b72`, and the commit list

## What changed
An update the root helper refuses because it would now remove packages its plan did not show can be run again,
allowing just those packages (D59). That happens on openSUSE Tumbleweed, whose `zypper dup` tells only root what it
removes. It is the owner's choice from change 0088, "accept on a second run".

- **Core:**
  - **The helper's refusal names the removals:** `HelperReply::Refused` gains `would_remove`, which `unreviewed`
    fills when the tool, asked as root, would remove packages the request did not name. The text now ends "check for
    updates again, or allow these removals".
  - **The history keeps them:** `StepRecord` gains `would_remove` (left out of the JSON when empty).
    `ask_helper_reporting` passes them from the reply to the step's record.
  - **Planning allows them:** `UpdatePlan` gains `allowed_removals` and `removals()`, the simulation's removals and
    then the allowed ones.
    - `Housekeeper::plan_updates_allowing(choice, removals)` sets them on each plan with a step for the root helper
      (`UpgradePackages`, `UpgradeSystem`), with the caution "you allowed the update to remove …, as the root helper
      said it would".
    - A plan that would remove a protected package this way is blocked, as when its simulation shows one (D32).
      `plan_updates` is `plan_updates_allowing` with none.
  - **Carrying out:** an update job carries its whole plan (it carried only the simulation), so the helper's request
    names `removals()`.
  - **Checking again:** `updates_still_as_reviewed` plans again with the same removals allowed, and a change in them is
    a change in the plan.
- **Linux:** the dnf4 and zypper cautions now say the helper names a removal "so you can allow it".
- **CLI:** `housekeeper update --allow-removal PACKAGE` (repeatable). When a source's update is refused for removals,
  `update` prints "the update of … would now also remove …. To update anyway, removing them, run: housekeeper update …
  --allow-removal …", naming the same items (or `--all`) and the removals allowed before.
- **Desktop:**
  - `plan_updates` takes `allow_removals`.
  - Update tasks carry their `updates` (`source:id`) and `allowed_removals`.
  - Activity shows, under a refused update, "The root helper stopped it: the update would now also remove …" with
    "Update again, allowing this…". That opens the update review for the same updates with those removals allowed.
    The offer goes once a later update of the same source is queued, running or done (`removalsToAllow`).
- **Docs:** plan 7.11 ✅ and Phase 7 ✅; D59 says what 7.11 decided; README ("Installing updates", roadmap); CHANGELOG.

## Why
Plan chunk 7.11. Change 0082 found that Tumbleweed's `zypper dup` was always refused when it replaced a package, as
it did with `libcurl-mini4` → `libcurl4`. The plan cannot show such removals without root, and the helper refused
anything it did not show. In change 0088 the owner chose to let the user allow the packages the helper names, on a
second run.

Decisions taken while building it:

- **The names come from the helper, exactly as it compares them.** They are zypper's `name-edition.arch`, not a
  pattern, so allowing them allows nothing else.
- **They apply to every plan the helper carries out in that run.** The CLI's `--allow-removal` names packages, not
  sources; a name another tool would never remove changes nothing there.
- **Protection still wins:** an allowed package that is protected blocks the plan.
- **The refusal is kept with the step in the history**, not only printed: the desktop app's task reads it from the
  update's entry, and `housekeeper history --json` still names the packages later.

## How it was verified
- **Checks:**
  - `cargo fmt --all --check`, `rustfmt --check` on the sources and tools,
    `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`,
    `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps` and `cargo deny check` (both
    workspaces): clean, all pass (98 core and 240 Linux tests).
  - The desktop crate's `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` (3 tests)
    pass, as do `npx tsc --noEmit -p .` and `npm test` (50 tests).
- **New and changed tests:**
  - **helper:** a refusal for a removal names it in `would_remove`. A whole-system update that removes
    `libcurl-mini4` is refused without it and done when the request allows it.
  - **update plans:** an allowed removal reaches a plan run by the helper, with its caution, and is in `removals()`.
    The review checks out again with it. Allowing a protected package blocks the plan.
  - **carry:**
    - The helper's request names the simulation's removal and the allowed one.
    - A refusal's `would_remove` is in the step's record and in the history.
    - A failed update stays in the stored check.
  - **page:** the retry offers the same updates with the earlier and the newly named removals. It offers nothing for
    another failure, a done update, or one already tried again.
- **openSUSE Tumbleweed container, as root, musl build, helper at `/usr/lib/housekeeper/housekeeper-helper`:**
  - **CLI:** the image has `libcurl-mini4-8.23.0-3.1.x86_64`; one update was listed (`openSUSE-build-key`).
    - `housekeeper update --all --yes`: "the root helper refused: the update would now also remove
      libcurl-mini4-8.23.0-3.1.x86_64, which the plan did not show; check for updates again, or allow these
      removals", exit 4. On standard error: "To update anyway, removing them, run: housekeeper update --all
      --allow-removal libcurl-mini4-8.23.0-3.1.x86_64".
    - That command with `--dry-run` showed the caution "you allowed the update to remove
      libcurl-mini4-8.23.0-3.1.x86_64, as the root helper said it would".
    - With `--yes`: `zypper --non-interactive dist-upgrade` done, exit 0. `libcurl-mini4` was gone and `libcurl4`
      installed.
    - `housekeeper history` listed the failed and the done update; `housekeeper updates` then found none.
  - **Desktop app:** the release build ran in a fresh Tumbleweed container with WebKitGTK, as root, on an Xvfb display
    (the host's fonts mounted), driven with xdotool, with screenshots.
    - "Check now" found `openSUSE-build-key`. "Update all (1)…" showed the zypper plan with both cautions.
      "Install 1 update" failed in Activity with the helper's refusal.
    - Under it: "The root helper stopped it: the update would now also remove libcurl-mini4-8.23.0-3.1.x86_64…" and
      "Update again, allowing this…". That review added the "you allowed…" caution.
    - "Install 1 update" was done: `libcurl-mini4` was not installed any more, `libcurl4-8.23.0-3.1` and
      `openSUSE-build-key-1.0-69.1` were. `housekeeper history` showed `failed` then `done`.
    - The old task still offered the retry after the second one was done. The offer now goes once the source is
      updated again; that change was checked by its test, not in a new run.

## Known limits and follow-ups
- **The desktop app's retry** was seen only as root, where Housekeeper asks the helper directly. Through `pkexec` it is
  the same request, with one password prompt per try.
- **dnf4 (RHEL 9 and its rebuilds)** goes through the same path; no dnf4 update that removes a package was found to try
  it on.
