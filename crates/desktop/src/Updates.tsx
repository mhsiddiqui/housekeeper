import { useEffect, useRef, useState } from "react";
import { errorMessage, releaseNotes } from "./api";
import { relativeTime } from "./library";
import { Busy, CodeSpans, ListCallout, Modal, SourceBadge } from "./parts";
import {
  housekeeperUpdate,
  leftOutOfAll,
  repeatedNames,
  reportText,
  stillOffered,
  updateAllKeys,
  updateKey,
  updateFilter,
  updatesBySource,
  versionText,
} from "./updates";
import type { NotesLookup, Update, UpdateCheck, UpdaterInfo } from "./types";

interface Props {
  /** The last check, `null` before the first. */
  check: UpdateCheck | null;
  checking: boolean;
  /** Why the last check could not be made or read. */
  error: string | null;
  onCheck: () => void;
  updaters: UpdaterInfo[];
  /** Opens the update review for these updates (`source:id`), or for everything "Update all" takes when `null`. */
  onUpdate: (items: string[] | null) => void;
  /** Opens what is new in `update`. */
  onNotes: (update: Update) => void;
  /** Whether `update` is for an app, not a library, runtime or component. */
  isApp: (update: Update) => boolean;
}

/** What can be updated, from the last check (D57), and the buttons that review and install updates. */
export function Updates({ check, checking, error, onCheck, updaters, onUpdate, onNotes, isApp }: Props) {
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [showComponents, setShowComponents] = useState(false);
  const [securityOnly, setSecurityOnly] = useState(false);

  // A new check keeps only the chosen updates it still offers.
  useEffect(() => {
    if (check) setChosen((current) => stillOffered(current, check));
  }, [check]);

  const now = Math.floor(Date.now() / 1000);
  const all = check ? updateAllKeys(check, updaters) : [];
  const leftOut = check ? leftOutOfAll(check, updaters) : 0;
  const own = housekeeperUpdate(check);
  const keep = updateFilter({ appsOnly: !showComponents, securityOnly, isApp });
  const groups = check ? updatesBySource(check, query, keep) : [];
  // What the list leaves out only because it is a library, runtime or component.
  const hiddenComponents =
    check && !showComponents
      ? updatesBySource(check, query, updateFilter({ appsOnly: false, securityOnly, isApp })).reduce(
          (total, group) => total + group.updates.filter((update) => !isApp(update)).length,
          0,
        )
      : 0;
  const searching = query.trim() !== "";
  const failed = check ? check.sources.filter((report) => report.status.state === "failed") : [];
  const inAll = new Set(updaters.filter((updater) => updater.in_update_all).map((updater) => updater.source));
  const shownKeys = groups.flatMap(({ updates }) => updates.map(updateKey));
  const allShownChosen = shownKeys.length > 0 && shownKeys.every((key) => chosen.has(key));
  const toggleShown = () =>
    setChosen((current) => {
      const next = new Set(current);
      for (const key of shownKeys) {
        if (allShownChosen) next.delete(key);
        else next.add(key);
      }
      return next;
    });
  const toggle = (key: string) =>
    setChosen((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });

  return (
    <>
      <h1>Updates</h1>
      <p className="sub">
        {checking
          ? "Checking every source for updates…"
          : check
            ? `Checked ${relativeTime(check.checked_at, now)}. Nothing is installed until you review it.`
            : "Not checked yet. Checking asks each package manager what it could update; nothing is installed."}
      </p>
      <div className="toolbar">
        <button type="button" className={`btn${check ? "" : " primary"}`} onClick={onCheck} disabled={checking}>
          {checking ? "Checking…" : "Check now"}
        </button>
        {check && check.updates.length > 0 && (
          <input
            type="search"
            className="text update-search"
            placeholder="Search updates"
            aria-label="Search updates"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        )}
        <div className="grow" />
        <button
          type="button"
          className="btn"
          onClick={() => onUpdate([...chosen])}
          disabled={checking || chosen.size === 0}
        >
          Update chosen ({chosen.size})…
        </button>
        <button
          type="button"
          className="btn primary"
          onClick={() => onUpdate(null)}
          disabled={checking || all.length === 0}
          title="The updates of the package managers that keep holds; the others only when chosen"
        >
          Update all ({all.length})…
        </button>
      </div>
      {check && check.updates.length > 0 && (
        <div className="toolbar update-filters">
          <label className="toggle">
            <input type="checkbox" checked={showComponents} onChange={(event) => setShowComponents(event.target.checked)} />
            Show libraries and components
          </label>
          <label className="toggle">
            <input type="checkbox" checked={securityOnly} onChange={(event) => setSecurityOnly(event.target.checked)} />
            Security fixes only
          </label>
        </div>
      )}
      {own && !checking && (
        <div className="callout info with-action" role="status">
          <div className="grow">
            <b>Housekeeper {own.version} is available</b> (this is {own.installed ?? "an older version"}). It is
            downloaded from Housekeeper's releases on GitHub, checked against the checksums the release signs, and
            installed after you review it, and Housekeeper then starts again by itself.
          </div>
          <button type="button" className="btn small" onClick={() => onNotes(own)}>
            What's new
          </button>
          <button type="button" className="btn small primary" onClick={() => onUpdate([updateKey(own)])}>
            Update Housekeeper…
          </button>
        </div>
      )}
      {check && leftOut > 0 && !checking && (
        <p className="note muted update-note">
          “Update all” takes {all.length} of the {check.updates.length} updates. The other {leftOut} come from sources
          that update only when chosen (marked below), so choose them to update them.
        </p>
      )}
      {error && (
        <div className="callout err" role="alert">
          <b>Updates could not be checked.</b> {error}
        </div>
      )}
      {checking && !check && (
        <div className="card">
          <Busy title="Checking for updates…" detail="Package managers may download their lists of what is new." />
        </div>
      )}
      {check && (
        <>
          <ListCallout tone="warn" title="Worth knowing" items={check.warnings ?? []} />
          <ListCallout
            tone="warn"
            title="Some sources could not be checked"
            items={failed.map((report) => `${report.label}: ${reportText(report, now)}`)}
          />
          {hiddenComponents > 0 && (
            <p className="note muted update-note">
              {hiddenComponents} more {hiddenComponents === 1 ? "update is" : "updates are"} for libraries and
              components that other software needs; “Show libraries and components” lists them. “Update all” takes them
              too.
            </p>
          )}
          {shownKeys.length > 1 && (
            <label className="toggle update-choose-all">
              <input type="checkbox" checked={allShownChosen} onChange={toggleShown} />
              {searching ? `Choose all ${shownKeys.length} matching` : `Choose all ${shownKeys.length}`}
            </label>
          )}
          {groups.length === 0 ? (
            <div className="list">
              <div className="empty">
                {searching ? (
                  <>
                    No update matches “{query.trim()}”.{" "}
                    <button type="button" className="link" onClick={() => setQuery("")}>
                      Clear search
                    </button>
                  </>
                ) : check.updates.length === 0 ? (
                  "Everything is up to date."
                ) : (
                  <>
                    {securityOnly
                      ? hiddenComponents > 0
                        ? "No app has a security fix."
                        : "No update fixes a security problem."
                      : "No app has an update."}{" "}
                    <button
                      type="button"
                      className="link"
                      onClick={() => {
                        setShowComponents(true);
                        setSecurityOnly(false);
                      }}
                    >
                      Show everything
                    </button>
                  </>
                )}
              </div>
            </div>
          ) : (
            groups.map(({ report, updates }) => {
              // Two installs of one name (two Node versions' copies) are told apart by their IDs.
              const repeated = repeatedNames(updates);
              return (
                <section className="update-group" key={report.id} aria-label={report.label}>
                  <div className="update-group-head">
                    <SourceBadge source={report} />
                    <span className="dim">{reportText(report, now)}</span>
                    {!inAll.has(report.id) && <span className="pill">updated only when chosen</span>}
                  </div>
                  <div className="list" role="list">
                    {updates.map((update) => {
                      const key = updateKey(update);
                      return (
                        <div className="li" role="listitem" key={key}>
                          <input
                            type="checkbox"
                            checked={chosen.has(key)}
                            onChange={() => toggle(key)}
                            aria-label={`Choose ${update.name}`}
                          />
                          <div className="grow">
                            <span className="title">
                              {update.name}{" "}
                              {update.security && <span className="pill warn">security fix</span>}
                            </span>
                            {repeated.has(update.name) && <span className="desc mono">{update.id}</span>}
                            <span className="desc mono">
                              {versionText(update.installed, update.version)}
                              {update.origin && ` · ${update.origin}`}
                            </span>
                          </div>
                          <button type="button" className="btn small" onClick={() => onNotes(update)}>
                            What's new
                          </button>
                          <button type="button" className="btn small" onClick={() => onUpdate([key])} disabled={checking}>
                            Update…
                          </button>
                        </div>
                      );
                    })}
                  </div>
                </section>
              );
            })
          )}
        </>
      )}
    </>
  );
}

