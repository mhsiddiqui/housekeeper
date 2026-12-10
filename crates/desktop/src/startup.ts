// What the Startup & defaults view and its review say, without React: which rows show, and how each
// kind, origin and choice reads (D71, D72).

import type { StartupTarget } from "./StartupView";
import type { DefaultApp, DefaultEntry, DefaultHow, StartupEntry } from "./types";

/** What an entry that starts at login is. */
export function kindText(kind: StartupEntry["kind"]): string {
  return kind === "autostart" ? "desktop entry" : "systemd unit";
}

/** Only a desktop entry can be turned on or off here; a unit is changed with systemctl. */
export function isChangeable(entry: StartupEntry): boolean {
  return entry.kind === "autostart";
}

/** The label of the button that changes `entry`, or `null` when it has none. */
export function startupActionText(entry: StartupEntry): string | null {
  if (!isChangeable(entry)) return null;
  return entry.enabled ? "Turn off…" : "Turn on…";
}

/** The text of a search: trimmed and lowercase, `""` for none. */
function needle(query: string): string {
  return query.trim().toLowerCase();
}

/** Whether `entry`'s name, ID, owner or command holds the search text. */
export function startupMatches(entry: StartupEntry, query: string): boolean {
  const q = needle(query);
  if (!q) return true;
  return [entry.name, entry.id, entry.owner?.name, entry.command].some((text) => text?.toLowerCase().includes(q));
}

/**
 * The entries to list: yours first, then the system's, each in their order. Units show only when asked for;
 * `hiddenUnits` counts the ones the search matches that this leaves out.
 */
export function visibleStartup(
  entries: StartupEntry[],
  query: string,
  showUnits: boolean,
): { rows: StartupEntry[]; hiddenUnits: number } {
  const matching = entries.filter((entry) => startupMatches(entry, query));
  const found = [...matching.filter((entry) => entry.from === "user"), ...matching.filter((entry) => entry.from !== "user")];
  if (showUnits) return { rows: found, hiddenUnits: 0 };
  const rows = found.filter(isChangeable);
  return { rows, hiddenUnits: found.length - rows.length };
}

/** The name of an app: its own, else its desktop entry ID. */
export function appLabel(app: DefaultApp): string {
  return app.name ?? app.id;
}

/** Who chose the app that opens a type now. */
export function howText(how: DefaultHow | null, shorten: (path: string) => string = (path) => path): string {
  if (!how) return "—";
  if (how.how === "first") return "nobody: the first app that opens it";
  return how.user ? `you (${shorten(how.file)})` : `the system (${shorten(how.file)})`;
}

/** Whether a type shows without "Show every type": the user chose its app, or it is a common one. */
export function shownByDefault(entry: DefaultEntry): boolean {
  return entry.common || (entry.how?.how === "chosen" && entry.how.user);
}

/** Whether the search text is in the type or in the name of the app that opens it. */
export function defaultMatches(entry: DefaultEntry, query: string): boolean {
  const q = needle(query);
  if (!q) return true;
  return [entry.mime, entry.app && appLabel(entry.app), entry.app?.id].some((text) => text?.toLowerCase().includes(q));
}

/** The types to list, in their order; `hidden` counts the ones the search matches that "Show every type" would add. */
export function visibleDefaults(
  entries: DefaultEntry[],
  query: string,
  showAll: boolean,
): { rows: DefaultEntry[]; hidden: number } {
  const found = entries.filter((entry) => defaultMatches(entry, query));
  if (showAll) return { rows: found, hidden: 0 };
  const rows = found.filter(shownByDefault);
  return { rows, hidden: found.length - rows.length };
}

/** "3 systemd units hidden". */
export function hiddenUnitsText(count: number): string {
  return `${count} systemd unit${count === 1 ? "" : "s"} hidden`;
}

/** "2 more types hidden". */
export function hiddenTypesText(count: number): string {
  return `${count} more type${count === 1 ? "" : "s"} hidden`;
}

/** The title of the review. */
export function modalTitle(target: StartupTarget): string {
  if (target.kind === "default") return `Open ${target.entry.mime} with ${target.appName}?`;
  return target.enable ? `Start ${target.entry.name} at login?` : `Stop ${target.entry.name} starting at login?`;
}

/** The one-sentence "how" of a change to what starts at login. */
export function startupHowText(from: StartupEntry["from"]): string {
  return from === "system"
    ? "Your file is changed; a system entry is never edited — you get your own copy in ~/.config/autostart."
    : "Your file is changed.";
}

/** The sentences of a change to a default app; `now` is the app that opens the type now. */
export function defaultHowText(now: DefaultApp | null): string[] {
  const sentences = ["Your ~/.config/mimeapps.list is changed, as xdg-mime default does."];
  if (now) sentences.push(`It opens with ${appLabel(now)} now.`);
  return sentences;
}

/** Said of every change. */
export const SAFETY_TEXT = "The file is copied first; Activity can undo this.";
