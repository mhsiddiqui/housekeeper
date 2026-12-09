import type { ReactNode, RefObject } from "react";
import {
  countBySource,
  displayName,
  formatDate,
  formatSize,
  isCommandLineOnly,
  knownSize,
  nextSort,
  packageIcon,
  packageKey,
  relativeTime,
  type Sort,
  type SortColumn,
  type RowCounts,
  type SourceFilter,
} from "./library";
import { SourceBadge, SourceDot, Tile } from "./parts";
import type { AppGroup, Package, Scan, SourceInfo, SourceReport, Update } from "./types";
import { versionText } from "./updates";

/** The stored scan shown while the fresh one runs. */
export interface Stale {
  savedAt: number;
  changed: string[];
}

interface Props {
  scan: Scan;
  stale: Stale | null;
  scanning: boolean;
  error: string | null;
  onRetry: () => void;
  shown: Package[];
  rows: Package[];
  /** The groups with a shown install. */
  groupsShown: AppGroup[];
  groupOf: Map<string, AppGroup>;
  sources: SourceInfo[];
  sourceOf: (id: string) => SourceInfo;
  filter: SourceFilter;
  onFilter: (filter: SourceFilter) => void;
  showComponents: boolean;
  onShowComponents: (show: boolean) => void;
  sort: Sort;
  onSort: (sort: Sort) => void;
  query: string;
  cursor: number;
  onCursor: (index: number) => void;
  selected: string | null;
  onOpen: (key: string) => void;
  rowRefs: RefObject<(HTMLButtonElement | null)[]>;
  /** Sources hidden in Settings: their problems are not listed here either. */
  hidden: ReadonlySet<string>;
  /** What each chip lists for the search. */
  counts: RowCounts;
  /** The updates the last check found, by the item (`source:id`) each is for. */
  updateOf: ReadonlyMap<string, Update>;
  /** Empties the search. */
  onClearQuery: () => void;
}