type Notes = { kind: "reading" } | { kind: "failed"; error: string } | { kind: "found"; lookup: NotesLookup };

/** What is new in one update, as the plain text its source keeps (D61); never read as markup. */
export function NotesModal({ update, onClose }: { update: Update; onClose: () => void }) {
  const [notes, setNotes] = useState<Notes>({ kind: "reading" });
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    releaseNotes(updateKey(update)).then(
      (lookup) => {
        if (current) setNotes({ kind: "found", lookup });
      },
      (error: unknown) => {
        if (current) setNotes({ kind: "failed", error: errorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [update]);

  const lookup = notes.kind === "found" ? notes.lookup : null;
  return (
    <Modal labelledBy="notes-title" onClose={onClose} wide initialFocus={closeRef}>
      <div className="modal-head">
        <div>
          <h2 id="notes-title">What's new in {update.name}</h2>
          <span className="dim mono">{versionText(update.installed, update.version)}</span>
        </div>
      </div>
      <div className="modal-body">
        {notes.kind === "reading" && <Busy title="Reading the release notes…" />}
        {notes.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>The release notes could not be read.</b> {notes.error}
          </div>
        )}
        {lookup?.found === "update" &&
          (lookup.notes ? (
            <>
              <p className="dim">
                From <CodeSpans text={lookup.notes.from} />
              </p>
              <pre className="notes">{lookup.notes.text}</pre>
            </>
          ) : lookup.error ? (
            <div className="callout err" role="alert">
              <b>The release notes could not be read.</b> {lookup.error}
            </div>
          ) : (
            <p className="muted">Its package manager keeps no release notes for it.</p>
          ))}
        {lookup && lookup.found !== "update" && (
          <p className="muted">The last check no longer lists this update. Check again.</p>
        )}
      </div>
      <div className="actions">
        <button type="button" className="btn" ref={closeRef} onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
