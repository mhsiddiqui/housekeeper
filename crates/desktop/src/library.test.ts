import { describe, expect, it } from "vitest";
import {
  countBySource,
  DEFAULT_SORT,
  describeShared,
  formatSize,
  groupsWithShown,
  libraryRows,
  nextSort,
  packageIcon,
  rowCounts,
  withoutSources,
  type LibraryOptions,
} from "./library";
import type { AppGroup, Package } from "./types";

function pkg(source: string, id: string, fields: Partial<Package> = {}): Package {
  return {
    source,
    id,
    name: id,
    title: null,
    version: "1.0",
    summary: null,
    kind: "app",
    reason: "explicit",
    scope: "system",
    size_bytes: null,
    installed_at: null,
    origin: null,
    location: null,
    commands: [],
    launchers: [],
    icon: null,
    app_ids: [],
    protected: null,
    sandboxed: false,
    ...fields,
  };
}

const defaults: LibraryOptions = {
  showComponents: false,
  filter: { kind: "all" },
  query: "",
  sort: DEFAULT_SORT,
  updatable: new Set(),
};
const label = (source: string) => source;
const ids = (packages: Package[]) => packages.map((p) => p.id);

describe("which packages are listed", () => {
  const packages = [
    pkg("dpkg", "firefox"),
    pkg("dpkg", "libssl3", { kind: "library" }),
    pkg("flatpak", "org.gnome.Platform", { kind: "runtime" }),
    pkg("dpkg", "base-files", { kind: "component" }),
    pkg("dpkg", "python3-yaml", { reason: "dependency" }),
    pkg("cargo", "ripgrep", { kind: "unknown", reason: "unknown" }),
  ];

  it("hides libraries, runtimes, components and dependencies by default", () => {
    expect(ids(libraryRows(packages, [], defaults, label))).toEqual(["firefox", "ripgrep"]);
  });

  it("shows everything with Show components", () => {
    expect(libraryRows(packages, [], { ...defaults, showComponents: true }, label)).toHaveLength(packages.length);
  });

  it("lists only the picked source", () => {
    const options: LibraryOptions = { ...defaults, filter: { kind: "source", id: "cargo" } };
    expect(ids(libraryRows(packages, [], options, label))).toEqual(["ripgrep"]);
  });
});

describe("search", () => {
  const packages = [
    pkg("flatpak", "org.mozilla.firefox", { name: "firefox", title: "Firefox Web Browser" }),
    pkg("snap", "code", { summary: "Code editing. Redefined." }),
    pkg("dpkg", "vim"),
  ];
  const search = (query: string) => ids(libraryRows(packages, [], { ...defaults, query }, label));

  it("matches the title case-insensitively", () => {
    expect(search("web BROWSER")).toEqual(["org.mozilla.firefox"]);
  });

  it("matches the summary", () => {
    expect(search("redefined")).toEqual(["code"]);
  });

  it("matches the package ID", () => {
    expect(search("mozilla")).toEqual(["org.mozilla.firefox"]);
  });
});

