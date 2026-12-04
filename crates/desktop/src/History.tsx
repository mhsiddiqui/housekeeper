import { useCallback, useEffect, useState } from "react";
import { errorMessage, history } from "./api";
import { CHANGE_DONE_TEXT, formatDateTime, newestEntriesFirst, OUTCOME_TEXT } from "./changes";
import { StepList } from "./Plan";
import { changeText } from "./updates";
import type { ChangeOutcome, HistoryEntry } from "./types";

const OUTCOME_TONE: Record<ChangeOutcome, string> = { done: "ok", failed: "err", "not-done": "" };

/** What Housekeeper changed on this computer. `version` changes when a task ends, to read the file again. */
export function History({ version }: { version: number }) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setEntries(newestEntriesFirst(await history()));
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load, version]);

  return (
    <>
      <h1>History</h1>
      <p className="sub">What Housekeeper changed on this computer, newest first.</p>
      {error && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>The history could not be read.</b> {error}
          </span>
          <button type="button" className="btn small" onClick={() => void load()}>
            Try again
          </button>
        </div>
      )}
      {entries === null ? (
        !error && <p className="muted">Reading the history…</p>
      ) : entries.length === 0 ? (
        <div className="list">
          <div className="empty">Housekeeper has not changed anything on this computer yet.</div>
        </div>
      ) : (
        <div className="list" role="list" aria-label="Changes made">
          {entries.map((entry, index) => (
            <div className="hist" role="listitem" key={`${entry.at}-${entry.item}-${index}`}>
              <div className="hist-row">
                <span className="hist-time">{formatDateTime(entry.at)}</span>
                <div className="grow">
                  <div className="title">
                    {CHANGE_DONE_TEXT[entry.change]} · {entry.title}
                  </div>
                  <div className="desc mono">{entry.item}</div>
                  {entry.file && <div className="desc mono">{entry.file}</div>}
                  {entry.versions && entry.versions.length > 0 && (
                    <div className="desc mono">{entry.versions.map(changeText).join(", ")}</div>
                  )}
                </div>
                <span className={`pill ${OUTCOME_TONE[entry.outcome]}`}>{OUTCOME_TEXT[entry.outcome]}</span>
              </div>
              {entry.steps.length > 0 && (
                <details>
                  <summary>
                    {entry.steps.length} step{entry.steps.length === 1 ? "" : "s"}
                  </summary>
                  <StepList steps={entry.steps} label={`Steps of ${entry.title}`} />
                </details>
              )}
            </div>
          ))}
        </div>
      )}
    </>
  );
}
