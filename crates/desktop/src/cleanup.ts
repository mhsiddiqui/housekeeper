// The Cleanup view's rules that are not React: what is ticked at first, sizes, wording and button labels.

import { formatSize, relativeTime } from "./library";
import { leftoverPreselected } from "./types";
import type { Cache, Leftover, LeftoverKind, OrphanSet, RemovedItem } from "./types";
import type { CleanupTarget } from "./Cleanup";

/** A size that may be only a lower bound, or not known at all. */
export interface SizeTotal {
  bytes: number;
  /** False when some part was not measured in full: `bytes` is then a lower bound. */
  complete: boolean;
  /** False when nothing in it has a size. */
  known: boolean;
}

/** What is said once before folders are moved to the Trash. */
export const TRASH_SENTENCE = "They go to the Trash, not away, and each is checked again just before it moves.";

/** "1 folder", "2 folders". */
export function count(n: number, one: string, many: string = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** The size of a list of folders: the sum of the measured ones, a lower bound when any is partial or unmeasured. */
export function foldersSize(folders: Leftover[]): SizeTotal {
  let bytes = 0;
  let complete = true;
  let known = false;
  for (const folder of folders) {
    if (folder.size_bytes === null) {
      complete = false;
      continue;
    }
    known = true;
    bytes += folder.size_bytes;
    if (!folder.size_complete) complete = false;
  }
  return { bytes, complete, known };
}

/** "1.2 GB", "at least 1.2 GB", or "size not known". */
export function sizeText(total: SizeTotal): string {
  if (!total.known) return "size not known";
  return total.complete ? formatSize(total.bytes) : `at least ${formatSize(total.bytes)}`;
}

/** The size of one folder as text. */
export function folderSizeText(folder: Leftover): string {
  return sizeText(foldersSize([folder]));
}

/** The sum of several totals, a lower bound when any of them is. */
export function addSizes(totals: SizeTotal[]): SizeTotal {
  return totals.reduce<SizeTotal>(
    (sum, total) => ({
      bytes: sum.bytes + total.bytes,
      complete: sum.complete && total.complete,
      known: sum.known || total.known,
    }),
    { bytes: 0, complete: true, known: false },
  );
}

/** What the user made, config, data and state: kept unless they tick it. */
export function isUserData(kind: LeftoverKind): boolean {
  return kind === "config" || kind === "data" || kind === "state";
}

/** The folders of a gone app that are ticked at first: only caches nothing else may use. */
export function initialFolderTicks(item: RemovedItem): Set<number> {
  const ticked = new Set<number>();
  item.folders.forEach((folder, index) => {
    if (leftoverPreselected(folder)) ticked.add(index);
  });
  return ticked;
}

/** The caches ticked at first: those the listing selects. */
export function initialCacheTicks(entries: Cache[]): Set<number> {
  const ticked = new Set<number>();
  entries.forEach((cache, index) => {
    if (cache.selected) ticked.add(index);
  });
  return ticked;
}

/** Every index of a list of `length`. */
export function allTicks(length: number): Set<number> {
  return new Set(Array.from({ length }, (_, index) => index));
}

/** `ticked` with `index` flipped. */
export function toggled(ticked: ReadonlySet<number>, index: number): Set<number> {
  const next = new Set(ticked);
  if (!next.delete(index)) next.add(index);
  return next;
}

/** The ticked indexes in ascending order. */
export function tickedIndexes(ticked: ReadonlySet<number>): number[] {
  return [...ticked].sort((a, b) => a - b);
}

/** Why a folder deserves a second look, as short notes. */
export function folderNotes(folder: Leftover): string[] {
  const notes: string[] = [];
  const users = folder.also_used_by ?? [];
  if (users.length > 0) notes.push(`${users.join(", ")} may still use it`);
  if (folder.unseen_copies) notes.push("copies Housekeeper does not read may still use it");
  if (isUserData(folder.kind)) notes.push("yours: kept unless you tick it");
  return notes;
}

/** The button under a gone app's folders. */
export function leftoversButton(chosen: number): string {
  return `Move ${count(chosen, "folder")} to the Trash…`;
}

/** The button under the caches. */
export function cachesButton(chosen: number): string {
  return `Clean ${count(chosen, "cache")}…`;
}

/** The button under a set of orphans. */
export function orphansButton(packages: number): string {
  return `Remove ${count(packages, "package")}…`;
}

/** The size of a cache: all its folders. */
export function cacheSize(cache: Cache): SizeTotal {
  return foldersSize(cache.folders);
}

/** How a cache is cleaned; `backquoted` parts are code. */
export function cacheHow(cache: Cache): string {
  if (cache.clean.how === "trash") return "goes to the Trash";
  const command = cache.clean.argv.join(" ").replaceAll("`", "'");
  return `emptied with \`${command}\` as root, by Housekeeper's helper (asks for your password)`;
}

/** What cleaning a cache with its tool leaves alone, when it says. */
export function cacheKeeps(cache: Cache): string | null {
  return cache.keeps ? `it keeps ${cache.keeps}` : null;
}

/** For a cache no installed app is named after: why it is listed and how stale it is. */
export function cacheUnnamedNote(cache: Cache, nowSeconds: number): string | null {
  if (cache.kind !== "unnamed") return null;
  const when =
    cache.last_written === undefined
      ? "when it was last written is not known"
      : `last written ${relativeTime(cache.last_written, nowSeconds)}`;
  return `No installed app is named after it; ${when}`;
}

/** Whether cleaning this cache runs a system tool as root. */
export function cleanedByTool(cache: Cache): boolean {
  return cache.clean.how === "tool";
}

/** Totals of all caches and of the ticked ones. */
export function cachesTotals(
  entries: Cache[],
  ticked: ReadonlySet<number>,
): { all: SizeTotal; chosen: SizeTotal; count: number } {
  const sizes = entries.map(cacheSize);
  return {
    all: addSizes(sizes),
    chosen: addSizes(sizes.filter((_, index) => ticked.has(index))),
    count: entries.filter((_, index) => ticked.has(index)).length,
  };
}

/** The size of what a set of orphans takes: a lower bound when a package has no size. */
export function orphanSize(set: OrphanSet): SizeTotal {
  let bytes = 0;
  let complete = true;
  let known = false;
  for (const orphan of set.packages) {
    if (orphan.size_bytes === null) {
      complete = false;
      continue;
    }
    known = true;
    bytes += orphan.size_bytes;
  }
  return { bytes, complete, known };
}

/** "3 packages nothing needs any more". */
export function orphanHeadline(set: OrphanSet): string {
  return `${count(set.packages.length, "package")} nothing needs any more`;
}

/** Whether a set's own plan stands in the way of removing it. */
export function orphanBlocked(set: OrphanSet): boolean {
  return (set.plan.blockers ?? []).length > 0;
}

/** Whether a set's plan has a step the root helper runs. */
export function orphanNeedsHelper(set: OrphanSet): boolean {
  return set.plan.steps.some((step) => step.by === "helper");
}

/** The title of the review of `target`. */
export function cleanupTitle(target: CleanupTarget): string {
  switch (target.kind) {
    case "leftovers":
      return `Move the leftovers of ${target.item.title ?? target.item.name} to the Trash?`;
    case "caches":
      return `Clean ${count(target.entries.length, "cache")}?`;
    case "orphans":
      return `Remove the orphans of ${target.set.label}?`;
  }
}