describe("sorting", () => {
  const sorted = (packages: Package[], sort: LibraryOptions["sort"]) =>
    ids(libraryRows(packages, [], { ...defaults, sort }, label));

  it("puts the largest first and unknown sizes last, and turns around on a second pick", () => {
    const packages = [
      pkg("dpkg", "unknown-size"),
      pkg("dpkg", "small", { size_bytes: 1_000 }),
      pkg("dpkg", "big", { size_bytes: 5_000_000 }),
    ];
    const bySize = nextSort(DEFAULT_SORT, "size");
    expect(sorted(packages, bySize)).toEqual(["big", "small", "unknown-size"]);
    expect(sorted(packages, nextSort(bySize, "size"))).toEqual(["small", "big", "unknown-size"]);
  });

  it("puts the most recently installed first and unknown dates last", () => {
    const packages = [
      pkg("dpkg", "never-dated"),
      pkg("dpkg", "old", { installed_at: 1_600_000_000 }),
      pkg("dpkg", "new", { installed_at: 1_700_000_000 }),
    ];
    expect(sorted(packages, nextSort(DEFAULT_SORT, "installed"))).toEqual(["new", "old", "never-dated"]);
  });

  it("sorts names regardless of case, and Z to A on a second pick", () => {
    const packages = [pkg("dpkg", "zsh"), pkg("dpkg", "Audacity"), pkg("dpkg", "btop")];
    expect(sorted(packages, DEFAULT_SORT)).toEqual(["Audacity", "btop", "zsh"]);
    expect(sorted(packages, nextSort(DEFAULT_SORT, "name"))).toEqual(["zsh", "btop", "Audacity"]);
  });

  it("compares versions by their numbers, unknown versions last", () => {
    const packages = [
      pkg("dpkg", "ten", { version: "1.10.0" }),
      pkg("dpkg", "none", { version: null }),
      pkg("dpkg", "nine", { version: "1.9.2" }),
    ];
    expect(sorted(packages, nextSort(DEFAULT_SORT, "version"))).toEqual(["nine", "ten", "none"]);
  });

  it("groups by scope and source, by name within each", () => {
    const packages = [
      pkg("pipx", "httpie", { scope: "user" }),
      pkg("dpkg", "vim"),
      pkg("dpkg", "curl"),
    ];
    expect(sorted(packages, nextSort(DEFAULT_SORT, "scope"))).toEqual(["curl", "vim", "httpie"]);
    expect(sorted(packages, nextSort(DEFAULT_SORT, "source"))).toEqual(["curl", "vim", "httpie"]);
  });
});

describe("installed more than once", () => {
  const packages = [
    pkg("flatpak", "org.mozilla.firefox", { title: "Firefox" }),
    pkg("snap", "firefox", { title: "Firefox" }),
    pkg("flatpak", "org.freedesktop.Platform", { kind: "runtime" }),
    pkg("dpkg", "libfoo", { kind: "library" }),
  ];
  const groups: AppGroup[] = [
    { name: "Firefox", packages: ["flatpak:org.mozilla.firefox", "snap:firefox"], shared: [] },
    { name: "Platform", packages: ["flatpak:org.freedesktop.Platform", "dpkg:libfoo"], shared: [] },
  ];

  it("counts only groups with an install that is shown", () => {
    expect(groupsWithShown(groups, packages, false).map((g) => g.name)).toEqual(["Firefox"]);
    expect(groupsWithShown(groups, packages, true)).toHaveLength(2);
  });

  it("lists every copy in those groups", () => {
    const mixed: AppGroup[] = [{ name: "Foo", packages: ["dpkg:libfoo", "snap:firefox"], shared: [] }];
    const options: LibraryOptions = { ...defaults, filter: { kind: "twice" } };
    expect(ids(libraryRows(packages, mixed, options, label))).toEqual(["firefox", "libfoo"]);
  });
});

describe("what each chip counts for a search", () => {
  const packages = [
    pkg("flatpak", "org.mozilla.firefox", { title: "Firefox" }),
    pkg("snap", "firefox", { title: "Firefox" }),
    pkg("snap", "spotify"),
    pkg("dpkg", "vim"),
  ];
  const groups: AppGroup[] = [
    { name: "Firefox", packages: ["flatpak:org.mozilla.firefox", "snap:firefox"], shared: [] },
  ];

  it("counts everything, each source and the copies installed twice when nothing is searched for", () => {
    const counts = rowCounts(packages, groups, false, "", new Set());
    expect(counts.all).toBe(4);
    expect([...counts.bySource]).toEqual([
      ["flatpak", 1],
      ["snap", 2],
      ["dpkg", 1],
    ]);
    expect(counts.twice).toBe(2);
  });

  it("counts only what matches the search, so a chip says what it would list", () => {
    const counts = rowCounts(packages, groups, false, "firefox", new Set());
    expect(counts.all).toBe(2);
    expect(counts.bySource.get("snap")).toBe(1);
    expect(counts.bySource.get("dpkg")).toBeUndefined();
    expect(counts.twice).toBe(2);
    expect(rowCounts(packages, groups, false, "vim", new Set()).twice).toBe(0);
  });
});

