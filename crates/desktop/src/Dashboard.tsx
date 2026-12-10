import { useCallback, useEffect, useState, type ReactNode, type SubmitEvent } from "react";
import {
  cachesFound,
  environment as readEnvironment,
  errorMessage,
  history as readHistory,
  leftoversFound,
  orphansFound,
  startup as readStartup,
  storage as readStorage,
} from "./api";
import { CHANGE_DONE_TEXT, OUTCOME_TEXT } from "./changes";
import { sizeText, type SizeTotal } from "./cleanup";
import {
  attentionItems,
  biggestApps,
  environmentFixes,
  freeable,
  loginSummary,
  orphanTotals,
  recentChanges,
  securityUpdates,
  type Slot,
} from "./dashboard";
import "./dashboard.css";
import { formatSize, knownSize, packageKey, relativeTime } from "./library";
import { housekeeperUpdate } from "./updates";
import { SourceDot } from "./parts";
import type { View } from "./Sidebar";
import type {
  CachesView,
  EnvironmentView,
  HistoryEntry,
  LeftoversView,
  OrphansView,
  Package,
  Startup,
  Storage,
  SourceInfo,
  SystemInfo,
  UpdateCheck,
} from "./types";

/** What Home reads besides the scan and the last update check; each is read on its own and may fail on its own. */
export interface HomeData {
  storage: Slot<Storage | null>;
  leftovers: Slot<LeftoversView>;
  caches: Slot<CachesView>;
  orphans: Slot<OrphansView>;
  startup: Slot<Startup>;
  environment: Slot<EnvironmentView>;
  history: Slot<HistoryEntry[]>;
}

const LOADING: HomeData = {
  storage: { state: "loading" },
  leftovers: { state: "loading" },
  caches: { state: "loading" },
  orphans: { state: "loading" },
  startup: { state: "loading" },
  environment: { state: "loading" },
  history: { state: "loading" },
};

/**
 * Reads what Home shows. The stored results and small files (storage, history, startup, environment) are read each
 * time Home is shown, since another view may have changed them; the listings that scan (leftovers, caches, orphans)
 * are read once Home is first shown, and again when `version` changes (a change ended) or on `reload`. Every read only
 * looks at files and stored results; nothing is fetched. All are kept while another view is open.
 */
export function useHomeData(active: boolean, version: number): { data: HomeData; reload: () => void } {
  const [data, setData] = useState<HomeData>(LOADING);
  const [again, setAgain] = useState(0);
  const [started, setStarted] = useState(false);

  const reading = useCallback(
    (reads: { [K in keyof HomeData]?: () => Promise<unknown> }, isCurrent: () => boolean) => {
      for (const [key, load] of Object.entries(reads)) {
        load().then(
          (value) => {
            if (isCurrent()) setData((previous) => ({ ...previous, [key]: { state: "ready", data: value } }));
          },
          (error: unknown) => {
            if (isCurrent())
              setData((previous) => ({ ...previous, [key]: { state: "failed", error: errorMessage(error) } }));
          },
        );
      }
    },
    [],
  );

  useEffect(() => {
    if (active) setStarted(true);
  }, [active]);

  useEffect(() => {
    if (!active) return;
    let current = true;
    reading(
      { storage: () => readStorage(false), history: readHistory, startup: readStartup, environment: readEnvironment },
      () => current,
    );
    return () => {
      current = false;
    };
  }, [active, version, again, reading]);

  useEffect(() => {
    if (!started) return;
    let current = true;
    reading({ leftovers: leftoversFound, caches: cachesFound, orphans: orphansFound }, () => current);
    return () => {
      current = false;
    };
  }, [started, version, again, reading]);

  return { data, reload: () => setAgain((n) => n + 1) };
}

interface Props {
  system: SystemInfo | null;
  /** The packages the visibility rule keeps. */
  shown: Package[];
  sourceOf: (id: string) => SourceInfo;
  /** How many apps are installed more than once. */
  installedTwice: number;
  check: UpdateCheck | null;
  checking: boolean;
  onCheck: () => void;
  activeTasks: number;
  data: HomeData;
  onReload: () => void;
  onView: (view: View) => void;
  /** Opens the Library with this search. */
  onSearch: (query: string) => void;
}

