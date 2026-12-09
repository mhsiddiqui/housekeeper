// What the Library view shows, and how, without React.

import type { AppGroup, InstallReason, Package, PackageKind, Shared, SourceInfo } from "./types";

/** `${source}:${id}`, how groups name a package. */
export function packageKey(pkg: Package): string {
  return `${pkg.source}:${pkg.id}`;
}

/** The title when known, otherwise the name. */
export function displayName(pkg: Package): string {
  return pkg.title ?? pkg.name;
}

/** Installed on purpose and something a person uses directly: what `housekeeper list` shows without `--all`. */
export function isUsersChoice(pkg: Package): boolean {
  return (
    (pkg.reason === "explicit" || pkg.reason === "unknown") &&
    pkg.kind !== "library" &&
    pkg.kind !== "runtime" &&
    pkg.kind !== "component"
  );
}

/** Whether the package is shown at all; `showComponents` shows everything. */
export function isShown(pkg: Package, showComponents: boolean): boolean {
  return showComponents || isUsersChoice(pkg);
}

/** Case-insensitive substring of the name, title, summary or ID; an empty query matches everything. */
export function matchesSearch(pkg: Package, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  return [pkg.name, pkg.title, pkg.summary, pkg.id].some((text) => text != null && text.toLowerCase().includes(needle));
}

/** Has commands but nothing in the app menus. */
export function isCommandLineOnly(pkg: Package): boolean {
  return pkg.commands.length > 0 && !pkg.launchers.some((launcher) => !launcher.hidden);
}

/** The table's columns that sort. */
export type SortColumn = "name" | "source" | "version" | "size" | "scope" | "installed";

export type SortDirection = "ascending" | "descending";

export interface Sort {
  column: SortColumn;
  direction: SortDirection;
}

export const DEFAULT_SORT: Sort = { column: "name", direction: "ascending" };

/** The direction a column sorts in when first picked: largest and newest first, A to Z for the rest. */
export function firstDirection(column: SortColumn): SortDirection {
  return column === "size" || column === "installed" ? "descending" : "ascending";
}

/** The sort after its header is picked: the same column turns around, another starts in its first direction. */
export function nextSort(current: Sort, column: SortColumn): Sort {
  if (current.column !== column) return { column, direction: firstDirection(column) };
  return { column, direction: current.direction === "ascending" ? "descending" : "ascending" };
}

/**
 * Names are compared in the page's own language, named outright: left to the engine's default, a webview started with
 * the C locale (a bare terminal, a service) falls back to code-point order and every capital letter sorts before every
 * small one. A language the engine does not take as a tag (`c`) is English.
 */
function pageCollator(): Intl.Collator {
  const options = { sensitivity: "base", numeric: true } as const;
  try {
    return new Intl.Collator(typeof navigator !== "undefined" ? navigator.language : undefined, options);
  } catch {
    return new Intl.Collator("en", options);
  }
}

const collator = pageCollator();

/**
 * A sorted copy. `labelOf` gives a source's label. Unknown values (no size, version or date) come last in either
 * direction, and ties go by name, then source.
 */
export function sortPackages(packages: Package[], sort: Sort, labelOf: (source: string) => string): Package[] {
  const byName = (a: Package, b: Package) =>
    collator.compare(displayName(a), displayName(b)) || collator.compare(labelOf(a.source), labelOf(b.source));
  const value: (pkg: Package) => string | number | null = {
    name: (pkg: Package) => displayName(pkg),
    source: (pkg: Package) => labelOf(pkg.source),
    version: (pkg: Package) => pkg.version,
    size: (pkg: Package) => pkg.size_bytes,
    scope: (pkg: Package) => (pkg.scope === "user" ? "User" : "System"),
    installed: (pkg: Package) => pkg.installed_at,
  }[sort.column];
  const sign = sort.direction === "ascending" ? 1 : -1;
  const compare = (a: Package, b: Package) => {
    const x = value(a);
    const y = value(b);
    if (x === null || y === null) return x === y ? byName(a, b) : x === null ? 1 : -1;
    const order = typeof x === "number" && typeof y === "number" ? x - y : collator.compare(String(x), String(y));
    return sign * order || byName(a, b);
  };
  return [...packages].sort(compare);
}

/** The source chip or sub-item picked, every source, the apps installed more than once, or those with an update. */
export type SourceFilter = { kind: "all" } | { kind: "source"; id: string } | { kind: "twice" } | { kind: "updates" };

