import { describe, expect, it } from "vitest";
import {
  defaultHowText,
  hiddenTypesText,
  hiddenUnitsText,
  howText,
  kindText,
  modalTitle,
  startupActionText,
  startupHowText,
  visibleDefaults,
  visibleStartup,
} from "./startup";
import type { DefaultApp, DefaultEntry, StartupEntry } from "./types";

function entry(id: string, over: Partial<StartupEntry> = {}): StartupEntry {
  const autostart = id.startsWith("autostart:");
  return {
    id,
    kind: autostart ? "autostart" : "user-unit",
    name: id.split(":")[1],
    command: null,
    file: `/x/${id}`,
    from: "user",
    enabled: true,
    off_because: null,
    owner: null,
    ...over,
  };
}

const app = (id: string, name: string | null = null): DefaultApp => ({ id, name, item: null, item_name: null });

function type(mime: string, over: Partial<DefaultEntry> = {}): DefaultEntry {
  return { mime, app: app("a.desktop", "Alpha"), how: null, others: [], common: false, ...over };
}

const ENTRIES = [
  entry("autostart:dropbox.desktop", { command: "dropbox start", owner: { source: "dpkg", key: "dropbox", name: "Dropbox" } }),
  entry("autostart:slack.desktop"),
  entry("unit:pipewire.service", { command: "/usr/bin/pipewire" }),
  entry("unit:dropbox-sync.service"),
];

describe("what starts at login", () => {
  it("lists desktop entries only, and counts the units it leaves out", () => {
    const { rows, hiddenUnits } = visibleStartup(ENTRIES, "", false);
    expect(rows.map((row) => row.id)).toEqual(["autostart:dropbox.desktop", "autostart:slack.desktop"]);
    expect(hiddenUnits).toBe(2);
  });

  it("puts yours before the system's, each in their order", () => {
    const entries = [
      entry("autostart:a.desktop", { from: "system" }),
      entry("autostart:b.desktop"),
      entry("autostart:c.desktop", { from: "system" }),
      entry("autostart:d.desktop"),
    ];
    expect(visibleStartup(entries, "", false).rows.map((row) => row.name)).toEqual(["b.desktop", "d.desktop", "a.desktop", "c.desktop"]);
  });

  it("lists units too when asked, in their order", () => {
    const { rows, hiddenUnits } = visibleStartup(ENTRIES, "", true);
    expect(rows).toHaveLength(4);
    expect(hiddenUnits).toBe(0);
  });

  it("searches name, id, owner and command without regard to case, and counts only hidden units that match", () => {
    expect(visibleStartup(ENTRIES, "DROPBOX", false)).toMatchObject({ hiddenUnits: 1 });
    expect(visibleStartup(ENTRIES, "DROPBOX", false).rows.map((row) => row.name)).toEqual(["dropbox.desktop"]);
    expect(visibleStartup(ENTRIES, "dropbox start", true).rows).toHaveLength(1);
    expect(visibleStartup(ENTRIES, "  pipewire ", true).rows.map((row) => row.id)).toEqual(["unit:pipewire.service"]);
    expect(visibleStartup(ENTRIES, "nothing like this", true).rows).toEqual([]);
  });

  it("offers Turn off or Turn on for a desktop entry and nothing for a unit", () => {
    expect(startupActionText(entry("autostart:a.desktop"))).toBe("Turn off…");
    expect(startupActionText(entry("autostart:a.desktop", { enabled: false }))).toBe("Turn on…");
    expect(startupActionText(entry("unit:a.service"))).toBeNull();
  });

  it("names the kind", () => {
    expect(kindText("autostart")).toBe("desktop entry");
    expect(kindText("user-unit")).toBe("systemd unit");
  });

  it("pluralises the hidden count", () => {
    expect(hiddenUnitsText(1)).toBe("1 systemd unit hidden");
    expect(hiddenUnitsText(5)).toBe("5 systemd units hidden");
  });
});

describe("default apps", () => {
  const DEFAULTS = [
    type("text/html", { common: true, how: { how: "first" } }),
    type("image/png", { how: { how: "chosen", file: "~/.config/mimeapps.list", user: true } }),
    type("image/gif", { how: { how: "chosen", file: "/usr/share/applications/mimeapps.list", user: false } }),
    type("application/x-foo", { app: null }),
  ];

  it("shows the types the user chose and the common ones, not the rest", () => {
    const { rows, hidden } = visibleDefaults(DEFAULTS, "", false);
    expect(rows.map((row) => row.mime)).toEqual(["text/html", "image/png"]);
    expect(hidden).toBe(2);
  });

  it("shows every type when asked", () => {
    expect(visibleDefaults(DEFAULTS, "", true).rows).toHaveLength(4);
  });

  it("searches by type or by the app's name or ID", () => {
    expect(visibleDefaults(DEFAULTS, "IMAGE", true).rows.map((row) => row.mime)).toEqual(["image/png", "image/gif"]);
    expect(visibleDefaults(DEFAULTS, "alpha", true).rows).toHaveLength(3);
    const noName = [type("a/b", { app: app("viewer.desktop") })];
    expect(visibleDefaults(noName, "viewer", true).rows).toHaveLength(1);
  });

  it("counts what the search finds in the types left out", () => {
    expect(visibleDefaults(DEFAULTS, "image", false)).toMatchObject({ hidden: 1 });
    expect(hiddenTypesText(1)).toBe("1 more type hidden");
    expect(hiddenTypesText(2)).toBe("2 more types hidden");
  });

  it("says who chose the app", () => {
    expect(howText({ how: "chosen", file: "~/.config/mimeapps.list", user: true })).toBe("you (~/.config/mimeapps.list)");
    expect(howText({ how: "chosen", file: "/usr/share/applications/mimeapps.list", user: false })).toBe(
      "the system (/usr/share/applications/mimeapps.list)",
    );
    expect(howText({ how: "first" })).toBe("nobody: the first app that opens it");
    expect(howText(null)).toBe("—");
  });
});

describe("the review", () => {
  const slack = entry("autostart:slack.desktop", { name: "Slack" });

  it("titles each kind of change", () => {
    expect(modalTitle({ kind: "startup", entry: slack, enable: false })).toBe("Stop Slack starting at login?");
    expect(modalTitle({ kind: "startup", entry: slack, enable: true })).toBe("Start Slack at login?");
    expect(modalTitle({ kind: "default", entry: type("image/png"), appId: "v.desktop", appName: "Viewer" })).toBe(
      "Open image/png with Viewer?",
    );
  });

  it("says a system entry is never edited", () => {
    expect(startupHowText("system")).toContain("never edited");
    expect(startupHowText("user")).toBe("Your file is changed.");
  });

  it("says what opens the type now, by name or by ID, and nothing when nothing does", () => {
    expect(defaultHowText(app("a.desktop", "Alpha"))).toEqual([
      "Your ~/.config/mimeapps.list is changed, as xdg-mime default does.",
      "It opens with Alpha now.",
    ]);
    expect(defaultHowText(app("a.desktop"))[1]).toBe("It opens with a.desktop now.");
    expect(defaultHowText(null)).toHaveLength(1);
  });
});