/** The view the app opens on: how things stand, and where to go next, from what Housekeeper already knows. */
export function Dashboard(props: Props) {
  const { system, shown, sourceOf, installedTwice, check, checking, onCheck, activeTasks, data, onView } = props;
  const [query, setQuery] = useState("");
  const now = Math.floor(Date.now() / 1000);
  const size = knownSize(shown);
  const sourceIds = new Set(shown.map((pkg) => pkg.source));
  const security = check ? securityUpdates(check) : 0;
  const own = housekeeperUpdate(check);
  const orphans = data.orphans.state === "ready" ? orphanTotals(data.orphans.data) : null;
  const fixes = data.environment.state === "ready" ? environmentFixes(data.environment.data) : 0;
  const attention = attentionItems({
    security,
    installedTwice,
    orphanPackages: orphans?.packages ?? 0,
    envFixes: fixes,
  });
  const shownKeys = new Set(shown.map(packageKey));

  const search = (event: SubmitEvent) => {
    event.preventDefault();
    props.onSearch(query.trim());
  };

  return (
    <>
      <h1>Home</h1>
      <p className="sub">
        {system ? `${system.name} · ` : ""}
        {shown.length} apps and tools from {sourceIds.size} source{sourceIds.size === 1 ? "" : "s"}, {formatSize(size.bytes)} in their own files
      </p>
      <form className="home-search" onSubmit={search} role="search">
        <input
          type="search"
          className="text"
          placeholder="Search the apps installed on this computer"
          aria-label="Search the apps installed on this computer"
          autoComplete="off"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <button type="submit" className="btn">
          Search
        </button>
        <button type="button" className="btn" onClick={() => onView("install")}>
          Install from file…
        </button>
      </form>
      {activeTasks > 0 && (
        <div className="callout info with-action" role="status">
          <div className="grow">
            <b>{activeTasks === 1 ? "A change is running." : `${activeTasks} changes are running.`}</b>
          </div>
          <button type="button" className="btn small" onClick={() => onView("activity")}>
            Open Activity
          </button>
        </div>
      )}
      <div className="home-grid">
        <Card title="Updates" action="Open Updates" onAction={() => onView("updates")}>
          {check === null ? (
            <>
              <p className="home-big">Not checked yet</p>
              <p className="muted">Checking asks each package manager what it could update. Nothing is installed.</p>
            </>
          ) : (
            <>
              <p className="home-big">
                {check.updates.length === 0
                  ? "Everything is up to date"
                  : `${check.updates.length} update${check.updates.length === 1 ? "" : "s"} available`}
              </p>
              <p className="muted">
                {security > 0 && <>{security} fix a security problem. </>}
                Checked {relativeTime(check.checked_at, now)}.
              </p>
              {own && (
                <p>
                  <b>Housekeeper {own.version} is available.</b>{" "}
                  <button type="button" className="link" onClick={() => onView("updates")}>
                    Update Housekeeper
                  </button>
                </p>
              )}
            </>
          )}
          <button type="button" className={`btn small${check === null ? " primary" : ""}`} onClick={onCheck} disabled={checking}>
            {checking ? "Checking…" : check === null ? "Check now" : "Check again"}
          </button>
        </Card>

        <Card title="Free up space" action="Open Cleanup" onAction={() => onView("cleanup")}>
          <Reading slot={cleanupSlot(data)} what="what can be cleaned">
            {(ready) => (
              <>
                <p className="home-big">{ready.size.known ? sizeText(ready.size) : "Nothing to clean up"}</p>
                <p className="muted">
                  Caches and the cache folders of apps that are gone; they go to the Trash. Your settings and data are
                  never counted.
                </p>
              </>
            )}
          </Reading>
        </Card>

        <Card title="Biggest apps" action="Open Storage" onAction={() => onView("storage")}>
          <Reading slot={data.storage} what="where the disk goes">
            {(storage) =>
              storage === null ? (
                <>
                  <p className="home-big">Not measured yet</p>
                  <p className="muted">Storage measures what each app takes, with its settings, caches and data.</p>
                </>
              ) : (
                <>
                  <ol className="home-list" aria-label="Biggest apps">
                    {biggestApps(storage, shownKeys, 5).map((item) => (
                      <li key={`${item.source}:${item.id}`}>
                        <SourceDot source={sourceOf(item.source)} />
                        <span className="grow">{item.name}</span>
                        <span className="muted">{formatSize(item.total_bytes)}</span>
                      </li>
                    ))}
                  </ol>
                  <p className="muted">Measured {relativeTime(storage.measured_at, now)}.</p>
                </>
              )
            }
          </Reading>
        </Card>

        <Card title="Needs attention">
          {attention.length === 0 ? (
            <p className="home-big">Nothing needs attention</p>
          ) : (
            <ul className="home-list" aria-label="Needs attention">
              {attention.map((item) => (
                <li key={item.id}>
                  <span className="grow">{item.text}</span>
                  <button type="button" className="btn small" onClick={() => onView(item.view)}>
                    Look
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card title="Starts at login" action="Open Startup" onAction={() => onView("startup")}>
          <Reading slot={data.startup} what="what starts at login">
            {(startup) => {
              const summary = loginSummary(startup, 4);
              return (
                <>
                  <p className="home-big">{summary.starting === 0 ? "No app starts when you log in" : `${summary.starting} app${summary.starting === 1 ? " starts" : "s start"} when you log in`}</p>
                  {summary.names.length > 0 && (
                    <p className="muted">
                      {summary.names.join(", ")}
                      {summary.starting > summary.names.length ? ", …" : ""}
                    </p>
                  )}
                </>
              );
            }}
          </Reading>
        </Card>

        <Card title="Recent changes" action="Open Activity" onAction={() => onView("activity")}>
          <Reading slot={data.history} what="the history">
            {(entries) => {
              const recent = recentChanges(entries, 5);
              return recent.length === 0 ? (
                <p className="muted">Nothing changed through Housekeeper yet.</p>
              ) : (
                <ul className="home-list" aria-label="Recent changes">
                  {recent.map((entry) => (
                    <li key={`${entry.at}-${entry.item}`}>
                      <span className="grow">
                        {CHANGE_DONE_TEXT[entry.change]} · {entry.title}
                        {entry.outcome !== "done" && <span className="pill warn">{OUTCOME_TEXT[entry.outcome]}</span>}
                      </span>
                      <span className="muted">{relativeTime(entry.at, now)}</span>
                    </li>
                  ))}
                </ul>
              );
            }}
          </Reading>
        </Card>
      </div>
      <p className="note muted">
        Home shows what Housekeeper has already read on this computer; nothing is fetched to fill it.{" "}
        <button type="button" className="link" onClick={props.onReload}>
          Read again
        </button>
      </p>
    </>
  );
}

/** The total a Cleanup would free, once both listings are read; a slot of its own for the card. */
function cleanupSlot(data: HomeData): Slot<{ size: SizeTotal }> {
  const { leftovers, caches } = data;
  if (leftovers.state === "failed") return { state: "failed", error: leftovers.error };
  if (caches.state === "failed") return { state: "failed", error: caches.error };
  if (leftovers.state === "ready" && caches.state === "ready") {
    return { state: "ready", data: { size: freeable(leftovers.data, caches.data) } };
  }
  return { state: "loading" };
}

function Card(props: { title: string; action?: string; onAction?: () => void; children: ReactNode }) {
  return (
    <section className="card home-card" aria-label={props.title}>
      <div className="home-card-head">
        <h2>{props.title}</h2>
        {props.action && (
          <button type="button" className="link" onClick={props.onAction}>
            {props.action} →
          </button>
        )}
      </div>
      {props.children}
    </section>
  );
}

/** A card's content while it is read, when it could not be, and once it can be shown. */
function Reading<T>(props: { slot: Slot<T>; what: string; children: (data: T) => ReactNode }) {
  const { slot } = props;
  if (slot.state === "loading") return <p className="muted">Looking at {props.what}…</p>;
  if (slot.state === "failed") return <p className="muted">{props.what} could not be read: {slot.error}</p>;
  return <>{props.children(slot.data)}</>;
}
