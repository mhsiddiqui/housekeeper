// The desktop backend's commands and events.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Scan, SourceReport, StoredScan } from "./types";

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