export function Library(props: Props) {
  const { scan, shown, rows, sources, filter, onFilter, counts: matching } = props;
  const counts = countBySource(shown);
  const size = knownSize(shown);
  const query = props.query.trim();
  const copies = props.groupsShown.reduce((total, group) => total + group.packages.length, 0);

  return (
    <>
      <Header />
      {props.stale && <StaleNote stale={props.stale} scanning={props.scanning} sourceOf={props.sourceOf} />}
      {props.error && <ScanError error={props.error} scanning={props.scanning} onRetry={props.onRetry} />}
      {scan.system.image_based && (
        <div className="callout info">
          <b>Image-based system.</b> The OS is read-only: apps are installed as Flatpaks, and system packages are layered
          with rpm-ostree, which applies after a restart.
        </div>
      )}
      <Problems scan={scan} hidden={props.hidden} />
      <div className="stats">
        <div className="stat">
          <b>{shown.length}</b>
          <span>apps &amp; tools from {counts.size} sources</span>
        </div>
        <div className="stat">
          <b>{formatSize(size.bytes)}</b>
          <span>
            in their own files (sizes known for {size.known} of {shown.length}); Storage adds settings, caches and the libraries they need
          </span>
        </div>
        <button type="button" className="stat clickable" onClick={() => onFilter({ kind: "twice" })}>
          <b>{props.groupsShown.length}</b>
          <span>
            apps installed more than once, {copies} copies →
          </span>
        </button>
      </div>
      <div className="toolbar">
        <div className="chips" role="group" aria-label="Filter by source">
          <Chip active={filter.kind === "all"} onClick={() => onFilter({ kind: "all" })} count={matching.all}>
            All
          </Chip>
          {sources
            .filter((source) => counts.has(source.id))
            .map((source) => (
              <Chip
                key={source.id}
                active={filter.kind === "source" && filter.id === source.id}
                onClick={() => onFilter({ kind: "source", id: source.id })}
                count={matching.bySource.get(source.id) ?? 0}
              >
                <SourceDot source={source} />
                {source.label}
              </Chip>
            ))}
          {props.updateOf.size > 0 && (
            <Chip active={filter.kind === "updates"} onClick={() => onFilter({ kind: "updates" })} count={matching.updates}>
              Updates available
            </Chip>
          )}
          {props.groupsShown.length > 0 && (
            <Chip active={filter.kind === "twice"} onClick={() => onFilter({ kind: "twice" })} count={matching.twice}>
              Installed twice
            </Chip>
          )}
        </div>
        <div className="grow results" role="status">
          {query !== "" && (
            <>
              {rows.length === 0 ? "No match" : rows.length === 1 ? "1 match" : `${rows.length} matches`} for “{query}”{" "}
              <button type="button" className="link" onClick={props.onClearQuery}>
                Clear search
              </button>
            </>
          )}
        </div>
        <label className="toggle">
          <input
            type="checkbox"
            role="switch"
            className="switch"
            checked={props.showComponents}
            onChange={(event) => props.onShowComponents(event.target.checked)}
          />
          Show components
        </label>
      </div>
      <div className="table" role="group" aria-label="Installed apps">
        <div className="tr th lib-row" role="group" aria-label="Sort by">
          {COLUMNS.map(({ column, label, wide }) => {
            const active = props.sort.column === column;
            return (
              <button
                type="button"
                key={column}
                className={`th-sort${active ? " active" : ""}${wide ? " col-wide" : ""}`}
                aria-pressed={active}
                aria-label={active ? `${label}, sorted ${props.sort.direction}` : `Sort by ${label}`}
                onClick={() => props.onSort(nextSort(props.sort, column))}
              >
                {label}
                <span className="sort-arrow" aria-hidden="true">
                  {active ? (props.sort.direction === "ascending" ? "▲" : "▼") : ""}
                </span>
              </button>
            );
          })}
        </div>
        {rows.length === 0 ? (
          <div className="empty">{query ? `No apps match “${query}”.` : "Nothing here."}</div>
        ) : (
          rows.map((pkg, index) => (
            <Row
              key={packageKey(pkg)}
              pkg={pkg}
              source={props.sourceOf(pkg.source)}
              twice={props.groupOf.has(packageKey(pkg))}
              update={props.updateOf.get(packageKey(pkg))}
              cursor={index === props.cursor}
              selected={props.selected === packageKey(pkg)}
              onFocus={() => props.onCursor(index)}
              onOpen={() => props.onOpen(packageKey(pkg))}
              buttonRef={(element) => {
                props.rowRefs.current[index] = element;
              }}
            />
          ))
        )}
      </div>
    </>
  );
}

/** The table's columns, in order, each sorting by what it shows; `wide` ones are dropped from a narrow window. */
const COLUMNS: { column: SortColumn; label: string; wide?: boolean }[] = [
  { column: "name", label: "Name" },
  { column: "source", label: "Source" },
  { column: "version", label: "Version" },
  { column: "size", label: "Size" },
  { column: "scope", label: "Scope", wide: true },
  { column: "installed", label: "Installed", wide: true },
];

function Header() {
  return (
    <>
      <h1>Installed</h1>
      <p className="sub">Every app on this computer, however it was installed.</p>
    </>
  );
}

function StaleNote({ stale, scanning, sourceOf }: { stale: Stale; scanning: boolean; sourceOf: (id: string) => SourceInfo }) {
  return (
    <div className="callout info">
      Showing the scan from {relativeTime(stale.savedAt, Date.now() / 1000)}.{scanning && " Refreshing…"}
      {stale.changed.length > 0 && (
        <> Changed since then: {stale.changed.map((id) => sourceOf(id).label).join(", ")}.</>
      )}
    </div>
  );
}

function ScanError({ error, scanning, onRetry }: { error: string; scanning: boolean; onRetry: () => void }) {
  return (
    <div className="callout err with-action" role="alert">
      <span className="grow">
        <b>The scan failed.</b> {error}
      </span>
      <button type="button" className="btn small" onClick={onRetry} disabled={scanning}>
        Try again
      </button>
    </div>
  );
}

