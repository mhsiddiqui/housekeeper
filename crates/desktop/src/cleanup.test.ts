import { describe, expect, it } from "vitest";
import {
  allTicks,
  cacheHow,
  cacheKeeps,
  cacheSize,
  cachesButton,
  cachesTotals,
  cacheUnnamedNote,
  cleanupTitle,
  folderNotes,
  foldersSize,
  initialCacheTicks,
  initialFolderTicks,
  leftoversButton,
  orphanBlocked,
  orphanHeadline,
  orphanNeedsHelper,
  orphanSize,
  orphansButton,
  sizeText,
  tickedIndexes,
  toggled,
} from "./cleanup";
import type { Cache, Leftover, OrphanSet, RemovedItem } from "./types";

function folder(fields: Partial<Leftover> = {}): Leftover {
  return { path: "/home/u/.cache/x", kind: "cache", size_bytes: 1000, size_complete: true, unseen_copies: false, ...fields };
}

function cache(fields: Partial<Cache> = {}): Cache {
  return { id: "npm", kind: "package-manager", label: "npm", folders: [folder()], clean: { how: "trash" }, selected: true, ...fields };
}

function orphans(fields: Partial<OrphanSet> = {}): OrphanSet {
  return {
    source: "apt",
    label: "APT",
    by: "`apt-get autoremove`",
    packages: [
      { key: "apt:a", name: "a", version: "1", size_bytes: 2000 },
      { key: "apt:b", name: "b", version: null, size_bytes: 3000 },
    ],
    plan: { tier: "package-manager", steps: [] },
    ...fields,
  } as OrphanSet;
}

describe("initial ticks", () => {
  it("ticks only caches nothing else may use", () => {
    const item: RemovedItem = {
      key: "apt:foo",
      source: "apt",
      name: "foo",
      title: null,
      last_seen: 0,
      folders: [
        folder({ kind: "config" }),
        folder({ kind: "cache" }),
        folder({ kind: "cache", also_used_by: ["apt:bar"] }),
        folder({ kind: "cache", unseen_copies: true }),
      ],
    };
    expect([...initialFolderTicks(item)]).toEqual([1]);
  });

  it("ticks the caches the listing selects", () => {
    const entries = [cache({ selected: true }), cache({ selected: false }), cache({ selected: true })];
    expect(tickedIndexes(initialCacheTicks(entries))).toEqual([0, 2]);
    expect(tickedIndexes(allTicks(3))).toEqual([0, 1, 2]);
  });

  it("flips one index without changing the original", () => {
    const first = new Set([1]);
    expect(tickedIndexes(toggled(first, 0))).toEqual([0, 1]);
    expect(tickedIndexes(toggled(first, 1))).toEqual([]);
    expect(tickedIndexes(first)).toEqual([1]);
  });
});

describe("sizes", () => {
  it("is a lower bound when any folder was only partly measured or not measured", () => {
    const complete = foldersSize([folder({ size_bytes: 1000 }), folder({ size_bytes: 500 })]);
    expect(complete).toEqual({ bytes: 1500, complete: true, known: true });
    expect(sizeText(complete)).not.toMatch(/at least/);
    expect(sizeText(foldersSize([folder(), folder({ size_complete: false })]))).toMatch(/^at least /);
    expect(sizeText(foldersSize([folder(), folder({ size_bytes: null })]))).toMatch(/^at least /);
  });

  it("says when nothing has a size", () => {
    expect(sizeText(foldersSize([folder({ size_bytes: null })]))).toBe("size not known");
  });

  it("sums the known sizes of orphans and marks a missing one", () => {
    expect(orphanSize(orphans({ packages: [{ key: "a", name: "a", version: null, size_bytes: 2000 }] }))).toEqual({
      bytes: 2000,
      complete: true,
      known: true,
    });
    expect(orphanSize(orphans())).toEqual({ bytes: 5000, complete: true, known: true });
    const partial = orphans({
      packages: [
        { key: "a", name: "a", version: null, size_bytes: 2000 },
        { key: "b", name: "b", version: null, size_bytes: null },
      ],
    });
    expect(orphanSize(partial)).toEqual({ bytes: 2000, complete: false, known: true });
  });
});

