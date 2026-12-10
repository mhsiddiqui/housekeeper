// How removals, installs, tasks and the history read, without React.

import { formatSize } from "./library";
import type {
  Change,
  ChangeOutcome,
  FilesSummary,
  Fit,
  HistoryEntry,
  InstallAfter,
  Leftover,
  LeftoverKind,
  LockHolder,
  ShellLine,
  Step,
  StepOutcome,
  Task,
  TaskState,
  Tier,
} from "./types";

/** A step in words: who runs it, what it does, and the command when it runs one. */
export interface StepText {
  who: string;
  text: string;
  command: string | null;
}

export function describeStep(step: Step): StepText {
  const who = step.by === "helper" ? "Administrator (asks for your password)" : "You";
  const { action } = step;
  switch (action.kind) {
    case "run":
      return { who, text: "Run a command", command: commandLine(action.argv) };
    case "trash":
      return { who, text: `Move ${action.path} to the Trash`, command: null };
    case "remove-packages":
      return { who, text: `Remove ${listText(action.packages)} with ${action.tool}`, command: commandLine(action.argv) };
    case "move":
      return { who, text: `Move ${action.from} to ${action.to}`, command: null };
    case "write-file":
      return { who, text: `Write ${action.path}`, command: null };
    case "install-package-file":
      return { who, text: `Install ${action.file} with ${action.tool}`, command: commandLine(action.argv) };
    case "copy-file":
      return { who, text: `Copy ${action.from} to ${action.to}`, command: null };
    case "upgrade-packages":
      return {
        who,
        text: `Update ${listText(action.packages.map((to) => to.package))} with ${action.tool}`,
        command: commandLine(action.argv),
      };
    case "upgrade-system":
      return { who, text: `Update the whole system with ${action.tool}`, command: commandLine(action.argv) };
    case "hold-package":
      return {
        who,
        text: `${action.hold ? "Hold" : "Release"} ${action.package} with ${action.tool}`,
        command: commandLine(action.argv),
      };
    case "clean-package-cache":
      return { who, text: `Empty the cache of ${action.tool}`, command: commandLine(action.argv) };
    case "download": {
      const checked = action.digest
        ? `, checked against the ${action.digest.algorithm === "sha1" ? "SHA-1" : "SHA-256"} ${action.digest.from} gives`
        : "";
      return { who, text: `Download ${action.url} to ${action.to}${checked}`, command: null };
    }
    case "replace-file":
      return { who, text: `Write ${action.path} whole`, command: null };
    case "edit-line":
      return {
        who,
        text:
          action.with === undefined
            ? `Take line ${action.line} out of ${action.path}`
            : `Change line ${action.line} of ${action.path}`,
        command: null,
      };
    case "append-text":
      return { who, text: `Add lines at the end of ${action.path}`, command: null };
    case "restore-file":
      return {
        who,
        text:
          action.copy === undefined
            ? `Remove ${action.path}, which was not there before`
            : `Put back ${action.path} from ${action.copy}`,
        command: null,
      };
    case "store-secret":
      return { who, text: `Keep ${action.name}'s value in the keyring`, command: commandLine(action.argv) };
  }
}