export interface LibraryOptions {
  showComponents: boolean;
  filter: SourceFilter;
  query: string;
  sort: Sort;
  /** The keys of the packages the last update check found an update for. */
  updatable: ReadonlySet<string>;
}

/** The packages a filter lists, before the search and the sort. */
function candidatesOf(
  packages: Package[],
  groups: AppGroup[],
  filter: SourceFilter,
  showComponents: boolean,
  updatable: ReadonlySet<string>,
): Package[] {
  if (filter.kind === "updates") {
    return packages.filter((pkg) => isShown(pkg, showComponents) && updatable.has(packageKey(pkg)));
  }
  if (filter.kind === "twice") {
    const keys = new Set(groupsWithShown(groups, packages, showComponents).flatMap((group) => group.packages));
    return packages.filter((pkg) => keys.has(packageKey(pkg)));
  }
  return packages.filter((pkg) => isShown(pkg, showComponents) && (filter.kind === "all" || pkg.source === filter.id));
}

/**
 * The rows of the table. "Installed more than once" lists every copy in the groups that have a shown install, as
 * `housekeeper list --duplicates` does: the point is to see them all.
 */
export function libraryRows(
  packages: Package[],
  groups: AppGroup[],
  options: LibraryOptions,
  labelOf: (source: string) => string,
): Package[] {
  return sortPackages(
    candidatesOf(packages, groups, options.filter, options.showComponents, options.updatable).filter((pkg) =>
      matchesSearch(pkg, options.query),
    ),
    options.sort,
    labelOf,
  );
}

/** How many rows each chip would list for the search: every source, all of them, the copies installed twice, and the updates. */
export interface RowCounts {
  all: number;
  bySource: Map<string, number>;
  twice: number;
  updates: number;
}

/** The count on each chip for `query`; with no query, what each lists whole. */
export function rowCounts(
  packages: Package[],
  groups: AppGroup[],
  showComponents: boolean,
  query: string,
  updatable: ReadonlySet<string>,
): RowCounts {
  const count = (filter: SourceFilter) =>
    candidatesOf(packages, groups, filter, showComponents, updatable).filter((pkg) => matchesSearch(pkg, query));
  const everyone = count({ kind: "all" });
  const bySource = new Map<string, number>();
  for (const pkg of everyone) bySource.set(pkg.source, (bySource.get(pkg.source) ?? 0) + 1);
  return { all: everyone.length, bySource, twice: count({ kind: "twice" }).length, updates: count({ kind: "updates" }).length };
}

/** The groups with at least one shown install: what "installed more than once" counts. */
export function groupsWithShown(groups: AppGroup[], packages: Package[], showComponents: boolean): AppGroup[] {
  const shown = new Set(packages.filter((pkg) => isShown(pkg, showComponents)).map(packageKey));
  return groups.filter((group) => group.packages.some((key) => shown.has(key)));
}

/** The group a package belongs to, by key. */
export function groupByKey(groups: AppGroup[]): Map<string, AppGroup> {
  const byKey = new Map<string, AppGroup>();
  for (const group of groups) for (const key of group.packages) byKey.set(key, group);
  return byKey;
}

/**
 * The scan without the sources hidden in Settings: their packages go, and so do their copies in groups; a group left
 * with one copy is no longer "installed more than once".
 */
export function withoutSources(
  packages: Package[],
  groups: AppGroup[],
  hidden: ReadonlySet<string>,
): { packages: Package[]; groups: AppGroup[] } {
  if (hidden.size === 0) return { packages, groups };
  const keep = (key: string) => !hidden.has(key.slice(0, key.indexOf(":")));
  return {
    packages: packages.filter((pkg) => !hidden.has(pkg.source)),
    groups: groups
      .map((group) => ({ ...group, packages: group.packages.filter(keep) }))
      .filter((group) => group.packages.length > 1),
  };
}

/** How many packages each source has, in first-seen order. */
export function countBySource(packages: Package[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const pkg of packages) counts.set(pkg.source, (counts.get(pkg.source) ?? 0) + 1);
  return counts;
}

/** The icon to show for a package: its own, otherwise its first menu entry's. */
export function packageIcon(pkg: Package): string | null {
  return pkg.icon ?? pkg.launchers.find((launcher) => !launcher.hidden && launcher.icon)?.icon ?? null;
}

