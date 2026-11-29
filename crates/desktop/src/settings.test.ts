import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS, readSettings, resolveTheme, writeSetting, type SettingsStore } from "./settings";

function memoryStore(entries: Record<string, string> = {}): SettingsStore & { entries: Record<string, string> } {
  return {
    entries,
    getItem: (key) => entries[key] ?? null,
    setItem: (key, value) => {
      entries[key] = value;
    },
  };
}

describe("reading settings", () => {
  it("starts from the defaults when nothing is stored", () => {
    expect(readSettings(memoryStore())).toEqual(DEFAULT_SETTINGS);
    expect(readSettings(null)).toEqual(DEFAULT_SETTINGS);
  });

  it("falls back to the defaults for corrupt values", () => {
    const store = memoryStore({
      "housekeeper.theme": "purple",
      "housekeeper.hiddenSources": "{not json",
      "housekeeper.showComponents": "yes",
      "housekeeper.setupDone": "1",
    });
    expect(readSettings(store)).toEqual(DEFAULT_SETTINGS);
  });

  it("keeps only source IDs from a stored list", () => {
    const store = memoryStore({ "housekeeper.hiddenSources": '["snap", 3, null, "", "snap", "npm"]' });
    expect(readSettings(store).hiddenSources).toEqual(["snap", "npm"]);
    expect(readSettings(memoryStore({ "housekeeper.hiddenSources": '{"snap": true}' })).hiddenSources).toEqual([]);
  });

  it("uses the defaults when storage refuses to be read", () => {
    const refusing: SettingsStore = {
      getItem: () => {
        throw new Error("SecurityError");
      },
      setItem: () => {},
    };
    expect(readSettings(refusing)).toEqual(DEFAULT_SETTINGS);
  });

  it("reads back what was written", () => {
    const store = memoryStore();
    writeSetting(store, "theme", "light");
    writeSetting(store, "hiddenSources", ["snap"]);
    writeSetting(store, "showComponents", true);
    writeSetting(store, "setupDone", true);
    expect(readSettings(store)).toEqual({ theme: "light", hiddenSources: ["snap"], showComponents: true, setupDone: true });
  });

  it("does not fail when storage refuses a write", () => {
    const full: SettingsStore = {
      getItem: () => null,
      setItem: () => {
        throw new Error("QuotaExceededError");
      },
    };
    expect(() => writeSetting(full, "setupDone", true)).not.toThrow();
  });
});

describe("theme", () => {
  it("follows the desktop's preference only when set to follow the system", () => {
    expect(resolveTheme("system", true)).toBe("light");
    expect(resolveTheme("system", false)).toBe("dark");
    expect(resolveTheme("dark", true)).toBe("dark");
    expect(resolveTheme("light", false)).toBe("light");
  });
});
