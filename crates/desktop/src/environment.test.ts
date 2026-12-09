import { describe, expect, it } from "vitest";
import {
  changeTitle,
  findingText,
  fixTab,
  folderNotes,
  preferredPath,
  readersText,
  scopeSettings,
  tilde,
} from "./environment";
import type { Environment } from "./types";

describe("readersText", () => {
  it("names a shell alone when both its login and terminal shells read the line", () => {
    expect(readersText(["bash-login", "bash-interactive", "zsh-login", "sh-login", "menu"])).toBe(
      "bash, zsh (login), sh (login), menu apps",
    );
    expect(readersText(["zsh-interactive", "fish"])).toBe("zsh (terminals), fish");
  });
});

describe("tilde", () => {
  it("shortens only paths inside the home folder", () => {
    expect(tilde("/home/ana/.bashrc", "/home/ana")).toBe("~/.bashrc");
    expect(tilde("/home/anabel/.bashrc", "/home/ana")).toBe("/home/anabel/.bashrc");
  });
});

describe("changeTitle", () => {
  it("names changes as the history does", () => {
    expect(changeTitle({ kind: "set-variable", name: "JAVA_HOME", value: "/opt/jdk" })).toBe(
      "Set JAVA_HOME to /opt/jdk",
    );
    expect(changeTitle({ kind: "set-variable", name: "GITHUB_TOKEN", value: "ghp_x" })).toBe("Set GITHUB_TOKEN");
    // Core's rule is case-sensitive: a lowercase name is written to a file like any other.
    expect(changeTitle({ kind: "set-variable", name: "api_token", value: "x" })).toBe("Set api_token to x");
    expect(changeTitle({ kind: "add-path", folder: "/opt/go/bin", end: true, moves: true })).toBe(
      "Move /opt/go/bin to the end of PATH",
    );
    expect(changeTitle({ kind: "share", name: "ll", alias: true, reach: "shells" })).toBe(
      "Give every shell the alias ll",
    );
  });
});

describe("findingText", () => {
  it("says a file on PATH apart from a folder that is missing", () => {
    expect(findingText({ kind: "missing", folder: "/home/ana/node", file: true }, "/home/ana")).toBe(
      "~/node is on PATH but is a file: PATH holds folders.",
    );
    expect(findingText({ kind: "missing", folder: "/opt/gone/bin" }, "/home/ana")).toBe(
      "/opt/gone/bin is on PATH but does not exist.",
    );
  });
});

describe("folderNotes", () => {
  it("counts the earlier copy from one and compares with what the menu apps get now", () => {
    const folder = { folder: "/opt/x", conditional: false, exists: true, same_as: 0 };
    expect(folderNotes(folder, [{ folder: "/usr/bin" }])).toEqual([
      "same folder as #1: never used",
      "not given to them now",
    ]);
    expect(folderNotes(folder)).toEqual(["same folder as #1: never used"]);
  });
});

describe("preferredPath", () => {
  const environment = (shell: string): Environment => ({
    settings: [],
    files: [],
    paths: [
      { reader: "bash-interactive", folders: [] },
      { reader: "zsh-interactive", folders: [] },
    ],
    session: {
      here: [{ name: "SHELL", value: shell, from_files: false }],
      menu: null,
      path: [],
      menu_path: null,
    },
    warnings: [],
  });

  it("starts from the user's own shell, in a terminal", () => {
    expect(preferredPath(environment("/usr/bin/zsh"))?.reader).toBe("zsh-interactive");
    expect(preferredPath(environment("/bin/bash"))?.reader).toBe("bash-interactive");
    expect(preferredPath(environment("/usr/bin/fish"))?.reader).toBe("bash-interactive");
  });
});

describe("fixTab", () => {
  it("lists a fix on the tab of what it is about", () => {
    expect(fixTab({ kind: "menu-lacks", name: "JAVA_HOME" })).toBe("variables");
    expect(fixTab({ kind: "bash-only", name: "ll", alias: true })).toBe("aliases");
    expect(fixTab({ kind: "bash-only", name: "EDITOR" })).toBe("variables");
    expect(fixTab({ kind: "obsolete", name: "fgrep", command: "fgrep" })).toBe("aliases");
    expect(fixTab({ kind: "missing", folder: "/opt/gone" })).toBe("path");
    expect(fixTab({ kind: "repeated", folder: "/opt/bin" })).toBe("path");
  });
});

describe("yours and the system's settings", () => {
  const at = (file: string) => ({ location: { file } });
  const settings = [at("/etc/profile.d/a.sh"), at("/home/u/.bashrc"), at("/etc/environment"), at("/home/u/.profile")];

  it("shows the ones in the user's files, and the system's only when asked, after them", () => {
    expect(scopeSettings(settings, "/home/u", false)).toEqual({ shown: [settings[1], settings[3]], hidden: 2 });
    expect(scopeSettings(settings, "/home/u", true)).toEqual({
      shown: [settings[1], settings[3], settings[0], settings[2]],
      hidden: 0,
    });
  });

  it("shows everything until the home folder is known", () => {
    expect(scopeSettings(settings, "", false)).toEqual({ shown: settings, hidden: 0 });
  });
});
