import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { lastScan, onScanProgress, scan as runFreshScan } from "./api";
import { Drawer } from "./Drawer";
import { FirstScan, Library, type Stale } from "./Library";
import {
  groupByKey,
  groupsWithShown,
  isShown,
  libraryRows,
  packageKey,
  type SortKey,
  type SourceFilter,
} from "./library";
import { Sidebar } from "./Sidebar";
import type { Package, Scan, SourceInfo, SourceReport } from "./types";

/** Tauri rejects with whatever the command returned as its error, usually a string. */
function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return JSON.stringify(error);
}

export default function App() {
  const [scan, setScan] = useState<Scan | null>(null);
  const [stale, setStale] = useState<Stale | null>(null);
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<SourceReport[]>([]);
  const [error, setError] = useState<string | null>(null);

  const [filter, setFilter] = useState<SourceFilter>({ kind: "all" });
  const [showComponents, setShowComponents] = useState(false);
  const [sort, setSort] = useState<SortKey>("name");
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);
  const [openKey, setOpenKey] = useState<string | null>(null);
  const [drawerKey, setDrawerKey] = useState<string | null>(null);

  const searchRef = useRef<HTMLInputElement>(null);
  const rowRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const returnFocus = useRef<HTMLElement | null>(null);

  const rescan = useCallback(async () => {
    setScanning(true);
    setProgress([]);
    let unlisten: UnlistenFn | undefined;
    try {
      unlisten = await onScanProgress((report) => setProgress((reports) => [...reports, report]));
      setScan(await runFreshScan());
      setStale(null);
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      unlisten?.();
      setScanning(false);
    }
  }, []);

  // Show the stored scan at once, then refresh it (D39). The ref keeps StrictMode's second mount from scanning twice.
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void (async () => {
      try {
        const stored = await lastScan();
        if (stored) {
          setScan(stored.scan);
          setStale({ savedAt: stored.saved_at, changed: stored.changed });
        }
      } catch (failure) {
        setError(errorMessage(failure));
      }
      await rescan();
    })();
  }, [rescan]);

  const sources: SourceInfo[] = useMemo(() => scan?.sources ?? [], [scan]);
  const sourceOf = useCallback(
    (id: string): SourceInfo => sources.find((source) => source.id === id) ?? { id, label: id, kind: "manual" },
    [sources],
  );
  const packages = useMemo(() => scan?.packages ?? [], [scan]);
  const groups = useMemo(() => scan?.groups ?? [], [scan]);
  const shown = useMemo(() => packages.filter((pkg) => isShown(pkg, showComponents)), [packages, showComponents]);
  const rows = useMemo(
    () => libraryRows(packages, groups, { showComponents, filter, query, sort }, (id) => sourceOf(id).label),
    [packages, groups, showComponents, filter, query, sort, sourceOf],
  );
  const groupOf = useMemo(() => groupByKey(groups), [groups]);
  const groupsShown = useMemo(
    () => groupsWithShown(groups, packages, showComponents),
    [groups, packages, showComponents],
  );
  const byKey = useMemo(() => new Map(packages.map((pkg) => [packageKey(pkg), pkg])), [packages]);

  const cursorIndex = Math.max(0, Math.min(cursor, rows.length - 1));
  rowRefs.current.length = rows.length;

  const changeFilter = (next: SourceFilter) => {
    setFilter(next);
    setCursor(0);
  };

  const openPackage = useCallback(
    (key: string) => {
      if (openKey === null) returnFocus.current = document.activeElement as HTMLElement | null;
      const index = rows.findIndex((pkg) => packageKey(pkg) === key);
      if (index >= 0) setCursor(index);
      setOpenKey(key);
      setDrawerKey(key);
    },
    [openKey, rows],
  );

  const closeDrawer = useCallback(() => setOpenKey(null), []);

  // Back to where the drawer was opened from, once the window is no longer inert.
  useEffect(() => {
    if (openKey !== null) return;
    const target = returnFocus.current;
    returnFocus.current = null;
    if (target?.isConnected) target.focus();
  }, [openKey]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (openKey !== null) {
          event.preventDefault();
          closeDrawer();
        }
        return;
      }
      if (openKey !== null || event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target as HTMLElement;
      if (target.closest("input, select, textarea")) return;
      const move = (step: number) => {
        event.preventDefault();
        if (rows.length === 0) return;
        const next = Math.max(0, Math.min(rows.length - 1, cursorIndex + step));
        setCursor(next);
        rowRefs.current[next]?.focus();
      };
      if (event.key === "/") {
        event.preventDefault();
        searchRef.current?.focus();
      } else if (event.key === "j" || event.key === "ArrowDown") {
        move(1);
      } else if (event.key === "k" || event.key === "ArrowUp") {
        move(-1);
      } else if (event.key === "Enter" && target.tagName !== "BUTTON" && rows[cursorIndex]) {
        // A focused button opens on its own click.
        event.preventDefault();
        openPackage(packageKey(rows[cursorIndex]));
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [openKey, rows, cursorIndex, closeDrawer, openPackage]);

  const total = scan?.sources.length;
  const scanLabel = !scanning
    ? "⟳ Rescan"
    : total
      ? `Scanning… ${progress.length} of ${total}`
      : `Scanning… ${progress.length} source${progress.length === 1 ? "" : "s"}`;

  const drawerPackage: Package | undefined = drawerKey !== null ? byKey.get(drawerKey) : undefined;

  return (
    <>
      <div className="window" inert={openKey !== null}>
        <Sidebar
          system={scan?.system ?? null}
          shown={shown}
          sources={sources}
          sourceOf={sourceOf}
          filter={filter}
          onFilter={changeFilter}
        />
        <div className="main-col">
          <header className="topbar">
            <div className="global-search">
              <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
                <circle cx="11" cy="11" r="7" />
                <path d="M20 20l-4-4" />
              </svg>
              <input
                ref={searchRef}
                type="search"
                placeholder="Search installed apps"
                aria-label="Search installed apps"
                autoComplete="off"
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  setCursor(0);
                }}
              />
              <span className="kbd" aria-hidden="true">
                /
              </span>
            </div>
            <div className="spacer" />
            <button
              type="button"
              className="btn small"
              onClick={() => void rescan()}
              disabled={scanning}
              title="Scan every source again"
            >
              {scanLabel}
            </button>
          </header>
          <main className="main">
            {scan ? (
              <Library
                scan={scan}
                stale={stale}
                scanning={scanning}
                error={error}
                onRetry={() => void rescan()}
                shown={shown}
                rows={rows}
                groupsShown={groupsShown}
                groupOf={groupOf}
                sources={sources}
                sourceOf={sourceOf}
                filter={filter}
                onFilter={changeFilter}
                showComponents={showComponents}
                onShowComponents={(show) => {
                  setShowComponents(show);
                  setCursor(0);
                }}
                sort={sort}
                onSort={setSort}
                query={query}
                cursor={cursorIndex}
                onCursor={setCursor}
                selected={openKey}
                onOpen={openPackage}
                rowRefs={rowRefs}
              />
            ) : (
              <FirstScan progress={progress} scanning={scanning} error={error} onRetry={() => void rescan()} />
            )}
          </main>
        </div>
      </div>
      <Drawer
        pkg={drawerPackage}
        open={openKey !== null && drawerPackage !== undefined}
        group={drawerKey !== null ? groupOf.get(drawerKey) : undefined}
        packageOf={(key) => byKey.get(key)}
        sourceOf={sourceOf}
        onOpen={openPackage}
        onClose={closeDrawer}
      />
    </>
  );
}
