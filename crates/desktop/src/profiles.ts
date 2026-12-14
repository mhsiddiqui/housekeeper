// Profiles of the environment (D82), without React: how a profile is summed up, coloured and checked.

import type { ProfileView, Setting } from "./types";

/** The longest name of a profile, as the backend allows it. */
export const NAME_LIMIT = 40;

/** A colour for a profile: the same name always gives the same hue (0 to 359), so a profile keeps its colour. */
export function profileHue(name: string): number {
  let hash = 0;
  for (const char of name) hash = (hash * 31 + (char.codePointAt(0) ?? 0)) >>> 0;
  // Spread names that differ a little: a multiplicative step before the modulo.
  return Math.floor(((hash * 2654435761) >>> 0) / 4294967296 * 360);
}

/** What a profile sets, by kind. */
export function entryCounts(profile: ProfileView): { variables: number; aliases: number; folders: number; secrets: number } {
  const counts = { variables: 0, aliases: 0, folders: 0, secrets: 0 };
  for (const entry of profile.entries) {
    if (entry.kind === "variable") {
      counts.variables += 1;
      if (entry.secret) counts.secrets += 1;
    } else if (entry.kind === "alias") counts.aliases += 1;
    else counts.folders += 1;
  }
  return counts;
}

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** `2 variables · 1 PATH folder · 1 alias`; "Sets nothing yet" for an empty profile. */
export function profileSummary(profile: ProfileView): string {
  const { variables, aliases, folders } = entryCounts(profile);
  const parts = [
    variables > 0 ? plural(variables, "variable", "variables") : "",
    folders > 0 ? plural(folders, "PATH folder", "PATH folders") : "",
    aliases > 0 ? plural(aliases, "alias", "aliases") : "",
  ].filter((part) => part !== "");
  return parts.length === 0 ? "Sets nothing yet" : parts.join(" · ");
}

/**
 * The value the default gives the variable `name`: what a plain line of the startup files sets, other than Housekeeper's
 * own files (which hold the active profile's). `null` when no such line sets it, to a value only running it tells, or
 * to a secret.
 */
export function defaultValue(settings: Setting[], ownFiles: string[], name: string): string | null {
  for (const setting of settings) {
    if (setting.kind !== "variable" || setting.name !== name) continue;
    if (ownFiles.includes(setting.location.file) || setting.computed || setting.conditional) continue;
    if (typeof setting.value === "string") return setting.value;
  }
  return null;
}

/** Why `name` cannot be a profile's, as the backend would say; `null` when it can. `others` are the other profiles. */
export function nameProblem(name: string, others: string[]): string | null {
  if (name === "") return "Give it a name.";
  if (name.trim() !== name) return "A name cannot start or end with a space.";
  if ([...name].length > NAME_LIMIT) return `At most ${NAME_LIMIT} characters.`;
  if (!/^[\p{L}\p{N} _.-]+$/u.test(name)) return "Letters, digits, spaces, - _ and . only.";
  if (name.toLowerCase() === "default") return "“default” is what no profile changes.";
  if (others.some((other) => other.toLowerCase() === name.toLowerCase())) return "There is a profile with that name.";
  return null;
}

/**
 * The active profile when it is what wrote `setting`: the setting is in one of Housekeeper's own files and the active
 * profile has an entry of that name. `null` otherwise, for a line of the user's and for the default's own entries.
 */
export function writtenByProfile(
  profiles: { active: string | null; profiles: ProfileView[]; own_files: string[] },
  setting: Setting,
): string | null {
  if (profiles.active === null || !profiles.own_files.includes(setting.location.file)) return null;
  if (setting.kind !== "variable" && setting.kind !== "alias") return null;
  const profile = profiles.profiles.find((other) => other.name === profiles.active);
  const found = profile?.entries.some((entry) =>
    setting.kind === "alias" ? entry.kind === "alias" && entry.name === setting.name : entry.kind === "variable" && entry.name === setting.name,
  );
  return found ? profiles.active : null;
}
