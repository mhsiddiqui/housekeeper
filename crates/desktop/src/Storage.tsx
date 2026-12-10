import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { errorMessage, storage } from "./api";
import { formatDate, formatSize, relativeTime, sourceColour } from "./library";
import { useTilde } from "./home";
import { Breakable, Busy, ListCallout, SourceDot } from "./parts";
import {
  filterItems,
  itemFoldersText,
  itemTotalText,
  listedBytes,
  percentText,
  sharedText,
  sizeText,
  sourceShares,
  topItems,
  totalBytes,
  TOP_ITEMS,
  unmeasuredText,
} from "./storage";
import { signText, type SourceInfo, type Storage as StorageResult, type StorageItem } from "./types";
import "./storage.css";

interface Props {
  sourceOf: (id: string) => SourceInfo;
  /** Opens the item `source:id` in the Library's drawer. */
  onOpenItem: (key: string) => void;
}

/** Where the disk goes: what each source and item takes, in its own files and in its folders (D67). */
export function Storage({ sourceOf, onOpenItem }: Props) {
  // `undefined` until the stored result is read; `null` when there is none yet.
  const [data, setData] = useState<StorageResult | null | undefined>(undefined);
  const [measuring, setMeasuring] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [all, setAll] = useState(false);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const mounted = useRef(false);

  const measure = useCallback(async () => {
    setMeasuring(true);
    setError(null);
    try {
      const fresh = await storage(true);
      if (mounted.current && fresh) setData(fresh);
    } catch (failure) {
      if (mounted.current) setError(errorMessage(failure));
    } finally {
      if (mounted.current) setMeasuring(false);
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    void (async () => {
      try {
        const stored = await storage(false);
        if (!mounted.current) return;
        setData(stored);
      } catch (failure) {
        if (!mounted.current) return;
        setData(null);
        setError(errorMessage(failure));
        return;
      }
      await measure();
    })();
    return () => {
      mounted.current = false;
    };
  }, [measure]);

  const items = data?.items;
  const matching = useMemo(() => (items ? filterItems(items, query) : []), [items, query]);
  const shown = useMemo(() => topItems(matching, all), [matching, all]);
  const shares = useMemo(() => (data ? sourceShares(data.sources) : []), [data]);

  function toggle(key: string) {
    setOpen((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }

  const now = Math.floor(Date.now() / 1000);
  const left = data ? unmeasuredText(data.unmeasured) : "";

  return (
    <>
      <div className="st-head">
        <div className="grow">
          <h1>Storage</h1>
          <p className="sub">
            Where the disk goes: what each app takes in its own files and in the folders in your home that are named after
            it.
            {data && ` Measured ${relativeTime(data.measured_at, now)}.`}
          </p>
        </div>
        {measuring && data && (
          <span className="muted" role="status">
            Measuring…
          </span>
        )}
        <button type="button" className="btn" onClick={() => void measure()} disabled={measuring}>
          {measuring ? "Measuring…" : "Measure again"}
        </button>
      </div>

      {error && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>The disk use could not be measured.</b> {error}
          </span>
          <button type="button" className="btn small" onClick={() => void measure()} disabled={measuring}>
            Try again
          </button>
        </div>
      )}

      {!data ? (
        !error && (
          <Busy
            title={data === undefined ? "Reading the last measurement…" : "Measuring what takes space…"}
            detail="It scans the folders of every installed item, which can take a while."
          />
        )
      ) : (
        <>
          {data.warnings && data.warnings.length > 0 && (
            <ListCallout tone="warn" title="Worth knowing" items={data.warnings} />
          )}

          <div className="st-tiles">
            <div className="st-tile">
              <div className="dim">Total</div>
              <div className="st-big">{formatSize(totalBytes(data))}</div>
            </div>
            <div className="st-tile">
              <div className="dim">Own files</div>
              <div className="st-big">{formatSize(data.installed_bytes)}</div>
              <div className="desc muted">
                {formatSize(listedBytes(data))} are the apps and tools Installed lists (the size in the sidebar and on
                Home); {formatSize(data.installed_bytes - listedBytes(data))} are libraries, runtimes and other
                components
              </div>
            </div>
            <div className="st-tile">
              <div className="dim">Folders</div>
              <div className="st-big">{formatSize(data.folders_bytes)}</div>
              <div className="desc muted">Settings, caches, data and state</div>
            </div>
          </div>

          {shares.length === 0 ? (
            <div className="list">
              <div className="empty">Nothing installed was found to measure.</div>
            </div>
          ) : (
            <div className="list">
              <div className="st-bar" aria-hidden="true">
                {shares
                  .filter((share) => share.percent > 0)
                  .map((share) => (
                    <span
                      key={share.source.id}
                      style={
                        {
                          width: `${share.percent}%`,
                          "--src": sourceColour(sourceOf(share.source.id)),
                        } as CSSProperties
                      }
                    />
                  ))}
              </div>
              <table className="st-table" aria-label="Disk use by source">
                <thead>
                  <tr>
                    <th scope="col">Source</th>
                    <th scope="col" className="st-num">
                      Items
                    </th>
                    <th scope="col" className="st-num">
                      Own files
                    </th>
                    <th scope="col" className="st-num">
                      Folders
                    </th>
                    <th scope="col" className="st-num">
                      Share
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {shares.map(({ source, percent }) => (
                    <tr key={source.id}>
                      <td>
                        <span className="st-src">
                          <SourceDot source={sourceOf(source.id)} />
                          {source.label}
                        </span>
                      </td>
                      <td className="st-num">{source.items}</td>
                      <td className="st-num">{sizeText(source.installed_bytes)}</td>
                      <td className="st-num">{formatSize(source.folders_bytes)}</td>
                      <td className="st-num">{percentText(percent)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {left && <p className="note st-note">{left}</p>}

          <h2 className="st-section">Items</h2>
          <div className="st-filter">
            <input
              type="search"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
              placeholder="Filter by name or source:id"
              aria-label="Filter items by name or source:id"
            />
            <span className="muted" role="status">
              {query.trim() === ""
                ? `${data.items.length} item${data.items.length === 1 ? "" : "s"}`
                : `${matching.length} of ${data.items.length} items`}
            </span>
          </div>

          {matching.length === 0 ? (
            <div className="list">
              <div className="empty">{data.items.length === 0 ? "No item has a known size." : "No item matches."}</div>
            </div>
          ) : (
            <div className="list">
              <table className="st-table" aria-label="Disk use by item, biggest first">
                <thead>
                  <tr>
                    <th scope="col">Item</th>
                    <th scope="col">Source</th>
                    <th scope="col" className="st-num">
                      Own files
                    </th>
                    <th scope="col" className="st-num">
                      Folders
                    </th>
                    <th scope="col" className="st-num">
                      Total
                    </th>
                    <th scope="col" title="The latest write in its own folders, or the last time it opened a document. No sign does not mean it is unused.">
                      Last sign of use
                    </th>
                    <th scope="col">
                      <span className="sr-only">Actions</span>
                    </th>
                  </tr>
                </thead>
                {shown.map((item) => (
                  <ItemRows
                    key={`${item.source}:${item.id}`}
                    item={item}
                    source={sourceOf(item.source)}
                    expanded={open.has(`${item.source}:${item.id}`)}
                    onToggle={toggle}
                    onOpenItem={onOpenItem}
                  />
                ))}
              </table>
              {matching.length > TOP_ITEMS && (
                <div className="st-more">
                  <span className="muted">
                    {all ? `Showing all ${matching.length} items.` : `Showing the biggest ${shown.length} of ${matching.length}.`}
                  </span>
                  <button
                    type="button"
                    className="btn small"
                    onClick={() => {
                      setAll(!all);
                    }}
                  >
                    {all ? `Show only the biggest ${TOP_ITEMS}` : `Show all ${matching.length} items`}
                  </button>
                </div>
              )}
            </div>
          )}
          <p className="note st-note">
            A folder shared by several items is in the total of each of them, and once in the totals above.
          </p>
        </>
      )}
    </>
  );
}

function ItemRows({
  item,
  source,
  expanded,
  onToggle,
  onOpenItem,
}: {
  item: StorageItem;
  source: SourceInfo;
  expanded: boolean;
  onToggle: (key: string) => void;
  onOpenItem: (key: string) => void;
}) {
  const tilde = useTilde();
  const key = `${item.source}:${item.id}`;
  const panel = `st-folders-${key.replace(/[^\w-]/g, "_")}`;
  const hasFolders = item.folders.length > 0;
  return (
    <tbody className="st-item">
      <tr>
        <td>
          {hasFolders ? (
            <button
              type="button"
              className="st-toggle"
              aria-expanded={expanded}
              aria-controls={panel}
              onClick={() => {
                onToggle(key);
              }}
            >
              <span className="st-caret" aria-hidden="true">
                ▸
              </span>
              <span>
                <b>{item.name}</b>
                <span className="dim">
                  {" "}
                  · {item.folders.length} folder{item.folders.length === 1 ? "" : "s"}
                </span>
              </span>
            </button>
          ) : (
            <span className="st-name">
              <span className="st-caret" aria-hidden="true" style={{ width: 16 }} />
              <b>{item.name}</b>
            </span>
          )}
        </td>
        <td>
          <span className="st-src">
            <SourceDot source={source} />
            {source.label}
          </span>
        </td>
        <td className="st-num">{sizeText(item.installed_bytes)}</td>
        <td className="st-num">{hasFolders ? itemFoldersText(item) : "none"}</td>
        <td className="st-num">
          <b>{itemTotalText(item)}</b>
        </td>
        <td>
          {item.last_sign ? (
            <span title={signText(item.last_sign.from)}>{formatDate(item.last_sign.at)}</span>
          ) : (
            <span className="dim" title="No sign of use: that does not mean it is unused">
              —
            </span>
          )}
        </td>
        <td className="st-act">
          <button
            type="button"
            className="btn small"
            onClick={() => {
              onOpenItem(key);
            }}
            aria-label={`Open ${item.name}`}
          >
            Open
          </button>
        </td>
      </tr>
      {hasFolders && expanded && (
        <tr className="st-folders" id={panel}>
          <td colSpan={7}>
            <ul className="st-folder-list" aria-label={`Folders of ${item.name}`}>
              {item.folders.map((folder) => {
                const shared = sharedText(folder);
                return (
                  <li className="st-folder" key={folder.path}>
                    <span className="st-path mono">
                      <Breakable text={tilde(folder.path)} />
                    </span>
                    <span className="pill">{folder.kind}</span>
                    <span className="st-num">{sizeText(folder.bytes, folder.complete)}</span>
                    {shared && <span className="dim">{shared}</span>}
                  </li>
                );
              })}
            </ul>
          </td>
        </tr>
      )}
    </tbody>
  );
}
