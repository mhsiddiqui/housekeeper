// What the Storage view shows, apart from React: sizes, filtering, the top of the list, shares of the total.

import { formatSize } from "./library";
import type { SourceStorage, Storage, StorageFolder, StorageItem } from "./types";

/** How many items the table lists before `Show all`. */
export const TOP_ITEMS = 50;

/** A size: `unknown` when the source reports none (never zero), `at least …` when only part was counted. */
export function sizeText(bytes: number | null, complete = true): string {
  if (bytes === null) return "unknown";
  const text = formatSize(bytes);
  return complete ? text : `at least ${text}`;
}

/** Everything counted: the items' own files plus their folders (a shared folder once). */
export function totalBytes(storage: Pick<Storage, "installed_bytes" | "folders_bytes">): number {
  return storage.installed_bytes + storage.folders_bytes;
}

/**
 * What the own files of the listed apps and tools take: the part of `installed_bytes` that the sidebar, Home and the
 * Installed view add up. The rest of it is libraries, runtimes and components.
 */
export function listedBytes(storage: Pick<Storage, "items">): number {
  return storage.items.filter((item) => item.listed).reduce((sum, item) => sum + (item.installed_bytes ?? 0), 0);
}

/** What an item's folders add up to, and whether every one was counted in full. */
export function folderTotals(item: Pick<StorageItem, "folders">): { bytes: number; complete: boolean } {
  let bytes = 0;
  let complete = true;
  for (const folder of item.folders) {
    bytes += folder.bytes;
    if (!folder.complete) complete = false;
  }
  return { bytes, complete };
}

/** The item's size in all its folders, as text. */
export function itemFoldersText(item: StorageItem): string {
  const { bytes, complete } = folderTotals(item);
  return sizeText(bytes, complete);
}

/** The item's total (own files and folders); a lower bound when any of its folders was only partly counted. */
export function itemTotalText(item: StorageItem): string {
  return sizeText(item.total_bytes, folderTotals(item).complete);
}

/** The items whose name or `source:id` contains `query`, ignoring case and surrounding spaces; all of them for an empty query. Order kept. */
export function filterItems(items: StorageItem[], query: string): StorageItem[] {
  const needle = query.trim().toLowerCase();
  if (needle === "") return items;
  return items.filter(
    (item) => item.name.toLowerCase().includes(needle) || `${item.source}:${item.id}`.toLowerCase().includes(needle),
  );
}

/** The first `limit` items, or all of them when `all`. */
export function topItems(items: StorageItem[], all: boolean, limit = TOP_ITEMS): StorageItem[] {
  return all || items.length <= limit ? items : items.slice(0, limit);
}

export interface SourceShare {
  source: SourceStorage;
  /** Own files plus folders. */
  bytes: number;
  /** Of the sum over all sources, 0 to 100. */
  percent: number;
}

/** Each source's part of the whole, biggest first; the percentages add up to 100 (all 0 when nothing is counted). */
export function sourceShares(sources: SourceStorage[]): SourceShare[] {
  const sized = sources.map((source) => ({ source, bytes: (source.installed_bytes ?? 0) + source.folders_bytes }));
  const sum = sized.reduce((total, { bytes }) => total + bytes, 0);
  return sized
    .map(({ source, bytes }) => ({ source, bytes, percent: sum > 0 ? (bytes / sum) * 100 : 0 }))
    .sort((a, b) => b.bytes - a.bytes);
}

/** `42%`, `<1%` for a small share that is not nothing. */
export function percentText(percent: number): string {
  if (percent <= 0) return "0%";
  return percent < 1 ? "<1%" : `${Math.round(percent)}%`;
}

/** Which items are left out of the totals, in the CLI's words; empty when none are. */
export function unmeasuredText(unmeasured: number): string {
  if (unmeasured <= 0) return "";
  const items = unmeasured === 1 ? "1 item" : `${unmeasured} items`;
  return `${items} no source reports a size for and that have no folder of their own are left out.`;
}

/** Who else uses the folder; empty when it is the item's alone. */
export function sharedText(folder: Pick<StorageFolder, "shared_with">): string {
  const others = folder.shared_with ?? [];
  return others.length === 0 ? "" : `Shared with ${others.join(", ")}`;
}
