// How the environment reads, without React: who reads a line, where it is set, what a PATH folder or a finding is,
// and what a change does, in the CLI's words.

import type {
  AddedBy,
  EnvChange,
  Environment,
  Finding,
  LineChange,
  Location,
  PathFolder,
  Reach,
  Reader,
  Setting,
  ShellPath,
} from "./types";

/** `~/x` for a path in the home folder `home`; the path as it is while `home` is not known (empty). */
export function tilde(path: string, home: string): string {
  if (!home) return path;
  if (path === home) return "~";
  return path.startsWith(`${home}/`) ? `~${path.slice(home.length)}` : path;
}

/** `~/.bashrc:12`. */
export function locationText(location: Location, home: string): string {
  return `${tilde(location.file, home)}:${location.line}`;
}

/** What a reader is called: "bash in a terminal". */
export const READER_NAME: Record<Reader, string> = {
  "bash-login": "a login bash",
  "bash-interactive": "bash in a terminal",
  "zsh-login": "a login zsh",
  "zsh-interactive": "zsh in a terminal",
  "sh-login": "a login sh",
  fish: "fish",
  menu: "apps started from the menu",
};

/** `bash, zsh (login), menu apps`: a shell whose login and terminal shells both read it is named alone. */
export function readersText(seenBy: Reader[]): string {
  const has = (reader: Reader) => seenBy.includes(reader);
  const parts: string[] = [];
  for (const [shell, login, terminal] of [
    ["bash", "bash-login", "bash-interactive"],
    ["zsh", "zsh-login", "zsh-interactive"],
  ] as const) {
    if (has(login) && has(terminal)) parts.push(shell);
    else if (has(login)) parts.push(`${shell} (login)`);
    else if (has(terminal)) parts.push(`${shell} (terminals)`);
  }
  if (has("sh-login")) parts.push("sh (login)");
  if (has("fish")) parts.push("fish");
  if (has("menu")) parts.push("menu apps");
  return parts.join(", ");
}

/** Where a line is, and the line that loads its file: `~/.cargo/env:9 (from ~/.profile:27)`. */
export function setInText(setting: Setting, home: string): string {
  const at = locationText(setting.location, home);
  const [from, ...more] = setting.loaded_from ?? [];
  return from ? `${at} (from ${locationText(from, home)}${more.length > 0 ? ", …" : ""})` : at;
}

/** Who added a line: the installed item's name, or a known tool's with "(not installed)". */
export function addedByText(addedBy: AddedBy | undefined): string {
  if (!addedBy) return "";
  return addedBy.item ? addedBy.title : `${addedBy.title} (not installed)`;
}

/** The settings of each kind, in the order the shells meet them; PATH changes are the PATH tab's. */
export function settingsByKind(environment: Environment): {
  variables: Setting[];
  aliases: Setting[];
  commands: Setting[];
} {
  const { settings } = environment;
  return {
    variables: settings.filter((setting) => setting.kind === "variable"),
    aliases: settings.filter((setting) => setting.kind === "alias"),
    commands: settings.filter((setting) => setting.kind === "command"),
  };
}

/**
 * The shell this session's user logs in with (`SHELL`), in a terminal, when its files are read; else the first shell
 * whose PATH was worked out.
 */
export function preferredPath(environment: Environment): ShellPath | undefined {
  const shell = environment.session?.here.find((variable) => variable.name === "SHELL")?.value ?? "";
  const name = shell.slice(shell.lastIndexOf("/") + 1);
  const preferred: Reader =
    name === "zsh" ? "zsh-interactive" : name === "fish" ? "fish" : name === "sh" || name === "dash" ? "sh-login" : "bash-interactive";
  return environment.paths.find((path) => path.reader === preferred) ?? environment.paths[0];
}

/**
 * What to know about a folder of a worked-out PATH; `running` is the PATH the menu apps get now, to compare theirs
 * with.
 */
export function folderNotes(folder: PathFolder, running?: { folder: string }[] | null): string[] {
  const notes: string[] = [];
  if (folder.conditional) notes.push("conditional");
  if (!folder.exists) notes.push("no such folder");
  if (folder.same_as !== undefined) notes.push(`same folder as #${folder.same_as + 1}: never used`);
  if (running && !running.some((other) => other.folder === folder.folder)) notes.push("not given to them now");
  return notes;
}

/** Who added the PATH change at `at`. */
export function pathAddedBy(environment: Environment, at: Location | undefined): string {
  if (!at) return "";
  const setting = environment.settings.find(
    (candidate) =>
      candidate.kind === "path" && candidate.location.file === at.file && candidate.location.line === at.line,
  );
  return addedByText(setting?.added_by);
}