/** Sources that failed, their warnings, and the scan's own warnings; sources hidden in Settings say nothing. */
function Problems({ scan, hidden }: { scan: Scan; hidden: ReadonlySet<string> }) {
  const lines: string[] = [];
  for (const source of scan.sources) {
    if (hidden.has(source.id)) continue;
    if (source.status.state === "failed") lines.push(`${source.label}: ${source.status.error}`);
    if (source.status.state === "ok")
      for (const warning of source.status.warnings ?? []) lines.push(`${source.label}: ${warning}`);
  }
  lines.push(...(scan.warnings ?? []));
  if (lines.length === 0) return null;
  return (
    <div className="callout warn">
      <b>Some of the list may be missing or incomplete.</b>
      <ul>
        {lines.map((line, index) => (
          <li key={index}>{line}</li>
        ))}
      </ul>
    </div>
  );
}

function Chip(props: { active: boolean; onClick: () => void; count: number; children: ReactNode }) {
  return (
    <button type="button" className={`chip${props.active ? " active" : ""}`} aria-pressed={props.active} onClick={props.onClick}>
      {props.children} <span className="dim">{props.count}</span>
    </button>
  );
}

interface RowProps {
  pkg: Package;
  source: SourceInfo;
  twice: boolean;
  /** The update the last check found for it. */
  update: Update | undefined;
  cursor: boolean;
  selected: boolean;
  onFocus: () => void;
  onOpen: () => void;
  buttonRef: (element: HTMLButtonElement | null) => void;
}

function Row({ pkg, source, twice, update, cursor, selected, onFocus, onOpen, buttonRef }: RowProps) {
  const name = displayName(pkg);
  const kindShown = pkg.kind === "runtime" || pkg.kind === "library" || pkg.kind === "component";
  // Its accessible name is its text, as shown: the app, its pills, ID, source, version, size, scope and date.
  return (
    <button
      type="button"
      ref={buttonRef}
      className={`tr lib-row row${cursor ? " cursor" : ""}${selected ? " selected" : ""}`}
      onFocus={onFocus}
      onClick={onOpen}
    >
      <span className="app-cell">
        <Tile name={name} icon={packageIcon(pkg)} />
        <span className="app-text">
          <span className="app-name">
            <span className="title">{name}</span>
            {isCommandLineOnly(pkg) && <span className="pill">CLI</span>}
            {update && (
              <span className="pill accent" title={versionText(update.installed, update.version)}>
                {update.security ? "security update" : "update available"}
              </span>
            )}
            {twice && <span className="pill warn">installed twice</span>}
            {pkg.protected && (
              <span className="pill info" title={pkg.protected}>
                protected
              </span>
            )}
            {kindShown && <span className="pill">{pkg.kind}</span>}
          </span>
          <span className="app-id">{pkg.id}</span>
        </span>
      </span>
      <span>
        <SourceBadge source={source} />
      </span>
      <span className="ver">{pkg.version ?? "—"}</span>
      <span className="muted">{pkg.size_bytes !== null ? formatSize(pkg.size_bytes) : "—"}</span>
      <span className="muted col-wide">{pkg.scope === "user" ? "User" : "System"}</span>
      <span className="muted col-wide">{pkg.installed_at !== null ? formatDate(pkg.installed_at) : "—"}</span>
    </button>
  );
}

/** Before the first scan finishes: each source as it reports. */
export function FirstScan(props: {
  progress: SourceReport[];
  scanning: boolean;
  error: string | null;
  onRetry: () => void;
}) {
  return (
    <>
      <Header />
      {props.error && <ScanError error={props.error} scanning={props.scanning} onRetry={props.onRetry} />}
      {props.scanning && <p className="muted">Looking at this computer for the first time…</p>}
      {props.progress.length > 0 && (
        <div className="list" role="list" aria-label="Sources scanned">
          {props.progress.map((report) => (
            <div className="li" role="listitem" key={report.id}>
              <SourceDot source={report} />
              <span>{report.label}</span>
              <span className={`res${report.status.state === "failed" ? " failed" : ""}`}>
                {report.status.state === "ok"
                  ? `${report.status.packages} installed`
                  : report.status.state === "unavailable"
                    ? report.status.reason
                    : `failed: ${report.status.error}`}
              </span>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