describe("caches", () => {
  it("says how each is cleaned", () => {
    expect(cacheHow(cache())).toBe("goes to the Trash");
    const tool = cache({ clean: { how: "tool", tool: "apt", argv: ["apt-get", "clean"] }, keeps: "what is installed" });
    expect(cacheHow(tool)).toBe("emptied with `apt-get clean` as root, by Housekeeper's helper (asks for your password)");
    expect(cacheKeeps(tool)).toBe("it keeps what is installed");
    expect(cacheKeeps(cache())).toBeNull();
  });

  it("explains an unnamed folder, and how old it is when known", () => {
    expect(cacheUnnamedNote(cache(), 100)).toBeNull();
    const unnamed = cache({ kind: "unnamed", last_written: 0 });
    expect(cacheUnnamedNote(unnamed, 86400 * 3)).toMatch(/^No installed app is named after it; last written /);
    expect(cacheUnnamedNote(cache({ kind: "unnamed" }), 100)).toBe(
      "No installed app is named after it; when it was last written is not known",
    );
  });

  it("totals all caches and the ticked ones", () => {
    const entries = [
      cache({ folders: [folder({ size_bytes: 1000 }), folder({ size_bytes: 500 })] }),
      cache({ folders: [folder({ size_bytes: 200, size_complete: false })] }),
      cache({ folders: [folder({ size_bytes: 300 })] }),
    ];
    const totals = cachesTotals(entries, new Set([0, 2]));
    expect(totals.all).toEqual({ bytes: 2000, complete: false, known: true });
    expect(totals.chosen).toEqual({ bytes: 1800, complete: true, known: true });
    expect(totals.count).toBe(2);
    expect(cacheSize(entries[1]).complete).toBe(false);
  });
});

describe("notes and labels", () => {
  it("warns about shared folders and keeps user data unless ticked", () => {
    expect(folderNotes(folder())).toEqual([]);
    expect(folderNotes(folder({ also_used_by: ["apt:a", "apt:b"] }))).toEqual(["apt:a, apt:b may still use it"]);
    expect(folderNotes(folder({ unseen_copies: true }))).toEqual(["copies Housekeeper does not read may still use it"]);
    for (const kind of ["config", "data", "state"] as const) {
      expect(folderNotes(folder({ kind }))).toContain("yours: kept unless you tick it");
    }
  });

  it("pluralises the buttons", () => {
    expect(leftoversButton(1)).toBe("Move 1 folder to the Trash…");
    expect(leftoversButton(3)).toBe("Move 3 folders to the Trash…");
    expect(cachesButton(1)).toBe("Clean 1 cache…");
    expect(cachesButton(2)).toBe("Clean 2 caches…");
    expect(orphansButton(1)).toBe("Remove 1 package…");
    expect(orphansButton(4)).toBe("Remove 4 packages…");
    expect(orphanHeadline(orphans())).toBe("2 packages nothing needs any more");
  });

  it("titles each review", () => {
    const item: RemovedItem = { key: "apt:foo", source: "apt", name: "foo", title: "Foo App", last_seen: 0, folders: [folder()] };
    expect(cleanupTitle({ kind: "leftovers", review: 1, item, itemIndex: 0, folders: [0] })).toBe(
      "Move the leftovers of Foo App to the Trash?",
    );
    expect(cleanupTitle({ kind: "caches", review: 1, indexes: [0], entries: [cache()], rootHelper: null })).toBe("Clean 1 cache?");
    expect(cleanupTitle({ kind: "orphans", review: 1, set: orphans(), rootHelper: null })).toBe("Remove the orphans of APT?");
  });

  it("knows when an orphan set is blocked or needs the helper", () => {
    expect(orphanBlocked(orphans())).toBe(false);
    expect(orphanBlocked(orphans({ plan: { tier: "package-manager", steps: [], blockers: ["held"] } }))).toBe(true);
    expect(orphanNeedsHelper(orphans())).toBe(false);
  });
});
