import { describe, expect, it } from "vitest";
import { defaultValue, entryCounts, nameProblem, profileHue, profileSummary, writtenByProfile } from "./profiles";
import type { ProfileView, Setting } from "./types";

const profile = (entries: ProfileView["entries"]): ProfileView => ({ name: "work", note: "", entries });

describe("a profile's summary", () => {
  it("counts each kind and says when it is empty", () => {
    expect(profileSummary(profile([]))).toBe("Sets nothing yet");
    const entries: ProfileView["entries"] = [
      { kind: "variable", name: "A", value: "1", secret: false, reach: "everywhere" },
      { kind: "variable", name: "B_KEY", value: null, secret: true, reach: "shells" },
      { kind: "path", folder: "/opt/bin", end: false, reach: "everywhere" },
      { kind: "alias", name: "gs", value: "git status" },
    ];
    expect(profileSummary(profile(entries))).toBe("2 variables · 1 PATH folder · 1 alias");
    expect(entryCounts(profile(entries))).toEqual({ variables: 2, aliases: 1, folders: 1, secrets: 1 });
  });
});

describe("a profile's colour", () => {
  it("is the same for the same name and differs for names that differ a little", () => {
    expect(profileHue("work")).toBe(profileHue("work"));
    const hues = new Set(["work", "work2", "home", "Home", "client-a", "client-b"].map(profileHue));
    expect(hues.size).toBeGreaterThanOrEqual(5);
    expect([...hues].every((hue) => hue >= 0 && hue < 360)).toBe(true);
  });
});

describe("the default's value of a variable", () => {
  const variable = (name: string, value: string | null, file: string, over: Partial<Setting> = {}) =>
    ({ kind: "variable", name, value, secret: false, location: { file, line: 1 }, seen_by: [], conditional: false, computed: false, ...over }) as Setting;
  const own = ["/home/u/.config/housekeeper/env.sh"];

  it("is what a line of the user's sets, not what Housekeeper's file holds for the active profile", () => {
    const settings = [
      variable("JAVA_HOME", "/opt/jdk21", own[0]),
      variable("JAVA_HOME", "/usr/lib/jvm/17", "/home/u/.bashrc"),
    ];
    expect(defaultValue(settings, own, "JAVA_HOME")).toBe("/usr/lib/jvm/17");
    expect(defaultValue(settings, own, "EDITOR")).toBeNull();
  });

  it("is none when the line sets it under a condition or to what only running it tells", () => {
    expect(defaultValue([variable("A", "1", "/home/u/.bashrc", { conditional: true })], own, "A")).toBeNull();
    expect(defaultValue([variable("A", null, "/home/u/.bashrc", { computed: true })], own, "A")).toBeNull();
  });
});

describe("a profile's name", () => {
  it("is checked as the backend checks it", () => {
    expect(nameProblem("Client A", ["work"])).toBeNull();
    expect(nameProblem("", [])).toBe("Give it a name.");
    expect(nameProblem(" x", [])).toMatch(/space/);
    expect(nameProblem("a/b", [])).toMatch(/Letters/);
    expect(nameProblem("Default", [])).toMatch(/default/);
    expect(nameProblem("WORK", ["work"])).toBe("There is a profile with that name.");
    expect(nameProblem("x".repeat(41), [])).toMatch(/At most 40/);
  });
});

describe("who wrote a setting", () => {
  const own = ["/home/u/.config/housekeeper/env.sh"];
  const profiles = {
    active: "work" as string | null,
    own_files: own,
    profiles: [
      {
        name: "work",
        note: "",
        entries: [
          { kind: "variable" as const, name: "EDITOR", value: "nvim", secret: false, reach: "everywhere" as const },
          { kind: "alias" as const, name: "gs", value: "git status" },
        ],
      },
    ],
  };
  const setting = (kind: string, name: string, file: string) => ({ kind, name, location: { file, line: 1 } }) as Setting;

  it("is the active profile for what it set in Housekeeper's files, not for the default's entries or the user's lines", () => {
    expect(writtenByProfile(profiles, setting("variable", "EDITOR", own[0]))).toBe("work");
    expect(writtenByProfile(profiles, setting("alias", "gs", own[0]))).toBe("work");
    expect(writtenByProfile(profiles, setting("variable", "PAGER", own[0]))).toBeNull();
    expect(writtenByProfile(profiles, setting("variable", "EDITOR", "/home/u/.bashrc"))).toBeNull();
    expect(writtenByProfile({ ...profiles, active: null }, setting("variable", "EDITOR", own[0]))).toBeNull();
  });
});
