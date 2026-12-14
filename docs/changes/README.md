# Change records

One record per change (normally one per branch / pull request), numbered in order. They are the project's track
record: what changed, why, how it was verified, and what was left for later. User-facing release notes live in
[CHANGELOG.md](../../CHANGELOG.md); these records are for the people and agents working on the code.

## Adding a record
1. Copy [TEMPLATE.md](TEMPLATE.md) to `NNNN-short-title.md`, using the next number below.
2. Fill it in on the branch as the work happens; add the commit hashes before merging.
3. Add a row to the table below.

Records are not rewritten after merging. If a later change undoes or fixes something, the new record says so and
links back.

The "Area" column holds chunk numbers of the build plan (`docs/planning/plan.md`), which change 0132 removed; older
records still link to it. Read it as it was with `git show 5e3ba2e:docs/planning/plan.md`; the same goes for
`docs/product/spec.md` and `docs/design/mockup/`.

| # | Change | Area | Branch / PR |
|---|---|---|---|
| [0001](0001-product-spec-and-plan.md) | Product spec, architecture, build plan and mockup | 0.1 | `main` |
| [0002](0002-workspace-ci-and-core.md) | Workspace, CI and the OS-independent core crate | 0.1, 0.2, 1.1 | `main` |
| [0003](0003-linux-platform-and-dpkg.md) | Distro detection, Linux platform and dpkg source | 1.2 | `main` |
| [0004](0004-cli.md) | `housekeeper sources` and `housekeeper list` | 1.7 | `main` |
| [0005](0005-flatpak-and-snap.md) | Flatpak and Snap sources | 1.4 | `main` |
| [0006](0006-rpm-and-pacman.md) | rpm and pacman sources | 1.3 | `main` |
| [0007](0007-ci-distro-smoke-test.md) | Smoke test in real distro containers | 1.8 | `main` |
| [0008](0008-language-tool-sources.md) | npm, pipx, uv tool, pip --user and cargo sources | 1.5 | `main` |
| [0009](0009-appimage-and-manual-sources.md) | AppImage and manual-install sources | 1.6 | `main` |
| [0010](0010-test-and-release-pipeline.md) | Full test pipeline and release packages | 0.3, 0.4 | #1 |
| [0011](0011-architecture-guide.md) | Illustrated architecture guide | none | with 0012 |
| [0012](0012-docs-section-and-agents.md) | Documentation section, change records and AGENTS.md | none | #2 |
| [0013](0013-merge-gate.md) | Block merging until every CI job is green | 0.5 | #3 |
| [0014](0014-move-design-into-docs.md) | Move the design mockup into the docs section | none | #4 (into a branch), reaches `main` with 0016 |
| [0015](0015-homebrew-and-one-file-providers.md) | Homebrew on Linux, and providers that are one file | 1.9, 2.3 (part) | #5 (into a branch), reaches `main` with 0016 |
| [0016](0016-ci-for-main-only.md) | CI only for `main`, and bringing stacked work into `main` | 0.5 | #6 |
| [0017](0017-merge-gate-active.md) | Merge gate active on `main` | 0.5 | #7 |
| [0018](0018-license-gpl3.md) | Licence changed to GPL-3.0-or-later | 0.1 | `chore/license-gpl3` |
| [0019](0019-drop-remote-computers.md) | Drop managing other computers over SSH | 12 (scope) | #9 |
| [0020](0020-manual-claims.md) | Manual source leaves out what other sources claim | 1.6, 2.3 | #13 |
| [0021](0021-review-decisions.md) | Decisions for package tools, removal privileges and script-installer recipes | 3.1, 3.4, 4.1 | #10 |
| [0022](0022-source-registration.md) | Register sources with `register!` instead of scanning their text | none | #12 |
| [0023](0023-platform-crate.md) | Core builds on any OS; `housekeeper-platform` picks the platform | none | #15 |
| [0024](0024-scan-progress.md) | Report each source's result as soon as it finishes | none (prepares 6.3) | #14 |
| [0025](0025-spec-architecture-link.md) | Spec points to the architecture instead of its own outdated design | none | #11 |
| [0026](0026-architecture-diagram.md) | Redraw the architecture diagrams in the guide | none | #16 |
| [0027](0027-readme.md) | Complete the README for the first release | 0.4 | #17 |
| [0028](0028-format-sources.md) | Format and check the source files cargo fmt never reached | none | #18 |
| [0029](0029-ci-badge.md) | CI status badge in the README | none | #19 |
| [0030](0030-release-0.1.0.md) | Prepare release 0.1.0 | 0.4 | #20 |
| [0031](0031-release-0.1.0-published.md) | Release 0.1.0 published and checked | 0.4 | #21 |
| [0032](0032-who-command.md) | `housekeeper who`: which source and package a command or file comes from | 2.3 | `feat/who-command` |
| [0033](0033-desktop-entries.md) | Launchers and commands tell apps from components | 2.1 | #23 |
| [0034](0034-group-apps.md) | Apps installed more than once are grouped | 2.2 | #24 |
| [0035](0035-show-command.md) | `housekeeper show`: everything about one installed item | 2.4 | #25 |
| [0036](0036-removal-plans.md) | Plan how every installed item is removed | 3.1 | #26 |
| [0037](0037-protected-packages.md) | Protected packages block their removal, with the reason | 3.2 | #27 |
| [0038](0038-removal-simulation.md) | Simulate removals without root, and block what would break | 3.3 | #28 |
| [0039](0039-recipes.md) | Recipes for script-installed tools | 3.4 | #29 |
| [0040](0040-platform-layout.md) | Move the Linux crate into the platform folder | none | #30 |
| [0041](0041-leftovers.md) | Leftovers and `housekeeper remove --dry-run` | 3.5 | #31 |
| [0042](0042-leftover-matching.md) | Find leftovers only in folders the item can use | 3.6 | #32 |
| [0043](0043-leftover-sizes.md) | Measure leftovers only in `remove --dry-run`, within a budget | 3.6 | #33 |
| [0044](0044-phase-4-safety.md) | Decide how Phase 4 checks a plan before carrying it out | 4.3–4.5 (design) | #34 |
| [0045](0045-root-helper.md) | Add the root helper, which removes checked packages | 4.1 | #35 |
| [0046](0046-operation-queue.md) | Add the operation queue, which waits for package-manager locks | 4.2 | #36 |
| [0047](0047-history.md) | Keep a history of changes and a record of items seen | 4.3 | #37 |
| [0048](0048-trash.md) | Move chosen leftovers to the Trash, after checking them again | 4.4 | #38 |
| [0049](0049-remove.md) | `housekeeper remove` carries out the reviewed plan | 4.5 | #39 |
| [0050](0050-release-0.2.0.md) | Prepare release 0.2.0 | — | #40 |
| [0051](0051-file-detection.md) | Tell what a downloaded installer file is | 5.1 | #41 |
| [0052](0052-release-0.2.0-published.md) | Release 0.2.0 published and checked | — | #42 |
| [0053](0053-release-steps-and-safety.md) | Tag the release commit; describe what Housekeeper changes | — | #43 |
| [0054](0054-install-plans.md) | Plan how a downloaded file would be installed | 5.2 | #44 |
| [0055](0055-install.md) | Install a downloaded file the way its plan says | 5.5 | #45 |
| [0056](0056-appimage-install.md) | Install an AppImage into the menu, and remove it the same way | 5.3 | #46 |
| [0057](0057-refuse-archives-and-scripts.md) | Refuse archives, scripts and installer programs, saying why | 5.4 | #47 |
| [0058](0058-release-0.3.0.md) | Prepare release 0.3.0 | — | #48 |
| [0059](0059-release-0.3.0-published.md) | Release 0.3.0 published and checked | — | #49 |
| [0060](0060-desktop-shell.md) | Start the desktop app with the Library view | 6.1 | #50 |
| [0061](0061-desktop-remove-install.md) | Remove and install from the desktop app, with Activity and History | 6.2 | #51 |
| [0062](0062-desktop-settings-themes.md) | Settings, first-run setup, light theme and app icons in the desktop app | 6.3 | #52 |
| [0063](0063-desktop-packaging.md) | Package the desktop app with Housekeeper, as an AppImage and for the AUR | 6.4 | #53 |
| [0064](0064-release-0.4.0.md) | Prepare release 0.4.0 | — | #54 |
| [0065](0065-release-0.4.0-published.md) | Release 0.4.0 published and checked; the PKGBUILD's checksum | — | #55 |
| [0066](0066-snap-root-helper.md) | Remove and install snaps through the root helper | none (fix) | #56 |
| [0067](0067-yanked-sha2.md) | Move the desktop app off the yanked sha2 0.11.2 | none (CI fix) | #57 |
| [0068](0068-release-0.4.1.md) | Prepare release 0.4.1 | — | #58 |
| [0069](0069-release-0.4.1-published.md) | Release 0.4.1 published and checked; the PKGBUILD's checksum | — | #59 |
| [0070](0070-appimage-icons.md) | Icons for DwarFS AppImages, a generic icon otherwise | none (fix) | #60 |
| [0071](0071-release-0.4.2.md) | Prepare release 0.4.2 | — | #61 |
| [0072](0072-release-0.4.2-published.md) | Release 0.4.2 published and checked; the PKGBUILD's checksum | — | #63 |
| [0073](0073-appimage-build-downloads.md) | Build the AppImage reliably when a download fails | none (CI fix) | #62 |
| [0074](0074-desktop-file-chooser-column-sort.md) | Choose a file to install from anywhere; sort Installed by any column | none | #64 |
| [0075](0075-change-app-icon.md) | Change an app's menu icon, and put it back | none | #65 |
| [0076](0076-release-0.4.3.md) | Prepare release 0.4.3 | — | #66 |
| [0077](0077-release-0.4.3-published.md) | Release 0.4.3 published and checked; the PKGBUILD's checksum | — | #67 |
| [0078](0078-phase-7-plan.md) | Plan Phase 7 (updates and holds) and decide how it works | Phase 7 (design) | #68 |
| [0079](0079-update-checks.md) | Check what the native package manager could update | 7.1 | #69 |
| [0080](0080-update-checks-apps.md) | Check Flatpak, Snap, Homebrew and npm for updates | 7.2 | #70 |
| [0081](0081-update-plans.md) | Plan updates without making them (`housekeeper update --dry-run`) | 7.3 | #71 |
| [0082](0082-carry-out-updates.md) | Install updates (`housekeeper update`) | 7.4 | #72 |
| [0083](0083-holds.md) | Hold packages with each tool's own holds (`housekeeper hold`, `unhold`) | 7.5 | #73 |
| [0084](0084-release-notes.md) | Show what is new in an update (`housekeeper notes`) | 7.6 | #74 |
| [0085](0085-web-lookups.md) | Look updates up on the web: uv, pipx, cargo and script-installed tools | 7.7 | #75 |
| [0086](0086-downloaded-app-checks.md) | Find updates of AppImages, and let the user name where they are published | 7.8 | #76 |
| [0087](0087-update-downloaded-apps.md) | Update AppImages by downloading the new build and installing it in place of the old one | 7.9 | #77 |
| [0088](0088-desktop-updates.md) | Updates and holds in the desktop app | 7.10 | #78 |
| [0089](0089-allow-update-removals.md) | Let the user allow the removals the root helper stops an update for | 7.11 | #79 |
| [0090](0090-release-0.5.0.md) | Prepare release 0.5.0 | Phase 7 | #80 |
| [0091](0091-release-0.5.0-published.md) | Release 0.5.0 published and checked; the PKGBUILD's checksum | — | #81 |
| [0092](0092-phase-8-plan.md) | Plan Phase 8 (environment) and decide how it works | Phase 8 (design) | #82 |
| [0093](0093-read-environment.md) | Read every variable, PATH change and alias the startup files set (`housekeeper env`) | 8.1 | #83 |
| [0094](0094-path-and-which.md) | Work out each shell's PATH beside the session's (`housekeeper path`, `which`) | 8.2 | #84 |
| [0095](0095-change-environment.md) | Change the environment with a copy of every file, and undo it (`env set`, `alias set`, `path add`, `undo`) | 8.3 | #85 |
| [0096](0096-remove-shell-lines.md) | Take an app's shell lines out with it when it is removed (`remove --lines`) | 8.4 | #86 |
| [0097](0097-suggested-fixes.md) | Suggest fixes for the environment, each a reviewed plan (`housekeeper env fix`) | 8.5 | #87 |
| [0098](0098-desktop-environment.md) | Show and change the environment in the desktop app, and undo from History | 8.6 | #88 |
| [0099](0099-secrets-in-the-keyring.md) | Keep secrets in the system keyring, never in a file (`env set`, `env fix`) | 8.7 | #89 |
| [0100](0100-release-0.6.0.md) | Prepare release 0.6.0 (Phase 8) and correct the README's network claim | Phase 8 | #90 |
| [0101](0101-release-0.6.0-published.md) | Release 0.6.0 published and checked; the AUR checksum filled in | none | #91 |
| [0102](0102-desktop-ui-fixes.md) | Fix the layout, count and wording problems found walking the desktop app | none | #92 |
| [0103](0103-release-0.6.1.md) | Prepare release 0.6.1 (the desktop fixes of 0102) | none | #93 |
| [0104](0104-release-0.6.1-published.md) | Release 0.6.1 published and checked; the AUR checksum filled in | none | #94 |
| [0105](0105-plan-phase-10-first.md) | Do Phase 10 (Housekeeping) before Phase 9 (Discover), and break Phase 10 into chunks | 10 | #95 |
| [0106](0106-storage.md) | Show where the disk goes (`housekeeper storage`) | 10.1 | #96 |
| [0107](0107-leftovers-of-removed-apps.md) | Name and move the leftovers of apps that are no longer installed (`housekeeper leftovers`) | 10.2 | #97 |
| [0108](0108-caches.md) | Find and clean caches (`housekeeper caches`) | 10.3 | #98 |
| [0109](0109-orphans.md) | List and remove orphaned dependencies (`housekeeper orphans`) | 10.4 | #99 |
| [0110](0110-startup-and-defaults.md) | Show what starts at login and which app opens what (`housekeeper startup`, `housekeeper defaults`) | 10.5 | #100 |
| [0111](0111-startup-and-defaults-changes.md) | Turn startup entries off and on, and choose default apps (`startup disable`, `startup enable`, `defaults set`) | 10.6 | #101 |
| [0112](0112-desktop-housekeeping.md) | Desktop app: Storage, Cleanup, and Startup & defaults | 10.7 | #102 |
| [0113](0113-last-sign-of-use.md) | Show the last sign of use of an item | 10.8 | #103 |
| [0114](0114-drop-tracked-terminal.md) | Drop the tracked terminal (Phase 11) from the plan | 11 | #104 |
| [0115](0115-release-0.7.0.md) | Prepare release 0.7.0 | none | #105 |
| [0116](0116-release-0.7.0-published.md) | Release 0.7.0 published and checked; the AUR checksum filled in | none | #106 |
| [0117](0117-desktop-acl-fix.md) | Allow the desktop window to call the Housekeeping commands | 10.7 | #107 |
| [0118](0118-release-0.7.1.md) | Prepare release 0.7.1 | none | #108 |
| [0119](0119-release-0.7.1-published.md) | Release 0.7.1 published and checked; the AUR checksum filled in | none | #109 |
| [0120](0120-drop-phase-12.md) | Drop Phase 12 (backup and other platforms) from the plan | 12 | #110 |
| [0121](0121-serde-yanked.md) | Move off the yanked serde 1.0.229 | none | #111 |
| [0122](0122-update-indicators.md) | Search in Updates, and show which apps have an update | none | #112 |
| [0123](0123-plan-home-instead-of-discover.md) | Plan Home instead of Discover | 9 | #113 |
| [0124](0124-self-update.md) | Update Housekeeper itself from its GitHub releases | 9.2 | #114 |
| [0125](0125-home.md) | Home, the page the desktop app opens on | 9.1 | #115 |
| [0126](0126-disk-figures.md) | Say what each disk figure counts | none | #116 |
| [0127](0127-desktop-self-check.md) | The desktop app checks every read in its built window, and CI runs it | none | #117 |
| [0128](0128-signed-releases.md) | Sign releases, and install Housekeeper's own updates only from signed ones | none | #118 |
| [0129](0129-tidy-tables.md) | Tidier Startup and Environment tables, and a quieter update list | none | #119 |
| [0130](0130-appimage-leftover-icons.md) | Removing an AppImage after changing its icon no longer blocks installing it again | none | #120 |
| [0131](0131-release-0.8.0.md) | Prepare release 0.8.0 | 9.1, 9.2, 10 (review), 0128, 0129, 0130 | `chore/release-0.8.0`, #121 |
| [0132](0132-docs-user-and-developer.md) | Split the documentation: a short user README; `docs/` for developers only | none | `docs/cleanup-user-dev-docs`, #122 |
| [0133](0133-docs-final-cleanup.md) | Finish the documentation split: stale phase references, security policy | none | `docs/remove-stale-phase-refs` |
| [0134](0134-open-with-housekeeper.md) | Offer Housekeeper under "Open with" for installer files, one window at a time | none | `feat/open-installers-with-housekeeper` |
| [0135](0135-storage-note-spacing.md) | Space the Storage notes from the tables above them | none | `fix/storage-note-spacing` |
| [0136](0136-merge-activity-and-history.md) | One Activity view instead of Activity and History | none | `feat/merge-activity-and-history` |
| [0137](0137-about-and-check-for-updates.md) | Show the version, and check for updates, in Help & about | none | `feat/about-and-check-for-updates` |
| [0138](0138-release-0.9.0.md) | Prepare release 0.9.0 | 0132–0137 | `chore/release-0.9.0` |
| [0139](0139-self-update-survives-closing.md) | An update that only downloaded its file stays offered until the file is installed | none | `fix/self-update-lost-on-close` |
| [0140](0140-keep-storage-and-cleanup.md) | Keep the results of Storage and Cleanup between visits | none | `feat/keep-storage-and-cleanup-results` |
| [0141](0141-ci-update-image-before-desktop-test.md) | Bring the apt image up to date before the desktop test | none | `fix/ci-update-image-before-desktop-test` |
| [0142](0142-release-0.9.1.md) | Prepare release 0.9.1 | 0139, 0141 | `chore/release-0.9.1` |
| [0143](0143-check-own-update-only.md) | Check for Housekeeper's own update without checking everything | none | `feat/check-own-update-only` |
| [0144](0144-release-0.9.2.md) | Prepare release 0.9.2 | 0140, 0143 | `chore/release-0.9.2` |
| [0145](0145-remove-startup-and-defaults.md) | Remove Startup & defaults | none | `feat/remove-startup-and-defaults` |
| [0146](0146-keep-environment-result.md) | Keep the result of Environment between visits | none | `feat/keep-environment-result` |
| [0147](0147-self-update-install-and-restart.md) | Install and restart when Housekeeper updates itself | none | `feat/self-update-install-and-restart` |
| [0148](0148-environment-profiles.md) | Profiles of the environment | none | `feat/environment-profiles` |
| [0149](0149-release-0.10.0.md) | Prepare release 0.10.0 | 0145–0148 | `chore/release-0.10.0` |
| [0150](0150-readme-for-newcomers.md) | README for newcomers, screenshots and the repository page | none | `docs/readme-launch` |
