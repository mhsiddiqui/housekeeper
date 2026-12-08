import { useEffect, useState, type ReactNode } from "react";
import { cachesFound, errorMessage, leftoversFound, orphansFound } from "./api";
import {
  allTicks,
  cacheHow,
  cacheKeeps,
  cacheSize,
  cachesButton,
  cachesTotals,
  cacheUnnamedNote,
  count,
  folderNotes,
  folderSizeText,
  foldersSize,
  initialCacheTicks,
  initialFolderTicks,
  leftoversButton,
  orphanBlocked,
  orphanHeadline,
  orphansButton,
  orphanSize,
  sizeText,
  tickedIndexes,
  toggled,
} from "./cleanup";
import "./cleanup.css";
import { useTilde } from "./home";
import { relativeTime } from "./library";
import { Busy, CodeSpans, ListCallout } from "./parts";
import type { Cache, CachesView, LeftoversView, OrphanSet, OrphansView, RemovedItem } from "./types";

/** What the user chose to clean in the Cleanup view, for the review before it is queued. */
export type CleanupTarget =
  | { kind: "leftovers"; review: number; item: RemovedItem; itemIndex: number; folders: number[] }
  | { kind: "caches"; review: number; indexes: number[]; entries: Cache[]; rootHelper: string | null }
  | { kind: "orphans"; review: number; set: OrphanSet; rootHelper: string | null };

interface Props {
  /** Changes when a change ends, to list again. */
  version: number;
  /** Opens the review of `target`. */
  onReview: (target: CleanupTarget) => void;
}

interface Load<T> {
  data: T | null;
  loading: boolean;
  error: string | null;
  reload: () => void;
}

