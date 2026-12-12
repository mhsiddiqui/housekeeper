import { describe, expect, it } from "vitest";
import { attentionItems, biggestApps, freeable, loginSummary, orphanTotals, recentChanges, securityUpdates, slotOf } from "./dashboard";
import type {
  Cache,
  CachesView,
  HistoryEntry,
  Leftover,
  LeftoversView,
  OrphansView,
  RemovedItem,
  Startup,
  StartupEntry,
  Storage,
  StorageItem,
  UpdateCheck,
} from "./types";

function folder(fields: Partial<Leftover> = {}): Leftover {
  return { path: "/home/u/.cache/x", kind: "cache", size_bytes: 1000, size_complete: true, unseen_copies: false, ...fields };
}

function cache(fields: Partial<Cache> = {}): Cache {
  return { id: "npm", kind: "package-manager", label: "npm", folders: [folder()], clean: { how: "trash" }, selected: true, ...fields };
}

const caches = (entries: Cache[]) => ({ review: 1, caches: { entries }, root_helper: null }) as CachesView;
const leftovers = (folders: Leftover[]) =>
  ({ review: 1, removed: { items: [{ key: "dpkg:gone", folders } as RemovedItem] } }) as LeftoversView;

describe("what Cleanup would free", () => {
  it("counts the caches it selects and a gone app's cache folders nothing else uses, never user data or unselected caches", () => {
    const total = freeable(
      leftovers([
        folder({ size_bytes: 100 }),
        folder({ kind: "config", size_bytes: 5000 }),
        folder({ size_bytes: 7000, also_used_by: ["dpkg:other"] }),
      ]),
      caches([cache({ folders: [folder({ size_bytes: 20 })] }), cache({ selected: false, folders: [folder({ size_bytes: 9000 })] })]),
    );
    expect(total).toEqual({ bytes: 120, complete: true, known: true });
  });

  it("says nothing was measured when there is nothing, and a lower bound when a folder was only part measured", () => {
    expect(freeable(leftovers([]), caches([])).known).toBe(false);
    const partial = freeable(leftovers([]), caches([cache({ folders: [folder({ size_complete: false })] })]));
    expect(partial).toMatchObject({ known: true, complete: false });
  });
});

describe("orphans", () => {
  it("adds the packages of every source and their sizes", () => {
    const view = {
      orphans: {
        sets: [
          { packages: [{ size_bytes: 10 }, { size_bytes: null }] },
          { packages: [{ size_bytes: 5 }] },
        ],
      },
    } as unknown as OrphansView;
    expect(orphanTotals(view)).toEqual({ packages: 3, size: { bytes: 15, complete: false, known: true } });
  });
});

describe("the biggest apps", () => {
  const item = (source: string, id: string, total_bytes: number) => ({ source, id, name: id, total_bytes }) as StorageItem;
  const storage = { items: [item("dpkg", "libc", 900), item("dpkg", "code", 500), item("snap", "firefox", 800), item("dpkg", "empty", 0)] } as Storage;

  it("lists the largest first among the shown apps, leaving out libraries and what takes nothing", () => {
    const shown = new Set(["dpkg:code", "snap:firefox", "dpkg:empty"]);
    expect(biggestApps(storage, shown, 5).map((i) => i.id)).toEqual(["firefox", "code"]);
    expect(biggestApps(storage, shown, 1).map((i) => i.id)).toEqual(["firefox"]);
  });
});

describe("what needs attention", () => {
  it("lists only what there is, security first, with the right plurals", () => {
    expect(attentionItems({ security: 0, installedTwice: 0, orphanPackages: 0, envFixes: 0 })).toEqual([]);
    const items = attentionItems({ security: 1, installedTwice: 2, orphanPackages: 1, envFixes: 3 });
    expect(items.map((i) => i.id)).toEqual(["security", "twice", "orphans", "env"]);
    expect(items.map((i) => i.text)).toEqual([
      "1 update fixes a security problem",
      "2 apps are installed more than once",
      "1 package nothing needs any more",
      "3 fixes suggested for your shell environment",
    ]);
  });

  it("counts the updates that fix a security problem", () => {
    const check = { updates: [{ security: true }, {}, { security: false }, { security: true }] } as unknown as UpdateCheck;
    expect(securityUpdates(check)).toBe(2);
  });
});

describe("what starts at login", () => {
  const entry = (name: string, from: "user" | "system", enabled = true, kind = "autostart") =>
    ({ name, from, enabled, kind }) as StartupEntry;

  it("counts the desktop entries that start and names yours before the system's, leaving out what is off and units", () => {
    const startup = {
      entries: [
        entry("Update notifier", "system"),
        entry("Slack", "user"),
        entry("Old", "user", false),
        entry("pipewire", "user", true, "user-unit"),
        entry("Tracker", "system"),
      ],
    } as Startup;
    expect(loginSummary(startup, 2)).toEqual({ starting: 3, names: ["Slack", "Update notifier"] });
  });
});

describe("recent changes", () => {
  it("lists the newest first, at most as many as asked", () => {
    const entry = (at: number, title: string) => ({ at, title, change: "remove", item: `dpkg:${title}`, steps: [], outcome: "done" }) as HistoryEntry;
    expect(recentChanges([entry(1, "a"), entry(3, "c"), entry(2, "b")], 2).map((e) => e.title)).toEqual(["c", "b"]);
  });
});

describe("what a kept result is for Home", () => {
  it("is ready with its data, even an older one while it is read again, failed when only an error is known, else loading", () => {
    expect(slotOf({ data: 5, error: null })).toEqual({ state: "ready", data: 5 });
    expect(slotOf({ data: 5, error: "later read failed" })).toEqual({ state: "ready", data: 5 });
    expect(slotOf({ data: null, error: "boom" })).toEqual({ state: "failed", error: "boom" });
    expect(slotOf({ data: null, error: null })).toEqual({ state: "loading" });
  });
});
