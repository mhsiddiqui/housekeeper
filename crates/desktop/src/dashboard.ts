// What the Home view says, without React: the totals and short lists it builds from results other views also use.

import { addSizes, foldersSize, orphanSize, type SizeTotal } from "./cleanup";
import { newestEntriesFirst } from "./changes";
import type {
  CachesView,
  EnvironmentView,
  HistoryEntry,
  LeftoversView,
  OrphansView,
  Startup,
  StartupEntry,
  Storage,
  StorageItem,
  UpdateCheck,
} from "./types";
import { leftoverPreselected } from "./types";

/** One thing Home asks for: still being read, read, or not readable. */
export type Slot<T> = { state: "loading" } | { state: "ready"; data: T } | { state: "failed"; error: string };

/** What a kept result is for Home's slots: ready with its data (an older one stays while it is read again), failed, or loading. */
export function slotOf<T>(kept: { data: T | null; error: string | null }): Slot<T> {
  if (kept.data !== null) return { state: "ready", data: kept.data };
  return kept.error !== null ? { state: "failed", error: kept.error } : { state: "loading" };
}

/** The largest apps by what they take with the folders named after them, among the `shown` ones (`source:id`). */
export function biggestApps(storage: Storage, shown: ReadonlySet<string>, count: number): StorageItem[] {
  return storage.items
    .filter((item) => item.total_bytes > 0 && shown.has(`${item.source}:${item.id}`))
    .sort((a, b) => b.total_bytes - a.total_bytes)
    .slice(0, count);
}

/**
 * What Cleanup would free with what it ticks at first: the caches it selects and the cache folders of gone apps that
 * nothing else may use. User data is never in it. `known` is false when nothing was measured.
 */
export function freeable(leftovers: LeftoversView, caches: CachesView): SizeTotal {
  const folders = leftovers.removed.items.flatMap((item) => item.folders.filter(leftoverPreselected));
  const selected = caches.caches.entries.filter((cache) => cache.selected);
  return addSizes([foldersSize(folders), ...selected.map((cache) => foldersSize(cache.folders))]);
}

/** How many packages the package managers say nothing needs any more, and what they take. */
export function orphanTotals(view: OrphansView): { packages: number; size: SizeTotal } {
  const sets = view.orphans.sets;
  return {
    packages: sets.reduce((sum, set) => sum + set.packages.length, 0),
    size: addSizes(sets.map(orphanSize)),
  };
}

/** The updates of the last check that fix a security problem. */
export function securityUpdates(check: UpdateCheck): number {
  return check.updates.filter((update) => update.security).length;
}

/** A line of "needs attention": what, and the view that deals with it. */
export interface Attention {
  id: string;
  text: string;
  view: "library" | "updates" | "cleanup" | "environment";
}

/** What deserves a look, in the order of how much it may matter; nothing when there is nothing. */
export function attentionItems(input: {
  security: number;
  installedTwice: number;
  orphanPackages: number;
  envFixes: number;
}): Attention[] {
  const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const items: Attention[] = [];
  if (input.security > 0) {
    items.push({
      id: "security",
      text: `${plural(input.security, "update fixes", "updates fix")} a security problem`,
      view: "updates",
    });
  }
  if (input.installedTwice > 0) {
    items.push({
      id: "twice",
      text: `${plural(input.installedTwice, "app is", "apps are")} installed more than once`,
      view: "library",
    });
  }
  if (input.orphanPackages > 0) {
    items.push({
      id: "orphans",
      text: `${plural(input.orphanPackages, "package", "packages")} nothing needs any more`,
      view: "cleanup",
    });
  }
  if (input.envFixes > 0) {
    items.push({
      id: "env",
      text: `${plural(input.envFixes, "fix", "fixes")} suggested for your shell environment`,
      view: "environment",
    });
  }
  return items;
}

/**
 * What starts at login: how many desktop entries start, and the first few of them by name, yours before the system's.
 * The systemd units are many and are not apps, so Startup hides them at first and so does this.
 */
export function loginSummary(startup: Startup, count: number): { starting: number; names: string[] } {
  const starting: StartupEntry[] = startup.entries.filter((entry) => entry.enabled && entry.kind === "autostart");
  const yours = starting.filter((entry) => entry.from === "user");
  const system = starting.filter((entry) => entry.from !== "user");
  return { starting: starting.length, names: [...yours, ...system].slice(0, count).map((entry) => entry.name) };
}

/** The suggested fixes for the environment. */
export function environmentFixes(view: EnvironmentView): number {
  return view.suggestions.suggestions.length;
}

/** The last `count` changes, newest first. */
export function recentChanges(entries: HistoryEntry[], count: number): HistoryEntry[] {
  return newestEntriesFirst(entries)
    .slice(0, count)
    .map(({ entry }) => entry);
}
