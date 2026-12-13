import { describe, expect, it } from "vitest";
import {
  housekeeperUpdate,
  leftOutOfAll,
  OWN_ORIGIN,
  ownVersion,
  repeatedNames,
  reportText,
  stillOffered,
  updateAllKeys,
  updateFilter,
  updatesBySource,
  versionText,
} from "./updates";
import type { CheckReport, OwnCheck, Update, UpdateCheck } from "./types";

const NOW = 1_700_000_000;

function report(id: string, status: CheckReport["status"]): CheckReport {
  return { id, label: id, kind: "system", status, elapsed_ms: 10 };
}

function update(source: string, id: string): Update {
  return { source, id, name: id, installed: "1.0", version: "2.0" };
}

const CHECK: UpdateCheck = {
  schema: 1,
  checked_at: NOW,
  sources: [
    report("dpkg", { state: "ok", updates: 2, data_from: NOW - 2 * 3600 }),
    report("flatpak", { state: "ok", updates: 0 }),
    report("npm", { state: "ok", updates: 1 }),
    report("snap", { state: "failed", error: "snapd is not running" }),
  ],
  updates: [update("dpkg", "curl"), update("dpkg", "vim"), update("npm", "typescript")],
};

describe("update checks", () => {
  it("groups updates by source in the check's order, leaving out sources with none", () => {
    expect(updatesBySource(CHECK).map(({ report, updates }) => [report.id, updates.map((u) => u.id)])).toEqual([
      ["dpkg", ["curl", "vim"]],
      ["npm", ["typescript"]],
    ]);
  });

  it("takes into Update all only the sources whose tool keeps holds", () => {
    const updaters = [
      { source: "dpkg", in_update_all: true, holds: true, takes_update_source: false },
      { source: "npm", in_update_all: false, holds: false, takes_update_source: false },
    ];
    expect(updateAllKeys(CHECK, updaters)).toEqual(["dpkg:curl", "dpkg:vim"]);
  });

  it("drops chosen updates a new check no longer offers", () => {
    expect([...stillOffered(new Set(["dpkg:vim", "dpkg:gone"]), CHECK)]).toEqual(["dpkg:vim"]);
  });

  it("says how old each source's data is, or why it could not check", () => {
    expect(reportText(CHECK.sources[0], NOW)).toBe("2 updates, against data from 2 hours ago");
    expect(reportText(CHECK.sources[2], NOW)).toBe("1 update");
    expect(reportText(CHECK.sources[3], NOW)).toBe("Could not check: snapd is not running");
  });

  it("shows a version change, or only the new version when the installed one is unknown", () => {
    expect(versionText("1.0", "2.0")).toBe("1.0 → 2.0");
    expect(versionText(null, "2.0")).toBe("→ 2.0");
  });

  it("reads a new revision of the same version as the revision, not as the same version twice", () => {
    expect(versionText("0+git.b31ceab", "0+git.b31ceab (revision 184)")).toBe("0+git.b31ceab → revision 184");
    expect(versionText("1.2", "1.2.1 (beta)")).toBe("1.2 → 1.2.1 (beta)");
  });

  it("names the updates whose name more than one has, so their rows can say which install", () => {
    const names = repeatedNames([{ name: "claude-code" }, { name: "pake-cli" }, { name: "claude-code" }]);
    expect([...names]).toEqual(["claude-code"]);
  });

  it("counts the updates Update all leaves out, for the sources updated only when chosen", () => {
    const updaters = [
      { source: "dpkg", in_update_all: true, holds: true, takes_update_source: false },
      { source: "npm", in_update_all: false, holds: false, takes_update_source: false },
    ];
    expect(leftOutOfAll(CHECK, updaters)).toBe(1);
  });
});

