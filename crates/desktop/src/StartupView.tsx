import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { defaults as readDefaults, errorMessage, startup as readStartup } from "./api";
import { useTilde } from "./home";
import { Busy, ListCallout } from "./parts";
import {
  appLabel,
  hiddenTypesText,
  hiddenUnitsText,
  howText,
  kindText,
  originText,
  startupActionText,
  visibleDefaults,
  visibleStartup,
} from "./startup";
import "./startup.css";
import type { DefaultEntry, Defaults, Startup, StartupEntry } from "./types";

/** What the user chose to change in the Startup view, for the review before it is queued. */
export type StartupTarget =
  | { kind: "startup"; entry: StartupEntry; enable: boolean }
  | { kind: "default"; entry: DefaultEntry; appId: string; appName: string };

interface Props {
  /** Changes when a change ends, to read again. */
  version: number;
  /** Opens the review of `target`. */
  onReview: (target: StartupTarget) => void;
}

interface Section<T> {
  data: T | null;
  loading: boolean;
  error: string | null;
  load: () => Promise<void>;
}

/** Reads with `read` on mount and when `version` changes; what a read that was overtaken or outlived the view finds is dropped. */
function useSection<T>(read: () => Promise<T>, version: number): Section<T> {
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);

  const load = useCallback(async () => {
    const mine = ++latest.current;
    setLoading(true);
    try {
      const result = await read();
      if (latest.current !== mine) return;
      setData(result);
      setError(null);
    } catch (failure) {
      if (latest.current === mine) setError(errorMessage(failure));
    } finally {
      if (latest.current === mine) setLoading(false);
    }
  }, [read]);

  useEffect(() => {
    void load();
    return () => {
      latest.current++;
    };
  }, [load, version]);

  return { data, loading, error, load };
}

function ErrorCallout({ title, error, onRetry }: { title: string; error: string; onRetry: () => void }) {
  return (
    <div className="callout err with-action" role="alert">
      <span className="grow">
        <b>{title}</b> {error}
      </span>
      <button type="button" className="btn small" onClick={onRetry}>
        Try again
      </button>
    </div>
  );
}

/** What starts at login and which app opens each kind of file and link (D71, D72). */
export function StartupView({ version, onReview }: Props) {
  const login = useSection<Startup>(readStartup, version);
  const apps = useSection<Defaults>(readDefaults, version);

  return (
    <>
      <h1>Startup & defaults</h1>
      <p className="sub">
        What starts when you log in, and which app opens each kind of file and link. Every change is reviewed first,
        copies the file before it changes it, and can be undone from History.
      </p>
      <LoginSection section={login} onReview={onReview} />
      <DefaultsSection section={apps} onReview={onReview} />
    </>
  );
}

