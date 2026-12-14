// The desktop backend's commands and events.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview, type DragDropEvent } from "@tauri-apps/api/webview";
import type {
  About,
  CachesView,
  DefaultChangeReview,
  Defaults,
  EnvChange,
  EnvChangeReview,
  EnvironmentView,
  FileReview,
  HistoryEntry,
  HoldChangeReview,
  OwnCheck,
  IconChangeReview,
  LastSign,
  LeftoversView,
  NotesLookup,
  OrphansView,
  RemovalReview,
  Scan,
  SourceReport,
  Startup,
  StartupChangeReview,
  StoredScan,
  Storage,
  Task,
  UndoChangeReview,
  UpdateCheck,
  UpdatesReview,
  Which,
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

/**
 * Queues the reviewed removal, with the leftover folders and the startup-file lines picked (indexes into
 * `leftovers.folders` and `leftovers.shell_lines`).
 */
export function remove(review: number, leftovers: number[], lines: number[]): Promise<Task> {
  return invoke<Task>("remove", { review, leftovers, lines });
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

/** The last stored update check, or `null` before the first. Quick. */
export function lastUpdateCheck(): Promise<UpdateCheck | null> {
  return invoke<UpdateCheck | null>("last_update_check");
}

/** Asks every source for its updates, which the backend stores as the last check. Slow: it reaches the network. */
export function checkUpdates(): Promise<UpdateCheck> {
  return invoke<UpdateCheck>("check_updates");
}

/** Checks only Housekeeper's own releases: no package manager is asked. Reaches the network (GitHub). */
export function checkOwnUpdate(): Promise<OwnCheck> {
  return invoke<OwnCheck>("check_own_update");
}

/**
 * Checks again and plans the updates of `items` (`source:id` keys), or every update "Update all" takes, allowing the
 * plans the root helper carries out to remove `allowRemovals`, as it named them when it refused an earlier try. Slow.
 */
export function planUpdates(items: string[] | null, allowRemovals: string[]): Promise<UpdatesReview> {
  return invoke<UpdatesReview>("plan_updates", { items, allowRemovals });
}

/** Queues the reviewed updates: one task per source. */
export function update(review: number): Promise<Task[]> {
  return invoke<Task[]>("update", { review });
}

/** What is new in the update of `key`, as plain text. May reach the network. */
export function releaseNotes(key: string): Promise<NotesLookup> {
  return invoke<NotesLookup>("release_notes", { key });
}

/** Plans holding the item `key` at its version (`hold`) or releasing it. */
export function planHold(key: string, hold: boolean): Promise<HoldChangeReview> {
  return invoke<HoldChangeReview>("plan_hold", { key, hold });
}

/** Queues the reviewed hold or release. */
export function hold(review: number): Promise<Task> {
  return invoke<Task>("hold", { review });
}

/** Starts the app again from what the finished install `task` put in place; this process ends. */
export function restartApp(task: number): Promise<void> {
  return invoke<void>("restart_app", { task });
}

/** Reads the `index`th file the finished update `task` downloaded and plans installing it in place of the old copy. */
export function inspectDownload(task: number, index: number): Promise<FileReview> {
  return invoke<FileReview>("inspect_download", { task, index });
}

/** What the startup files set, each shell's PATH, the running session's, and the suggested fixes. Slow: it scans. */
export function environment(): Promise<EnvironmentView> {
  return invoke<EnvironmentView>("environment");
}

/** What runs for `command`: its aliases and every program of that name on the PATH, with who installed each. */
export function which(command: string): Promise<Which> {
  return invoke<Which>("which", { command });
}

/** Plans a change to the startup files. */
export function planEnvironmentChange(change: EnvChange): Promise<EnvChangeReview> {
  return invoke<EnvChangeReview>("plan_environment_change", { change });
}

/** Plans the suggested fix `id` from the files as they are now. */
export function planFix(id: string): Promise<EnvChangeReview> {
  return invoke<EnvChangeReview>("plan_fix", { id });
}

/** Queues the reviewed change to the startup files. */
export function changeEnvironment(review: number): Promise<Task> {
  return invoke<Task>("change_environment", { review });
}

/** Plans undoing the change `number` of the history (1 the oldest). */
export function planUndo(number: number): Promise<UndoChangeReview> {
  return invoke<UndoChangeReview>("plan_undo", { number });
}

/** Queues the reviewed undo. */
export function undo(review: number): Promise<Task> {
  return invoke<Task>("undo", { review });
}

/** The last stored storage result (quick, `null` before the first), or with `fresh` a new measurement (slow: it scans). */
export function storage(fresh: boolean): Promise<Storage | null> {
  return invoke<Storage | null>("storage", { fresh });
}

/** The latest sign that the item `key` was used, or `null` when there is none. Looks at its folders; may take a moment. */
export function lastSign(key: string): Promise<LastSign | null> {
  return invoke<LastSign | null>("last_sign", { key });
}

/** The folders apps that are no longer installed left behind, measured. Slow: it scans. */
export function leftoversFound(): Promise<LeftoversView> {
  return invoke<LeftoversView>("leftovers_found");
}

/** Queues moving the chosen folders (indexes into the `item`th app's `folders`) of the listing `review` to the Trash. */
export function cleanLeftovers(review: number, item: number, folders: number[]): Promise<Task> {
  return invoke<Task>("clean_leftovers", { review, item, folders });
}

/** Every package manager's cache and the folders in the cache folders nothing installed is named after, measured. */
export function cachesFound(): Promise<CachesView> {
  return invoke<CachesView>("caches_found");
}

/** Queues cleaning the caches (indexes into the listing `review`): one task for each of the system tool's, one for all folders. */
export function cleanCaches(review: number, caches: number[]): Promise<Task[]> {
  return invoke<Task[]>("clean_caches", { review, caches });
}

/** The packages nothing needs any more, as each package manager says, with the plan that removes each source's. */
export function orphansFound(): Promise<OrphansView> {
  return invoke<OrphansView>("orphans_found");
}

/** Queues removing the orphans of `source` listed in `review`. */
export function removeOrphans(review: number, source: string): Promise<Task> {
  return invoke<Task>("remove_orphans", { review, source });
}

/** What starts at login, and what owns each. */
export function startup(): Promise<Startup> {
  return invoke<Startup>("startup");
}

/** Which app opens each kind of file and link. */
export function defaults(): Promise<Defaults> {
  return invoke<Defaults>("defaults");
}

/** Plans turning the entry `id` that starts at login on (`enable`) or off. */
export function planStartup(id: string, enable: boolean): Promise<StartupChangeReview> {
  return invoke<StartupChangeReview>("plan_startup", { id, enable });
}

/** Queues the reviewed change to what starts at login. */
export function changeStartup(review: number): Promise<Task> {
  return invoke<Task>("change_startup", { review });
}

/** Plans making `app` (a desktop entry ID) the app that opens `mime`. */
export function planDefault(mime: string, app: string): Promise<DefaultChangeReview> {
  return invoke<DefaultChangeReview>("plan_default", { mime, app });
}

/** Queues the reviewed choice of app. */
export function changeDefault(review: number): Promise<Task> {
  return invoke<Task>("change_default", { review });
}

/** The installer the desktop asked the app to open ("Open with" on a file), once; `null` when there is none. */
export function takeOpenedFile(): Promise<string | null> {
  return invoke<string | null>("take_opened_file");
}

/** Calls `cb` each time the app is asked to open another installer while it runs: then `takeOpenedFile` has it. */
export function onOpenFile(cb: () => void): Promise<UnlistenFn> {
  return listen("open-file", () => cb());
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

/** Whether the app was started to check itself (`HOUSEKEEPER_SMOKE`): the page then runs `runSmoke` and reports. */
export function smokeMode(): Promise<boolean> {
  return invoke<boolean>("smoke_mode");
}

/** Ends the self-check: the backend prints what failed and exits. */
export function smokeReport(checked: number, failures: string[]): Promise<void> {
  return invoke<void>("smoke_report", { checked, failures });
}