/** A finding, as a sentence. */
export function findingText(finding: Finding, home: string): string {
  switch (finding.kind) {
    case "bash-only":
      return `Only bash gets ${finding.alias ? "the alias " : ""}${finding.name}; zsh, your shell, does not read the lines that set it.`;
    case "menu-lacks":
      return `Apps started from the menu (an IDE, an editor) do not get ${finding.name}, which development tools look for; only shells set it.`;
    case "library-path":
      return "LD_LIBRARY_PATH is set for every program: each loads libraries from its folders before the system's, which can break programs built for other versions. Setting it only for the program that needs it is safer.";
    case "repeated":
      return `${tilde(finding.folder, home)} is put on PATH again where an earlier copy already is, so it never counts.`;
    case "missing":
      return finding.file
        ? `${tilde(finding.folder, home)} is on PATH but is a file: PATH holds folders.`
        : `${tilde(finding.folder, home)} is on PATH but does not exist.`;
    case "hides":
      return `The alias ${finding.name} hides ${finding.program}: typing ${finding.name} runs ${finding.runs} instead (scripts still run the program).`;
    case "obsolete":
      return `The alias ${finding.name} runs ${finding.command}, which GNU grep calls obsolescent (newer versions warn each time); grep ${finding.command === "fgrep" ? "-F" : "-E"} does the same.`;
    case "plain-secret":
      return `${finding.name} looks like a secret and is written in plain text, where any program that reads the file, and any copy of it, has it; the keyring keeps it encrypted.`;
  }
}

/** The Environment view's tabs. */
export type EnvTab = "variables" | "aliases" | "path";

/** The tab a suggested fix is about, where it is listed: a variable's, an alias's or a PATH folder's. */
export function fixTab(finding: Finding): EnvTab {
  switch (finding.kind) {
    case "bash-only":
      return finding.alias ? "aliases" : "variables";
    case "menu-lacks":
    case "library-path":
    case "plain-secret":
      return "variables";
    case "hides":
    case "obsolete":
      return "aliases";
    case "repeated":
    case "missing":
      return "path";
  }
}

export const REACH_TEXT: Record<Reach, string> = {
  everywhere: "every shell and the apps started from the menu",
  shells: "every shell",
  menu: "the apps started from the menu",
};

/** A change in words, as the history names it: "Set JAVA_HOME to /opt/jdk". */
export function changeTitle(change: EnvChange): string {
  const text = (() => {
    switch (change.kind) {
      case "set-variable":
        return isSecret(change.name) ? `set ${change.name}` : `set ${change.name} to ${change.value}`;
      case "unset-variable":
        return `unset ${change.name}`;
      case "set-alias":
        return `set the alias ${change.name} to ${change.value}`;
      case "unset-alias":
        return `unset the alias ${change.name}`;
      case "add-path": {
        const where = change.moves ? (change.end ? "to the end" : "to the front") : change.end ? "at the end" : "at the front";
        return `${change.moves ? "move" : "put"} ${change.folder} ${where} of PATH`;
      }
      case "remove-path":
        return `take ${change.folder} off PATH`;
      case "drop-repeats":
        return `take the repeats of ${change.folder} off PATH`;
      case "share":
        return `give ${REACH_TEXT[change.reach]} ${change.alias ? "the alias " : ""}${change.name}`;
      case "move-to-keyring":
        return `move ${change.name} into the keyring`;
      case "create-profile":
        return change.from ? `make the profile ${change.name} from ${change.from}` : `make the profile ${change.name}`;
      case "delete-profile":
        return `delete the profile ${change.name}`;
      case "rename-profile":
        return `rename the profile ${change.from} to ${change.to}`;
      case "use-profile":
        return change.name === null ? "go back to the default" : `use the profile ${change.name}`;
    }
  })();
  const profile = "profile" in change ? change.profile : undefined;
  const full = profile ? `${text} in the profile ${profile}` : text;
  return full.charAt(0).toUpperCase() + full.slice(1);
}

/** Whether a variable's name says it holds a secret (D65): it ends in `_KEY`, or holds TOKEN, SECRET or PASSWORD. */
export function isSecret(name: string): boolean {
  return name.endsWith("_KEY") || ["TOKEN", "SECRET", "PASSWORD"].some((word) => name.includes(word));
}

/** The lines a change writes, changes or takes out, one group per file (and line, for a line of the user's). */
export function lineGroups(lines: LineChange[]): { file: string; line?: number; changes: LineChange[] }[] {
  const groups: { file: string; line?: number; changes: LineChange[] }[] = [];
  for (const change of lines) {
    const last = groups[groups.length - 1];
    if (last && last.file === change.file && last.line === change.line) last.changes.push(change);
    else groups.push({ file: change.file, line: change.line, changes: [change] });
  }
  return groups;
}

/**
 * The settings of the user's own startup files (under `home`) first and, with `showSystem`, those of the system's files
 * after them; without it the system's are only counted. With no `home` known nothing is the user's, so all are shown.
 */
export function scopeSettings<T extends { location: { file: string } }>(
  settings: T[],
  home: string,
  showSystem: boolean,
): { shown: T[]; hidden: number } {
  if (home === "") return { shown: settings, hidden: 0 };
  const yours = settings.filter((setting) => setting.location.file.startsWith(`${home}/`));
  const system = settings.filter((setting) => !setting.location.file.startsWith(`${home}/`));
  return showSystem ? { shown: [...yours, ...system], hidden: 0 } : { shown: yours, hidden: system.length };
}