function LoginSection({ section, onReview }: { section: Section<Startup>; onReview: Props["onReview"] }) {
  const { data, loading, error, load } = section;
  const [query, setQuery] = useState("");
  const [showUnits, setShowUnits] = useState(false);
  const shown = useMemo(
    () => (data ? visibleStartup(data.entries, query, showUnits) : null),
    [data, query, showUnits],
  );

  return (
    <section className="su-section" aria-labelledby="su-login-title">
      <h2 className="su-heading" id="su-login-title">
        Starts at login
      </h2>
      <p className="note muted su-note">
        Desktop entries can be turned off and on here. Systemd units are many and are changed with systemctl.
      </p>
      <div className="toolbar">
        <input
          type="search"
          className="text su-search"
          placeholder="Filter what starts at login"
          aria-label="Filter what starts at login"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <label className="toggle">
          <input type="checkbox" checked={showUnits} onChange={(event) => setShowUnits(event.target.checked)} />
          Show systemd units
        </label>
        {shown && shown.hiddenUnits > 0 && <span className="dim">{hiddenUnitsText(shown.hiddenUnits)}</span>}
        <div className="grow" />
        <button type="button" className="btn" onClick={() => void load()} disabled={loading}>
          {loading ? "Reading…" : "Refresh"}
        </button>
      </div>
      {error && <ErrorCallout title="What starts at login could not be read." error={error} onRetry={() => void load()} />}
      {!data && loading && (
        <div className="card">
          <Busy title="Reading what starts at login…" detail="Housekeeper reads the autostart folders and the user's systemd units." />
        </div>
      )}
      {data && shown && (
        <>
          <ListCallout tone="warn" title="Worth knowing" items={data.warnings ?? []} />
          {shown.rows.length === 0 ? (
            <div className="list">
              <div className="empty">
                {query.trim() ? "Nothing that starts at login matches." : "Nothing starts at login."}
              </div>
            </div>
          ) : (
            <div className="su-table-wrap">
              <table className="su-table">
                <caption className="sr-only">Starts at login</caption>
                <thead>
                  <tr>
                    <th scope="col">Name</th>
                    <th scope="col">Kind</th>
                    <th scope="col">From</th>
                    <th scope="col">Made by</th>
                    <th scope="col">Command</th>
                    <th scope="col">At login</th>
                    <th scope="col">
                      <span className="sr-only">Change</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {shown.rows.map((entry) => (
                    <LoginRow key={entry.id} entry={entry} onReview={onReview} />
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </section>
  );
}

function LoginRow({ entry, onReview }: { entry: StartupEntry; onReview: Props["onReview"] }) {
  const action = startupActionText(entry);
  return (
    <tr>
      <td>
        <span className="su-name">{entry.name}</span>
        <span className="su-sub mono">{entry.id}</span>
      </td>
      <td>{kindText(entry.kind)}</td>
      <td>{originText(entry.from)}</td>
      <td>
        {entry.owner ? (
          <>
            {entry.owner.name}
            {entry.owner.key && <span className="su-sub mono">{entry.owner.key}</span>}
          </>
        ) : (
          <span title="made by you or by a program, not by a package">—</span>
        )}
      </td>
      <td className="su-command">{entry.command ? <span className="mono">{entry.command}</span> : "—"}</td>
      <td>
        {entry.enabled ? <span className="pill ok">starts</span> : <span className="pill">does not start</span>}
        {entry.off_because && <span className="su-state-why">{entry.off_because}</span>}
      </td>
      <td className="su-act">
        {action ? (
          <button
            type="button"
            className="btn small"
            aria-label={`${action.replace("…", "")} ${entry.name}`}
            onClick={() => onReview({ kind: "startup", entry, enable: !entry.enabled })}
          >
            {action}
          </button>
        ) : (
          <span className="dim">change it with systemctl --user</span>
        )}
      </td>
    </tr>
  );
}

function DefaultsSection({ section, onReview }: { section: Section<Defaults>; onReview: Props["onReview"] }) {
  const { data, loading, error, load } = section;
  const [query, setQuery] = useState("");
  const [showAll, setShowAll] = useState(false);
  const shown = useMemo(() => (data ? visibleDefaults(data.entries, query, showAll) : null), [data, query, showAll]);

  return (
    <section className="su-section" aria-labelledby="su-defaults-title">
      <h2 className="su-heading" id="su-defaults-title">
        Default apps
      </h2>
      <p className="note muted su-note">
        The app that opens each type of file or link. The types you chose an app for, and the common ones, are listed;
        the rest show with “Show every type”.
      </p>
      <div className="toolbar">
        <input
          type="search"
          className="text su-search"
          placeholder="Filter by type or app"
          aria-label="Filter default apps by type or app"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <label className="toggle">
          <input type="checkbox" checked={showAll} onChange={(event) => setShowAll(event.target.checked)} />
          Show every type
        </label>
        {shown && shown.hidden > 0 && <span className="dim">{hiddenTypesText(shown.hidden)}</span>}
        <div className="grow" />
        <button type="button" className="btn" onClick={() => void load()} disabled={loading}>
          {loading ? "Reading…" : "Refresh"}
        </button>
      </div>
      {error && <ErrorCallout title="The default apps could not be read." error={error} onRetry={() => void load()} />}
      {!data && loading && (
        <div className="card">
          <Busy title="Reading the default apps…" detail="Housekeeper reads the mimeapps.list files and the desktop entries." />
        </div>
      )}
      {data && shown &&
        (shown.rows.length === 0 ? (
          <div className="list">
            <div className="empty">{query.trim() ? "No type matches." : "No types to show."}</div>
          </div>
        ) : (
          <div className="su-table-wrap">
            <table className="su-table">
              <caption className="sr-only">Default apps</caption>
              <thead>
                <tr>
                  <th scope="col">Type</th>
                  <th scope="col">Opens with</th>
                  <th scope="col">Chosen by</th>
                  <th scope="col">Change</th>
                </tr>
              </thead>
              <tbody>
                {shown.rows.map((entry) => (
                  <DefaultRow key={entry.mime} entry={entry} onReview={onReview} />
                ))}
              </tbody>
            </table>
          </div>
        ))}
    </section>
  );
}

function DefaultRow({ entry, onReview }: { entry: DefaultEntry; onReview: Props["onReview"] }) {
  const [picked, setPicked] = useState("");
  const tilde = useTilde();
  const other = entry.others.find((app) => app.id === picked);
  return (
    <tr>
      <td className="mono">{entry.mime}</td>
      <td>
        {entry.app ? (
          <>
            {appLabel(entry.app)}
            {entry.app.item && <span className="su-sub mono">{entry.app.item}</span>}
          </>
        ) : (
          "—"
        )}
      </td>
      <td className="su-file">{howText(entry.how, tilde)}</td>
      <td>
        {entry.others.length === 0 ? (
          <span className="dim">no other app opens it</span>
        ) : (
          <div className="su-pick">
            <select
              className="sel"
              aria-label={`App for ${entry.mime}`}
              value={picked}
              onChange={(event) => setPicked(event.target.value)}
            >
              <option value="">Choose an app…</option>
              {entry.others.map((app) => (
                <option key={app.id} value={app.id}>
                  {appLabel(app)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn small"
              aria-label={`Change the app for ${entry.mime}`}
              disabled={!other}
              onClick={() => other && onReview({ kind: "default", entry, appId: other.id, appName: appLabel(other) })}
            >
              Change…
            </button>
          </div>
        )}
      </td>
    </tr>
  );
}