describe("searching updates", () => {
  const check = {
    schema: 1,
    checked_at: 0,
    sources: [
      { id: "dpkg", label: "Debian packages", status: { state: "ok", updates: 2 }, elapsed_ms: 1 },
      { id: "snap", label: "Snap", status: { state: "ok", updates: 1 }, elapsed_ms: 1 },
    ],
    updates: [
      { source: "dpkg", id: "libcurl4", name: "libcurl4", installed: "8.5", version: "8.6" },
      { source: "dpkg", id: "firefox", name: "Firefox", installed: "1", version: "2", origin: "Ubuntu security" },
      { source: "snap", id: "firefox", name: "firefox", installed: "1", version: "2" },
    ],
  } as unknown as UpdateCheck;
  const ids = (query: string) => updatesBySource(check, query).map(({ report, updates }) => `${report.id}:${updates.map((u) => u.id)}`);

  it("keeps the updates whose name, ID, origin or source fits every word, without case", () => {
    expect(ids("")).toEqual(["dpkg:libcurl4,firefox", "snap:firefox"]);
    expect(ids("FIREFOX")).toEqual(["dpkg:firefox", "snap:firefox"]);
    expect(ids("firefox security")).toEqual(["dpkg:firefox"]);
    expect(ids("snap")).toEqual(["snap:firefox"]);
    expect(ids("chromium")).toEqual([]);
  });
});

describe("Housekeeper's own update", () => {
  it("is the update offered from its own releases, if the check has one", () => {
    const check = {
      updates: [
        { source: "dpkg", id: "curl", name: "curl", version: "2" },
        { source: "dpkg", id: "housekeeper", name: "housekeeper", version: "0.8.0", origin: OWN_ORIGIN },
      ],
    } as unknown as UpdateCheck;
    expect(housekeeperUpdate(check)?.version).toBe("0.8.0");
    expect(housekeeperUpdate({ updates: [check.updates[0]] } as UpdateCheck)).toBeUndefined();
    expect(housekeeperUpdate(null)).toBeUndefined();
  });
});

describe("the update filter", () => {
  const update = (id: string, security?: boolean) => ({ source: "dpkg", id, name: id, version: "2", security }) as Update;
  const isApp = (u: Update) => u.id !== "libssl3";

  it("leaves out libraries and components unless asked, and keeps only security fixes when asked", () => {
    const updates = [update("firefox", true), update("vim"), update("libssl3", true)];
    const keep = (appsOnly: boolean, securityOnly: boolean) =>
      updates.filter(updateFilter({ appsOnly, securityOnly, isApp })).map((u) => u.id);
    expect(keep(true, false)).toEqual(["firefox", "vim"]);
    expect(keep(false, false)).toEqual(["firefox", "vim", "libssl3"]);
    expect(keep(true, true)).toEqual(["firefox"]);
    expect(keep(false, true)).toEqual(["firefox", "libssl3"]);
  });
});

describe("what the last check says about Housekeeper itself", () => {
  it("is unchecked before any check, available when its own release is newer, and none when it found none", () => {
    expect(ownVersion(null)).toEqual({ kind: "unchecked" });
    const own = { source: "dpkg", id: "housekeeper", name: "housekeeper", version: "0.9.0", origin: OWN_ORIGIN } as Update;
    expect(ownVersion({ ...CHECK, updates: [update("dpkg", "vim"), own] })).toEqual({ kind: "available", update: own });
    expect(ownVersion({ ...CHECK, updates: [update("dpkg", "vim")] })).toEqual({ kind: "none", checkedAt: NOW });
  });
});

describe("what a check of Housekeeper alone says", () => {
  const own = { source: "dpkg", id: "housekeeper", name: "housekeeper", version: "0.9.0", origin: OWN_ORIGIN } as Update;
  const found = (extra: Partial<OwnCheck> = {}): OwnCheck => ({ checked_at: NOW + 100, found: true, installed: "0.8.0", ...extra });

  it("is available with its update, none when the release is not newer, and unknown when this copy is no package or AppImage", () => {
    expect(ownVersion(null, found({ update: own }))).toEqual({ kind: "available", update: own });
    expect(ownVersion(null, found())).toEqual({ kind: "none", checkedAt: NOW + 100 });
    expect(ownVersion(null, found({ found: false, installed: undefined }))).toEqual({ kind: "unknown", checkedAt: NOW + 100 });
  });

  it("is the last full check's word when it failed or the full check is newer", () => {
    const full = { ...CHECK, updates: [own] };
    expect(ownVersion(full, found({ error: "could not reach GitHub" }))).toEqual({ kind: "available", update: own });
    expect(ownVersion(full, found({ checked_at: NOW - 5 }))).toEqual({ kind: "available", update: own });
    expect(ownVersion({ ...CHECK, updates: [] }, found({ update: own }))).toEqual({ kind: "available", update: own });
  });
});
