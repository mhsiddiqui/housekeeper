import { useCallback, useEffect, useMemo, useState } from "react";
import { errorMessage, history } from "./api";
import { CHANGE_DONE_TEXT, formatDateTime, newestEntriesFirst, OUTCOME_TEXT } from "./changes";
import { StepList } from "./Plan";
import { changeText } from "./updates";
import type { ChangeOutcome, HistoryEntry } from "./types";

const OUTCOME_TONE: Record<ChangeOutcome, string> = { done: "ok", failed: "err", "not-done": "" };

interface Props {
  /** Changes when a task ends, to read the file again. */
  version: number;
  /** Opens the review of undoing change `number` (1 the oldest). */
  onUndo: (number: number, title: string) => void;
}

/** What Housekeeper changed on this computer, newest first; a change to the environment can be undone (D63). */
export function History({ version, onUndo }: Props) {
  // Oldest first, as the history keeps them: an entry's place is its number.
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setEntries(await history());
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load, version]);

  const newestFirst = useMemo(() => (entries ? newestEntriesFirst(entries) : null), [entries]);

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
      {newestFirst === null ? (
        !error && <p className="muted">Reading the history…</p>
      ) : newestFirst.length === 0 ? (
        <div className="list">
          <div className="empty">Housekeeper has not changed anything on this computer yet.</div>
        </div>
      ) : (
        <div className="list" role="list" aria-label="Changes made">
          {newestFirst.map(({ entry, number, undo }) => (
            <div className="hist" role="listitem" key={`${entry.at}-${entry.item}-${number}`}>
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
                {undo === "undone" && <span className="pill">undone</span>}
                <span className={`pill ${OUTCOME_TONE[entry.outcome]}`}>{OUTCOME_TEXT[entry.outcome]}</span>
                {undo === "undoable" && (
                  <button
                    type="button"
                    className="btn small"
                    onClick={() => onUndo(number, entry.title)}
                    aria-label={`Undo ${entry.title}`}
                  >
                    Undo…
                  </button>
                )}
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