/** Loads on mount, when `version` changes and on `reload`; a result that arrives after either is ignored. */
function useLoad<T>(load: () => Promise<T>, version: number): Load<T> {
  const [state, setState] = useState<{ data: T | null; loading: boolean; error: string | null }>({
    data: null,
    loading: true,
    error: null,
  });
  const [again, setAgain] = useState(0);
  useEffect(() => {
    let current = true;
    setState((previous) => ({ ...previous, loading: true, error: null }));
    load().then(
      (data) => {
        if (current) setState({ data, loading: false, error: null });
      },
      (error: unknown) => {
        if (current) setState((previous) => ({ ...previous, loading: false, error: errorMessage(error) }));
      },
    );
    return () => {
      current = false;
    };
    // `load` is one of the api functions, which never change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version, again]);
  return { ...state, reload: () => setAgain((n) => n + 1) };
}

interface SectionProps<T> {
  id: string;
  title: string;
  /** What the section is, said once. */
  intro: ReactNode;
  load: Load<T>;
  what: string;
  children: (data: T) => ReactNode;
}

/** One kind of cleanable thing: its heading, Refresh, and either a wait, an error or its content. */
function Section<T>({ id, title, intro, load, what, children }: SectionProps<T>) {
  const { data, loading, error, reload } = load;
  return (
    <section className="cu-section" aria-labelledby={`${id}-title`}>
      <div className="cu-head">
        <h2 id={`${id}-title`}>{title}</h2>
        <button type="button" className="btn small" onClick={reload} disabled={loading}>
          {loading && data ? "Refreshing…" : "Refresh"}
        </button>
      </div>
      <p className="note muted">{intro}</p>
      {error && (
        <div className="callout err with-action" role="alert">
          <div className="grow">
            <b>{what} could not be listed.</b> {error}
          </div>
          <button type="button" className="btn small" onClick={reload}>
            Try again
          </button>
        </div>
      )}
      {loading && !data && !error && (
        <div className="card">
          <Busy title={`Looking for ${what}…`} />
        </div>
      )}
      {data && !error && children(data)}
    </section>
  );
}

/** What can be cleaned up: leftovers of apps that are gone, caches and orphaned dependencies (D68–D70). */
export function Cleanup({ version, onReview }: Props) {
  const leftovers = useLoad(leftoversFound, version);
  const caches = useLoad(cachesFound, version);
  const orphans = useLoad(orphansFound, version);
  const now = Math.floor(Date.now() / 1000);

  return (
    <>
      <h1>Cleanup</h1>
      <p className="sub">
        What is left behind or no longer needed. Nothing is moved or removed until you have reviewed it.
      </p>

      <Section
        id="cu-leftovers"
        title="Leftovers of apps that are gone"
        intro="Folders an app left behind after it was removed. Only apps a scan saw installed are listed."
        load={leftovers}
        what="the leftovers"
      >
        {(view: LeftoversView) => (
          <>
            <ListCallout tone="warn" title="Worth knowing" items={view.removed.warnings ?? []} />
            {view.removed.items.length === 0 ? (
              <div className="list">
                <div className="empty">
                  No app that is no longer installed has left a folder behind.
                  <div className="note muted">Only apps a scan saw installed are listed.</div>
                </div>
              </div>
            ) : (
              <div role="list" className="cu-cards">
                {view.removed.items.map((item, index) => (
                  <LeftoverCard
                    key={`${view.review}:${item.key}`}
                    item={item}
                    now={now}
                    onChoose={(folders) =>
                      onReview({ kind: "leftovers", review: view.review, item, itemIndex: index, folders })
                    }
                  />
                ))}
              </div>
            )}
          </>
        )}
      </Section>

      <Section
        id="cu-caches"
        title="Caches"
        intro="Downloads and other files that are made again when needed. Folders go to the Trash, which keeps the space until it is emptied."
        load={caches}
        what="the caches"
      >
        {(view: CachesView) => (
          <>
            <ListCallout tone="warn" title="Worth knowing" items={view.caches.warnings ?? []} />
            {view.caches.entries.length === 0 ? (
              <div className="list">
                <div className="empty">No cache was found.</div>
              </div>
            ) : (
              <CachesList
                key={view.review}
                entries={view.caches.entries}
                now={now}
                onChoose={(indexes) =>
                  onReview({
                    kind: "caches",
                    review: view.review,
                    indexes,
                    entries: indexes.map((index) => view.caches.entries[index]),
                    rootHelper: view.root_helper,
                  })
                }
              />
            )}
          </>
        )}
      </Section>

      <Section
        id="cu-orphans"
        title="Orphaned dependencies"
        intro="Packages a package manager installed only to satisfy something that is gone."
        load={orphans}
        what="the orphaned dependencies"
      >
        {(view: OrphansView) => (
          <>
            <ListCallout tone="warn" title="Worth knowing" items={view.orphans.warnings ?? []} />
            {view.orphans.sets.length === 0 ? (
              <div className="list">
                <div className="empty">No package manager lists a package nothing needs any more.</div>
              </div>
            ) : (
              <div role="list" className="cu-cards">
                {view.orphans.sets.map((set) => (
                  <OrphanCard
                    key={`${view.review}:${set.source}`}
                    set={set}
                    onChoose={() => onReview({ kind: "orphans", review: view.review, set, rootHelper: view.root_helper })}
                  />
                ))}
              </div>
            )}
          </>
        )}
      </Section>
    </>
  );
}

/** One gone app and a checkbox per folder it left. */
function LeftoverCard({
  item,
  now,
  onChoose,
}: {
  item: RemovedItem;
  now: number;
  onChoose: (folders: number[]) => void;
}) {
  const [ticked, setTicked] = useState(() => initialFolderTicks(item));
  const tilde = useTilde();
  const name = item.title ?? item.name;
  return (
    <div className="card cu-card" role="listitem" aria-label={name}>
      <div className="cu-card-head">
        <div className="grow">
          <div className="cu-name">{name}</div>
          <div className="desc mono">{item.key}</div>
          <div className="muted">last seen {relativeTime(item.last_seen, now)}</div>
        </div>
        <div className="cu-size">{sizeText(foldersSize(item.folders))}</div>
      </div>
      <div role="list" className="cu-folders">
        {item.folders.map((folder, index) => {
          const notes = folderNotes(folder);
          return (
            <label className="cu-row" role="listitem" key={folder.path}>
              <input
                type="checkbox"
                checked={ticked.has(index)}
                onChange={() => setTicked((current) => toggled(current, index))}
                aria-label={`Move ${tilde(folder.path)} to the Trash`}
              />
              <div className="grow">
                <div>
                  <span className="mono cu-path">{tilde(folder.path)}</span> <span className="pill">{folder.kind}</span>{" "}
                  <span className="dim">{folderSizeText(folder)}</span>
                </div>
                {notes.map((note) => (
                  <div className="cu-note muted" key={note}>
                    {note}
                  </div>
                ))}
              </div>
            </label>
          );
        })}
      </div>
      <div className="actions">
        <button
          type="button"
          className="btn"
          disabled={ticked.size === 0}
          onClick={() => onChoose(tickedIndexes(ticked))}
        >
          {leftoversButton(ticked.size)}
        </button>
      </div>
    </div>
  );
}

/** The caches, a checkbox each, with the totals and the button. */
function CachesList({
  entries,
  now,
  onChoose,
}: {
  entries: Cache[];
  now: number;
  onChoose: (indexes: number[]) => void;
}) {
  const [ticked, setTicked] = useState(() => initialCacheTicks(entries));
  const totals = cachesTotals(entries, ticked);
  return (
    <>
      <div className="toolbar">
        <span className="results" aria-live="polite">
          {count(entries.length, "cache")}, {sizeText(totals.all)} in all; {totals.count} ticked,{" "}
          {totals.count === 0 ? "nothing" : sizeText(totals.chosen)}
        </span>
        <div className="grow" />
        <button type="button" className="cu-link" onClick={() => setTicked(allTicks(entries.length))}>
          Select all
        </button>
        <button type="button" className="cu-link" onClick={() => setTicked(initialCacheTicks(entries))}>
          Select the ticked by default
        </button>
      </div>
      <div className="list" role="list">
        {entries.map((cache, index) => {
          const keeps = cacheKeeps(cache);
          const unnamed = cacheUnnamedNote(cache, now);
          return (
            <label className="li cu-cache" role="listitem" key={cache.id}>
              <input
                type="checkbox"
                checked={ticked.has(index)}
                onChange={() => setTicked((current) => toggled(current, index))}
                aria-label={`Clean ${cache.label}`}
              />
              <div className="grow">
                <span className="title">
                  {cache.label} <span className="dim mono">{cache.id}</span>
                </span>
                <span className="desc">
                  <CodeSpans text={cacheHow(cache)} />
                  {keeps && `; ${keeps}`}
                </span>
                {unnamed && <span className="desc">{unnamed}</span>}
              </div>
              <span className="cu-size">{sizeText(cacheSize(cache))}</span>
            </label>
          );
        })}
      </div>
      <div className="actions">
        <button
          type="button"
          className="btn"
          disabled={totals.count === 0}
          onClick={() => onChoose(tickedIndexes(ticked))}
        >
          {cachesButton(totals.count)}
        </button>
      </div>
    </>
  );
}

/** One package manager's orphans: what they are, what is kept, and the button. */
function OrphanCard({ set, onChoose }: { set: OrphanSet; onChoose: () => void }) {
  const blocked = orphanBlocked(set);
  return (
    <div className="card cu-card" role="listitem" aria-label={set.label}>
      <div className="cu-card-head">
        <div className="grow">
          <div className="cu-name">{set.label}</div>
          <div className="muted">{orphanHeadline(set)}</div>
          <div className="desc">
            by <CodeSpans text={set.by} />
          </div>
        </div>
        <div className="cu-size">{sizeText(orphanSize(set))}</div>
      </div>
      <details className="cu-packages">
        <summary>{count(set.packages.length, "package")}</summary>
        <ul>
          {set.packages.map((orphan) => (
            <li key={orphan.key}>
              <span className="mono">{orphan.name}</span>
              {orphan.version && <span className="dim mono"> {orphan.version}</span>}
              <span className="dim">
                {" "}
                {orphan.size_bytes === null ? "size not known" : sizeText({ bytes: orphan.size_bytes, complete: true, known: true })}
              </span>
            </li>
          ))}
        </ul>
      </details>
      {(set.kept ?? []).length > 0 && (
        <ul className="cu-kept muted" aria-label="Kept">
          {(set.kept ?? []).map((kept) => (
            <li key={kept.key}>
              kept: {kept.name} ({kept.why})
            </li>
          ))}
        </ul>
      )}
      <ListCallout tone="warn" title="It cannot be removed now" items={set.plan.blockers ?? []} />
      <div className="actions">
        <button type="button" className="btn" disabled={blocked} onClick={onChoose}>
          {orphansButton(set.packages.length)}
        </button>
      </div>
    </div>
  );
}
