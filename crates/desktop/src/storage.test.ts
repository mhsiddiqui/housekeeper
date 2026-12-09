import { describe, expect, it } from "vitest";
import {
  filterItems,
  folderTotals,
  itemTotalText,
  listedBytes,
  percentText,
  sharedText,
  sizeText,
  sourceShares,
  topItems,
  totalBytes,
  unmeasuredText,
} from "./storage";
import type { SourceStorage, StorageFolder, StorageItem } from "./types";

function folder(bytes: number, complete = true, shared_with?: string[]): StorageFolder {
  return { path: "/home/u/.cache/x", kind: "cache", bytes, complete, shared_with };
}

function item(source: string, id: string, name: string, total: number, folders: StorageFolder[] = []): StorageItem {
  return { source, id, name, listed: true, installed_bytes: null, folders, total_bytes: total };
}

describe("sizeText", () => {
  it("never calls an unknown size zero", () => {
    expect(sizeText(null)).toBe("unknown");
    expect(sizeText(0)).toBe("0 B");
  });
  it("says at least when only part was counted", () => {
    expect(sizeText(2_500_000, false)).toBe("at least 2.5 MB");
    expect(sizeText(2_500_000, true)).toBe("2.5 MB");
  });
});

describe("totals", () => {
  it("adds own files and folders", () => {
    expect(totalBytes({ installed_bytes: 700, folders_bytes: 300 })).toBe(1000);
  });
  it("an item's total is a lower bound when one folder is partial", () => {
    const it = item("npm", "a", "a", 3000, [folder(1000), folder(2000, false)]);
    expect(folderTotals(it)).toEqual({ bytes: 3000, complete: false });
    expect(itemTotalText(it)).toBe("at least 3.0 kB");
  });
});

describe("filterItems", () => {
  const items = [item("dpkg", "git", "Git", 3), item("flatpak", "org.gimp.GIMP", "GIMP", 2), item("npm", "left-pad", "left-pad", 1)];
  it("matches the name without regard to case", () => {
    expect(filterItems(items, " GIT ").map((i) => i.id)).toEqual(["git"]);
    expect(filterItems(items, "GIMP").map((i) => i.id)).toEqual(["org.gimp.GIMP"]);
  });
  it("matches source:id", () => {
    expect(filterItems(items, "flatpak:").map((i) => i.id)).toEqual(["org.gimp.GIMP"]);
    expect(filterItems(items, "npm:left").map((i) => i.id)).toEqual(["left-pad"]);
  });
  it("keeps everything, in order, for an empty query", () => {
    expect(filterItems(items, "  ")).toBe(items);
  });
});

describe("topItems", () => {
  const items = Array.from({ length: 60 }, (_, i) => item("dpkg", `p${i}`, `p${i}`, 100 - i));
  it("lists the biggest 50 until asked for all", () => {
    expect(topItems(items, false)).toHaveLength(50);
    expect(topItems(items, false)[0].id).toBe("p0");
    expect(topItems(items, true)).toHaveLength(60);
  });
  it("does not cut a short list", () => {
    expect(topItems(items.slice(0, 3), false)).toHaveLength(3);
  });
});

describe("sourceShares", () => {
  const sources: SourceStorage[] = [
    { id: "npm", label: "npm", items: 1, installed_bytes: null, folders_bytes: 100 },
    { id: "dpkg", label: "APT", items: 2, installed_bytes: 600, folders_bytes: 100 },
    { id: "snap", label: "Snap", items: 1, installed_bytes: null, folders_bytes: 0 },
  ];
  it("orders by size and adds up to 100, an unknown size counting nothing", () => {
    const shares = sourceShares(sources);
    expect(shares.map((s) => s.source.id)).toEqual(["dpkg", "npm", "snap"]);
    expect(shares[0].percent).toBeCloseTo(87.5);
    expect(shares.reduce((t, s) => t + s.percent, 0)).toBeCloseTo(100);
  });
  it("is all zero when nothing is counted", () => {
    expect(sourceShares([sources[2]])[0].percent).toBe(0);
  });
  it("reads small shares as under one percent", () => {
    expect(percentText(0.2)).toBe("<1%");
    expect(percentText(87.5)).toBe("88%");
    expect(percentText(0)).toBe("0%");
  });
});

describe("unmeasuredText", () => {
  it("is empty when every item is in the totals", () => {
    expect(unmeasuredText(0)).toBe("");
  });
  it("counts the items left out", () => {
    expect(unmeasuredText(1)).toBe(
      "1 item no source reports a size for and that have no folder of their own are left out.",
    );
    expect(unmeasuredText(12)).toMatch(/^12 items no source/);
  });
});

describe("sharedText", () => {
  it("names the others using the folder", () => {
    expect(sharedText(folder(1, true, ["dpkg:a", "dpkg:b"]))).toBe("Shared with dpkg:a, dpkg:b");
    expect(sharedText(folder(1))).toBe("");
    expect(sharedText(folder(1, true, []))).toBe("");
  });
});

describe("the listed apps' share of the own files", () => {
  it("adds up the own files of the listed items only, an unknown size counting nothing", () => {
    const items = [
      { ...item("dpkg", "app", "App", 0), installed_bytes: 900 },
      { ...item("dpkg", "libc6", "libc6", 0), listed: false, installed_bytes: 5_000 },
      { ...item("npm", "tool", "tool", 0), installed_bytes: null },
    ];
    expect(listedBytes({ items })).toBe(900);
  });
});