describe("apps with an update", () => {
  const packages = [pkg("dpkg", "firefox"), pkg("dpkg", "vim"), pkg("snap", "firefox"), pkg("dpkg", "libssl3", { kind: "library" })];
  const updatable = new Set(["dpkg:firefox", "dpkg:libssl3"]);

  it("lists only the apps the last check found an update for, and counts them for the search", () => {
    const options = { ...defaults, filter: { kind: "updates" } as const, updatable };
    expect(ids(libraryRows(packages, [], options, label))).toEqual(["firefox"]);
    expect(rowCounts(packages, [], false, "", updatable).updates).toBe(1);
    expect(rowCounts(packages, [], false, "vim", updatable).updates).toBe(0);
    expect(rowCounts(packages, [], true, "", updatable).updates).toBe(2);
  });
});

describe("what installs share", () => {
  it("says a shared name is matched without case, spaces or punctuation, not as the app's own name", () => {
    expect(describeShared([{ kind: "name", value: "borgcollective" }])).toBe(
      "the name “borgcollective” (case, spaces and punctuation ignored)",
    );
    expect(
      describeShared([
        { kind: "app-id", value: "org.gnome.papers" },
        { kind: "command", value: "papers" },
      ]),
    ).toBe("the AppStream ID org.gnome.papers and the command papers");
  });
});

describe("sources hidden in Settings", () => {
  const packages = [
    pkg("flatpak", "org.mozilla.firefox", { title: "Firefox" }),
    pkg("snap", "firefox", { title: "Firefox" }),
    pkg("snap", "spotify"),
    pkg("dpkg", "vim"),
  ];
  const groups: AppGroup[] = [
    { name: "Firefox", packages: ["flatpak:org.mozilla.firefox", "snap:firefox"], shared: [] },
  ];
  const visible = withoutSources(packages, groups, new Set(["snap"]));

  it("drops the source's items from the rows and the counts", () => {
    expect(ids(libraryRows(visible.packages, visible.groups, defaults, label))).toEqual(["org.mozilla.firefox", "vim"]);
    expect([...countBySource(visible.packages)]).toEqual([
      ["flatpak", 1],
      ["dpkg", 1],
    ]);
  });

  it("no longer counts an app as installed twice when its other copy is hidden", () => {
    expect(groupsWithShown(visible.groups, visible.packages, false)).toEqual([]);
    const options: LibraryOptions = { ...defaults, filter: { kind: "twice" } };
    expect(libraryRows(visible.packages, visible.groups, options, label)).toEqual([]);
  });

  it("changes nothing when no source is hidden", () => {
    expect(withoutSources(packages, groups, new Set())).toEqual({ packages, groups });
  });
});

describe("icons", () => {
  it("uses the first shown menu entry's icon when the package has none", () => {
    const launcher = { id: "a.desktop", name: "A", icon: "a-icon", path: "/a.desktop", program: null, hidden: false };
    const hidden = { ...launcher, id: "b.desktop", icon: "b-icon", hidden: true };
    expect(packageIcon(pkg("dpkg", "a", { launchers: [hidden, launcher] }))).toBe("a-icon");
    expect(packageIcon(pkg("dpkg", "a", { icon: "own", launchers: [launcher] }))).toBe("own");
    expect(packageIcon(pkg("dpkg", "a", { launchers: [hidden] }))).toBeNull();
  });
});

describe("sizes", () => {
  it("prints bytes below a kilobyte and one decimal above", () => {
    expect(formatSize(0)).toBe("0 B");
    expect(formatSize(999)).toBe("999 B");
    expect(formatSize(1_000)).toBe("1.0 kB");
    expect(formatSize(999_949)).toBe("999.9 kB");
    expect(formatSize(171_800_000)).toBe("171.8 MB");
    expect(formatSize(1_700_000_000)).toBe("1.7 GB");
  });
});
