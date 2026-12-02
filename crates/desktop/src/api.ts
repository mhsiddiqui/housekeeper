// The desktop backend's commands and events.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview, type DragDropEvent } from "@tauri-apps/api/webview";
import type {
  About,
  FileReview,
  HistoryEntry,
  IconChangeReview,
  RemovalReview,
  Scan,
  SourceReport,
  StoredScan,
  Task,
} from "./types";

/** Tauri rejects with whatever the command returned as its error, usually a string. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return JSON.stringify(error);
}

/** The last stored scan, or `null` before the first one. */
export function lastScan(): Promise<StoredScan | null> {
  return invoke<StoredScan | null>("last_scan");
}

/** A full fresh scan, which the backend also stores for the next start. */
export function scan(): Promise<Scan> {
  return invoke<Scan>("scan");
}

/** Calls `cb` with each source's report as it finishes during `scan`. */
export function onScanProgress(cb: (report: SourceReport) => void): Promise<UnlistenFn> {
  return listen<SourceReport>("scan-progress", (event) => cb(event.payload));
}

/** Plans removing the item `key` (`source:id`). Slow: it scans, simulates and measures leftovers. */
export function planRemoval(key: string): Promise<RemovalReview> {
  return invoke<RemovalReview>("plan_removal", { key });
}

/** Queues the reviewed removal, with the leftover folders picked (indexes into `leftovers.folders`). */
export function remove(review: number, leftovers: number[]): Promise<Task> {
  return invoke<Task>("remove", { review, leftovers });
}

/** What a file is chosen for: an installer (any file, from Downloads) or an app's new icon (PNG and SVG images). */
export type Purpose = "installer" | "icon";

/** Opens the desktop's file chooser; the path of the file picked, or `null` when the user cancels. */
export function chooseFile(purpose: Purpose): Promise<string | null> {
  return invoke<string | null>("choose_file", { purpose });
}

/** Reads the installer at `path` (absolute) and plans installing it. */
export function inspectFile(path: string): Promise<FileReview> {
  return invoke<FileReview>("inspect_file", { path });
}

/** Queues the reviewed install. */
export function install(review: number): Promise<Task> {
  return invoke<Task>("install", { review });
}

/** Plans giving menu entry `launcher` of the item `key` the image at `image`, or its own icon back when `null`. */
export function planIcon(key: string, launcher: string, image: string | null): Promise<IconChangeReview> {
  return invoke<IconChangeReview>("plan_icon", { key, launcher, image });
}

/** Queues the reviewed icon change. */
export function changeIcon(review: number): Promise<Task> {
  return invoke<Task>("change_icon", { review });
}

/** Every change since the app started, oldest first. */
export function tasks(): Promise<Task[]> {
  return invoke<Task[]>("tasks");
}

/** Cancels a task that is queued or waiting for a lock. */
export function cancelTask(id: number): Promise<Task> {
  return invoke<Task>("cancel_task", { id });
}

/** The history file, oldest first. */
export function history(): Promise<HistoryEntry[]> {
  return invoke<HistoryEntry[]>("history");
}

/** Calls `cb` with a task each time its state changes. */
export function onTask(cb: (task: Task) => void): Promise<UnlistenFn> {
  return listen<Task>("task", (event) => cb(event.payload));
}

/** Housekeeper's version, this computer, its sources, the root helper and Housekeeper's own files. Quick. */
export function about(): Promise<About> {
  return invoke<About>("about");
}

/** `data:` URIs for the icon names or paths it found (at most 512 names per call); names not found are absent. */
export function icons(names: string[]): Promise<Record<string, string>> {
  return invoke<Record<string, string>>("icons", { names });
}

/** Calls `cb` as files are dragged over the window and dropped on it. */
export function onDragDrop(cb: (event: DragDropEvent) => void): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((event) => cb(event.payload));
}