/** The total of the known sizes, and how many packages had one. */
export function knownSize(packages: Package[]): { bytes: number; known: number } {
  let bytes = 0;
  let known = 0;
  for (const pkg of packages) {
    if (pkg.size_bytes === null) continue;
    bytes += pkg.size_bytes;
    known += 1;
  }
  return { bytes, known };
}

/** Known sizes per source, in first-seen order, skipping sources with none. */
export function sizeBySource(packages: Package[]): Map<string, number> {
  const sizes = new Map<string, number>();
  for (const pkg of packages) {
    if (pkg.size_bytes === null) continue;
    sizes.set(pkg.source, (sizes.get(pkg.source) ?? 0) + pkg.size_bytes);
  }
  return sizes;
}

/** Decimal units with one decimal, as the CLI prints them: `999 B`, `171.8 MB`. */
export function formatSize(bytes: number): string {
  const units = ["B", "kB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit + 1 < units.length) {
    value /= 1000;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

/** `3 hours ago`; times in the future (a clock moved back) read as `just now`. */
export function relativeTime(thenSeconds: number, nowSeconds: number): string {
  const seconds = nowSeconds - thenSeconds;
  if (seconds < 60) return "just now";
  const steps: [number, string][] = [
    [60, "minute"],
    [60, "hour"],
    [24, "day"],
    [30, "month"],
    [12, "year"],
  ];
  let value = seconds / 60;
  let unit = steps[0][1];
  for (let i = 1; i < steps.length && value >= steps[i][0]; i++) {
    value /= steps[i][0];
    unit = steps[i][1];
  }
  const whole = Math.floor(value);
  return `${whole} ${unit}${whole === 1 ? "" : "s"} ago`;
}

/** The local date, `YYYY-MM-DD`. */
export function formatDate(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

const SOURCE_COLOURS: Record<string, string> = {
  dpkg: "var(--deb)",
  rpm: "var(--rpm)",
  pacman: "var(--arch)",
  flatpak: "var(--flatpak)",
  snap: "var(--snap)",
  appimage: "var(--appimage)",
  npm: "var(--npm)",
  pipx: "var(--pipx)",
  uv: "var(--pipx)",
  pip: "var(--pipx)",
  cargo: "var(--cargo)",
  homebrew: "var(--homebrew)",
  manual: "var(--manual)",
};

const KIND_COLOURS: Record<SourceInfo["kind"], string> = {
  system: "var(--deb)",
  universal: "var(--flatpak)",
  language: "var(--npm)",
  portable: "var(--appimage)",
  manual: "var(--manual)",
};

/** The source's colour: its own when known, otherwise its kind's. */
export function sourceColour(source: Pick<SourceInfo, "id" | "kind">): string {
  return SOURCE_COLOURS[source.id] ?? KIND_COLOURS[source.kind];
}

/** The letter tile's hue, stable for a name. */
export function tileHue(name: string): number {
  let hue = 7;
  for (const char of name) hue = (hue * 31 + (char.codePointAt(0) ?? 0)) % 360;
  return hue;
}

/** The tile's letter: the first letter or digit, upper-cased. */
export function tileLetter(name: string): string {
  const match = /[\p{L}\p{N}]/u.exec(name);
  return match ? match[0].toUpperCase() : "?";
}

/** Why the package is installed, in the drawer's words. */
export const REASON_LABELS: Record<InstallReason, string> = {
  explicit: "You asked for it",
  dependency: "Needed by another package",
  system: "Part of the system image",
  unknown: "Unknown",
};

export const KIND_LABELS: Record<PackageKind, string> = {
  app: "App",
  runtime: "Runtime other apps need",
  library: "Library or development files",
  component: "Component (no command and no menu entry)",
  unknown: "Unknown",
};

/** `the AppStream ID x, the name y and the command z`, as the CLI says it. */
export function describeShared(shared: Shared[]): string {
  const parts = shared.map((item) => {
    switch (item.kind) {
      case "app-id":
        return `the AppStream ID ${item.value}`;
      case "name":
        // Core keeps a name as its letters and digits, lower-cased, so that two spellings of it meet.
        return `the name “${item.value}” (case, spaces and punctuation ignored)`;
      case "command":
        return `the command ${item.value}`;
    }
  });
  if (parts.length <= 1) return parts.join("");
  return `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`;
}
