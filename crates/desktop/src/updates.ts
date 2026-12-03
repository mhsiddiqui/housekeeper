// How update checks read, without React.

import { relativeTime } from "./library";
import type { CheckReport, Update, UpdateCheck, UpdaterInfo, VersionChange } from "./types";

/** `source:id`, as the backend names an update's item. */
export function updateKey(update: Pick<Update, "source" | "id">): string {
  return `${update.source}:${update.id}`;
}

/** The check's updates grouped by source, in the check's source order; sources with no update are left out. */
export function updatesBySource(check: UpdateCheck): { report: CheckReport; updates: Update[] }[] {
  return check.sources
    .map((report) => ({ report, updates: check.updates.filter((update) => update.source === report.id) }))
    .filter((group) => group.updates.length > 0);
}

/** The updates "Update all" takes: those of sources whose tool keeps holds (D58); the rest only when chosen. */
export function updateAllKeys(check: UpdateCheck, updaters: UpdaterInfo[]): string[] {
  const all = new Set(updaters.filter((updater) => updater.in_update_all).map((updater) => updater.source));
  return check.updates.filter((update) => all.has(update.source)).map(updateKey);
}

/** The chosen keys that the check still lists, so a new check drops what it no longer offers. */
export function stillOffered(chosen: ReadonlySet<string>, check: UpdateCheck): Set<string> {
  const offered = new Set(check.updates.map(updateKey));
  return new Set([...chosen].filter((key) => offered.has(key)));
}

/** `1.0 → 2.0`, or `→ 2.0` when the installed version is unknown. */
export function versionText(from: string | null | undefined, to: string): string {
  return from ? `${from} → ${to}` : `→ ${to}`;
}

/** `curl 8.5 → 8.6`, as a package manager's answer lists a change. */
export function changeText(change: VersionChange): string {
  return `${change.package} ${versionText(change.from, change.to)}`;
}

/** What a source's check says besides its updates: how old its data is, or why it failed. */
export function reportText(report: CheckReport, now: number): string {
  if (report.status.state === "failed") return `Could not check: ${report.status.error}`;
  const count = `${report.status.updates} update${report.status.updates === 1 ? "" : "s"}`;
  return report.status.data_from === undefined
    ? count
    : `${count}, against data from ${relativeTime(report.status.data_from, now)}`;
}
