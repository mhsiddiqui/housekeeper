// How update checks read, without React.

import { relativeTime } from "./library";
import type { CheckReport, OwnCheck, Update, UpdateCheck, UpdaterInfo, VersionChange } from "./types";

/** The `origin` of the update that is Housekeeper itself, offered from its own releases (D76). */
export const OWN_ORIGIN = "github.com/mhsiddiqui/housekeeper";

/** The update of Housekeeper itself in the check, when its releases have a newer one. */
export function housekeeperUpdate(check: UpdateCheck | null): Update | undefined {
  return check?.updates.find((update) => update.origin === OWN_ORIGIN);
}

/** What is known about Housekeeper's own newer release. */
export type OwnVersion =
  | { kind: "unchecked" }
  | { kind: "available"; update: Update }
  | { kind: "none"; checkedAt: number }
  /** Not installed as a package or an AppImage Housekeeper keeps: no release can be compared with it. */
  | { kind: "unknown"; checkedAt: number };

/**
 * What the last check of Housekeeper alone (`own`, this session's) says, else what the last full check says. A release is
 * only looked for when Housekeeper was installed as a package or an AppImage it keeps (D76), so "none" means none was
 * found there, and "unknown" that this copy is neither.
 */
export function ownVersion(check: UpdateCheck | null, own: OwnCheck | null = null): OwnVersion {
  if (own !== null && own.error === undefined && (check === null || own.checked_at >= check.checked_at)) {
    if (!own.found) return { kind: "unknown", checkedAt: own.checked_at };
    return own.update ? { kind: "available", update: own.update } : { kind: "none", checkedAt: own.checked_at };
  }
  if (check === null) return { kind: "unchecked" };
  const update = housekeeperUpdate(check);
  return update ? { kind: "available", update } : { kind: "none", checkedAt: check.checked_at };
}

/** `source:id`, as the backend names an update's item. */
export function updateKey(update: Pick<Update, "source" | "id">): string {
  return `${update.source}:${update.id}`;
}

/** Whether `update` fits the words of `query`: each is in its name, ID, origin or source's name, without case. */
export function matchesUpdate(update: Update, sourceLabel: string, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const text = [update.name, update.id, update.origin ?? "", sourceLabel].join("\n").toLowerCase();
  return words.every((word) => text.includes(word));
}

/**
 * The check's updates grouped by source, in the check's source order; sources with no update are left out. With a
 * `query`, only the updates that fit it.
 */
export function updatesBySource(
  check: UpdateCheck,
  query = "",
  keep: (update: Update) => boolean = () => true,
): { report: CheckReport; updates: Update[] }[] {
  return check.sources
    .map((report) => ({
      report,
      updates: check.updates.filter(
        (update) => update.source === report.id && keep(update) && matchesUpdate(update, report.label, query),
      ),
    }))
    .filter((group) => group.updates.length > 0);
}

/** Which updates the list keeps: with `appsOnly`, only those of apps (not libraries, runtimes and components); with `securityOnly`, only those that fix a security problem. */
export function updateFilter(options: {
  appsOnly: boolean;
  securityOnly: boolean;
  isApp: (update: Update) => boolean;
}): (update: Update) => boolean {
  return (update) => (!options.appsOnly || options.isApp(update)) && (!options.securityOnly || update.security === true);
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

/**
 * `1.0 → 2.0`, or `→ 2.0` when the installed version is unknown. A new version that is the installed one with a
 * note after it (Snap's `1.2 (revision 184)`) is the same version in a new revision: it reads `1.2 → revision 184`.
 */
export function versionText(from: string | null | undefined, to: string): string {
  if (!from) return `→ ${to}`;
  const note = to.startsWith(`${from} (`) && to.endsWith(")") ? to.slice(from.length + 2, -1) : null;
  return `${from} → ${note ?? to}`;
}

/** The names that more than one update of `updates` has: their rows say which install each is. */
export function repeatedNames(updates: Pick<Update, "name">[]): Set<string> {
  const seen = new Set<string>();
  const repeated = new Set<string>();
  for (const { name } of updates) {
    if (seen.has(name)) repeated.add(name);
    seen.add(name);
  }
  return repeated;
}

/** What "Update all" leaves out, which the Updates badge counts: the updates of sources updated only when chosen. */
export function leftOutOfAll(check: UpdateCheck, updaters: UpdaterInfo[]): number {
  return check.updates.length - updateAllKeys(check, updaters).length;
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