/** `argv` as one line, quoting arguments that are empty or hold spaces or quotes, as the CLI prints it. */
export function commandLine(argv: string[]): string {
  return argv
    .map((arg) => (arg === "" || /[\s'"]/.test(arg) ? `'${arg.replace(/'/g, `'\\''`)}'` : arg))
    .join(" ");
}

/** `a`, `a and b`, `a, b and c`. */
export function listText(items: string[]): string {
  if (items.length <= 1) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

/** `text` with its first letter capital, for a clause core words to follow a label ("this version is installed…"). */
export function sentence(text: string): string {
  const first = text.charAt(0);
  return first !== "" && first !== first.toUpperCase() ? first.toUpperCase() + text.slice(1) : text;
}

/** How an item is removed, in words. */
export const TIER_TEXT: Record<Tier, string> = {
  "own-uninstaller": "With its own uninstaller",
  "package-manager": "Through its package manager",
  "format-convention": "As its format's convention says: the file and what was made for it",
  recipe: "With a reviewed recipe",
  manifest: "From the record made when it was installed",
  unknown: "Not known: nothing records how it was installed",
};

export const LEFTOVER_KIND_TEXT: Record<LeftoverKind, string> = {
  config: "Settings",
  cache: "Cache",
  data: "Data",
  state: "History and state",
};

/** What a startup-file line does with the item, or why it stays, as the removal review notes it (D66). */
export function lineText(line: ShellLine): string {
  if (line.stays) return `Stays: ${line.stays}`;
  switch (line.only?.kind) {
    case "path":
      return "Puts its folder on PATH";
    case "variable":
      return `Sets ${line.only.name} to its folder`;
    case "source":
      return "Loads a file of its";
    case "installer":
      return "Its installer added it";
    case undefined:
      return "Does more than point at it";
  }
}

/** `2.1 MB`, or `at least 2.1 MB` when only part of the folder was measured. */
export function leftoverSize(folder: Leftover): string {
  if (folder.size_bytes === null) return "size unknown";
  const size = formatSize(folder.size_bytes);
  return folder.size_complete ? size : `at least ${size}`;
}

/** `1,204 files recorded by its source, 85.3 MB; 3 of them already missing`. */
export function filesText(files: FilesSummary): string {
  const count = `${files.count.toLocaleString("en-US")} file${files.count === 1 ? "" : "s"}`;
  const where = files.from.kind === "recorded" ? "recorded by its source" : `in ${files.from.path}`;
  const missing = files.missing > 0 ? `; ${files.missing.toLocaleString("en-US")} of them already missing` : "";
  return `${count} ${where}, ${formatSize(files.size_bytes)}${missing}`;
}

/** Whether a downloaded file suits this computer, in words. */
export function fitText(fit: Fit): string {
  switch (fit.kind) {
    case "fits":
      return "Fits this system";
    case "other-system":
      return `Made for another system (${listText(fit.families)})`;
    case "source-missing":
      return `Its source is missing (${fit.reason})`;
    case "other-arch":
      return `Built for another processor (${fit.arch})`;
  }
}

export const OUTCOME_TEXT: Record<ChangeOutcome, string> = {
  done: "Done",
  failed: "Failed",
  "not-done": "Not done",
};

/** What a change is, in a word: Activity's label for a task. */
export const CHANGE_TEXT: Record<Change, string> = {
  remove: "Remove",
  install: "Install",
  icon: "Icon",
  update: "Update",
  hold: "Hold",
  unhold: "Unhold",
  environment: "Environment",
  undo: "Undo",
  leftovers: "Leftovers",
  caches: "Caches",
  orphans: "Orphans",
  startup: "Startup",
  defaults: "Default app",
};

/** A change once made: History's heading for an entry. */
export const CHANGE_DONE_TEXT: Record<Change, string> = {
  remove: "Removed",
  install: "Installed",
  icon: "Icon changed",
  update: "Updated",
  hold: "Held",
  unhold: "Released",
  environment: "Environment changed",
  undo: "Undone",
  leftovers: "Leftovers removed",
  caches: "Caches cleaned",
  orphans: "Orphans removed",
  startup: "Startup changed",
  defaults: "Default app changed",
};

/** A change being made: the toast when it is queued. */
export const CHANGE_DOING_TEXT: Record<Change, string> = {
  remove: "Removing",
  install: "Installing",
  icon: "Changing the icon of",
  update: "Updating",
  hold: "Holding",
  unhold: "Releasing",
  environment: "Changing the environment:",
  undo: "Undoing",
  leftovers: "Removing the leftovers of",
  caches: "Cleaning",
  orphans: "Removing the orphans of",
  startup: "Changing what starts at login:",
  defaults: "Changing the default app:",
};

export function stepOutcomeText(outcome: StepOutcome): string {
  switch (outcome.state) {
    case "done":
      return "Done";
    case "failed":
      return `Failed: ${outcome.reason}`;
    case "skipped":
      return `Skipped: ${outcome.reason}`;
  }
}

/** `Waiting for apt (process 4242) to let go of /var/lib/dpkg/lock-frontend`, saying less when less is known. */
function waitingText(holder: LockHolder): string {
  const program = holder.program ?? (holder.pid !== null ? "process" : "another program");
  const pid = holder.pid === null ? "" : holder.program === null ? ` ${holder.pid}` : ` (process ${holder.pid})`;
  return `Waiting for ${program}${pid} to let go of ${holder.lock}`;
}

/** Where a task is, in words. */
export function taskStateText(state: TaskState): string {
  switch (state.state) {
    case "queued":
      return "Waiting its turn";
    case "checking":
      return "Checking the plan again";
    case "waiting":
      return waitingText(state.holder);
    case "running":
      return "Running…";
    case "finished":
      return OUTCOME_TEXT[state.outcome];
    case "refused":
      return `Not done: changed since you reviewed it (${state.reason})`;
    case "cancelled":
      return "Cancelled before it started";
  }
}

/** Not over yet: what the Activity badge counts. */
export function isActive(task: Task): boolean {
  const { state } = task.state;
  return state === "queued" || state === "checking" || state === "waiting" || state === "running";
}

export function activeCount(tasks: Task[]): number {
  return tasks.filter(isActive).length;
}

/** Can still be cancelled: it has not started. */
export function isCancellable(task: Task): boolean {
  return task.state.state === "queued" || task.state.state === "waiting";
}

/**
 * The files a finished update downloaded that still wait for their install review, with their index on the task: one
 * whose install is queued, running or done is no longer offered.
 */
export function downloadsToInstall(task: Task, tasks: Task[]): { after: InstallAfter; index: number }[] {
  if (task.state.state !== "finished" || task.state.outcome !== "done") return [];
  const taken = new Set(
    tasks
      .filter(
        (other) =>
          other.change === "install" &&
          (isActive(other) || (other.state.state === "finished" && other.state.outcome === "done")),
      )
      .map((other) => other.item),
  );
  return task.installs.map((after, index) => ({ after, index })).filter(({ after }) => !taken.has(after.file));
}

/**
 * For an update the root helper refused because it would now also remove packages its plan did not show (D59): what
 * it named, and the same updates to plan again allowing those and the removals allowed before. `null` otherwise, and
 * once a later update of the same source is queued, running or done.
 */
export function removalsToAllow(
  task: Task,
  tasks: Task[],
): { reported: string[]; items: string[]; allowRemovals: string[] } | null {
  if (task.change !== "update" || task.state.state !== "finished" || task.state.outcome !== "failed") return null;
  const retried = tasks.some(
    (other) =>
      other.id > task.id &&
      other.change === "update" &&
      other.item === task.item &&
      (isActive(other) || (other.state.state === "finished" && other.state.outcome === "done")),
  );
  const reported = [...new Set((task.entry?.steps ?? []).flatMap((record) => record.would_remove ?? []))];
  if (retried || reported.length === 0) return null;
  const allowRemovals = [...task.allowed_removals, ...reported.filter((id) => !task.allowed_removals.includes(id))];
  return { reported, items: task.updates, allowRemovals };
}

/** How far along a state is: queued, then on its way, then over. A state never goes back to an earlier stage. */
function stage(state: TaskState): number {
  switch (state.state) {
    case "queued":
      return 0;
    case "checking":
    case "waiting":
    case "running":
      return 1;
    default:
      return 2;
  }
}

/**
 * The tasks with `incoming` in, oldest first. A task already known keeps its place and takes the incoming state unless
 * that state is behind the known one (a list fetched before the event arrived).
 */
export function mergeTask(tasks: Task[], incoming: Task): Task[] {
  const index = tasks.findIndex((task) => task.id === incoming.id);
  if (index < 0) return [...tasks, incoming].sort((a, b) => a.queued_at - b.queued_at || a.id - b.id);
  if (stage(incoming.state) < stage(tasks[index].state)) return tasks;
  const next = [...tasks];
  next[index] = incoming;
  return next;
}

/** The tasks, newest first. */
export function newestTasksFirst(tasks: Task[]): Task[] {
  return [...tasks].sort((a, b) => b.queued_at - a.queued_at || b.id - a.id);
}

/** The changes whose steps keep copies of the files they change, which an undo puts back (D63, D72). */
const UNDOABLE: Change[] = ["environment", "startup", "defaults", "undo"];

/** Whether a change of the history can be undone, or was undone already. */
export type UndoState = "undoable" | "undone" | null;

/**
 * For each entry (oldest first, as the history keeps them): a change to the environment, to what starts at login or to
 * a default app, or an undo, whose steps kept copies can be undone, unless a later undo that went through undid it already.
 */
export function undoStates(entries: HistoryEntry[]): UndoState[] {
  return entries.map((entry, index) => {
    if (!UNDOABLE.includes(entry.change)) return null;
    if (!entry.steps.some((record) => record.outcome.state === "done" && record.backup)) return null;
    const undone = entries
      .slice(index + 1)
      .some(
        (later) =>
          later.change === "undo" && later.outcome === "done" && later.undoes === entry.at && later.item === entry.item,
      );
    return undone ? "undone" : "undoable";
  });
}

/**
 * The history (oldest first, as the file keeps it) newest first, each entry with its number (1 the oldest) and whether
 * it can be undone; entries at the same second keep the file's order reversed (the later one first).
 */
export function newestEntriesFirst(entries: HistoryEntry[]): { entry: HistoryEntry; number: number; undo: UndoState }[] {
  const states = undoStates(entries);
  return entries
    .map((entry, index) => ({ entry, number: index + 1, undo: states[index] }))
    .reverse()
    .sort((a, b) => b.entry.at - a.entry.at);
}

/**
 * The tasks Activity keeps above the saved history: those with no history entry of their own (queued, running,
 * waiting, cancelled, refused, or one whose entry could not be written) and finished ones that still offer something to
 * do (a download's install review, an update to try again). Every other finished task is its history entry, listed once
 * below.
 */
export function tasksShownNow(tasks: Task[]): Task[] {
  return tasks.filter(
    (task) =>
      task.entry === null ||
      task.history_error !== null ||
      downloadsToInstall(task, tasks).length > 0 ||
      removalsToAllow(task, tasks) !== null,
  );
}

/** The history's entries (as `newestEntriesFirst` gives them) without those a task in `shown` is showing already. */
export function entriesNotInTasks<T extends { entry: HistoryEntry }>(rows: T[], shown: Task[]): T[] {
  const keys = new Set(shown.flatMap((task) => (task.entry ? [`${task.entry.at}|${task.entry.item}`] : [])));
  return rows.filter(({ entry }) => !keys.has(`${entry.at}|${entry.item}`));
}

/** The local date and time, `YYYY-MM-DD HH:MM`. */
export function formatDateTime(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
