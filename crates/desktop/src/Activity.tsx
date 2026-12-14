import { useState } from "react";
import { errorMessage } from "./api";
import {
  CHANGE_TEXT,
  downloadsToInstall,
  formatDateTime,
  isCancellable,
  listText,
  newestTasksFirst,
  removalsToAllow,
  taskStateText,
  tasksShownNow,
} from "./changes";
import { PastChanges } from "./History";
import type { DownloadTarget } from "./Install";
import { StepList } from "./Plan";
import type { UpdateTarget } from "./UpdateModal";
import type { Task, TaskState } from "./types";

function mark(state: TaskState): { glyph: string; tone: string } {
  switch (state.state) {
    case "queued":
      return { glyph: "○", tone: "dim" };
    case "checking":
    case "running":
      return { glyph: "◐", tone: "run" };
    case "waiting":
      return { glyph: "⏸", tone: "warn" };
    case "finished":
      if (state.outcome === "done") return { glyph: "✓", tone: "ok" };
      if (state.outcome === "failed") return { glyph: "✕", tone: "err" };
      return { glyph: "–", tone: "dim" };
    case "refused":
    case "cancelled":
      return { glyph: "–", tone: "dim" };
  }
}

interface Props {
  tasks: Task[];
  /** The list could not be fetched at start. */
  error: string | null;
  onCancel: (id: number) => Promise<void>;
  /** Opens the install review of a file a finished update downloaded. */
  onInstallDownload: (target: DownloadTarget) => void;
  /** Opens the review of an update again, allowing the removals the root helper named when it refused it. */
  onUpdateAgain: (target: UpdateTarget) => void;
  /** Changes when a task ends, to read the history again. */
  historyVersion: number;
  /** Opens the review of undoing change `number` of the history (1 the oldest). */
  onUndo: (number: number, title: string) => void;
}

/**
 * What Housekeeper is changing now (and what needs you), then every change it has made, newest first. A finished
 * change is its history entry, listed once, below.
 */
export function Activity(props: Props) {
  const { tasks, onCancel, onInstallDownload, onUpdateAgain } = props;
  const now = tasksShownNow(tasks);
  const [cancelling, setCancelling] = useState<Set<number>>(new Set());
  const [errors, setErrors] = useState<Map<number, string>>(new Map());

  const cancel = async (id: number) => {
    setCancelling((ids) => new Set(ids).add(id));
    setErrors((map) => {
      const next = new Map(map);
      next.delete(id);
      return next;
    });
    try {
      await onCancel(id);
    } catch (error) {
      setErrors((map) => new Map(map).set(id, errorMessage(error)));
    } finally {
      setCancelling((ids) => {
        const next = new Set(ids);
        next.delete(id);
        return next;
      });
    }
  };

  return (
    <>
      <h1>Activity</h1>
      <p className="sub">What Housekeeper is changing now, and every change it has made, newest first.</p>
      {props.error && (
        <div className="callout err" role="alert">
          <b>Changes made earlier in this session could not be listed.</b> {props.error}
        </div>
      )}
      {now.length > 0 && (
        <>
          <h2 className="act-section">Now</h2>
          <div className="list" role="list" aria-label="Changes in progress or waiting for you">
          {newestTasksFirst(now).map((task) => {
            const { glyph, tone } = mark(task.state);
            const error = errors.get(task.id);
            const retry = removalsToAllow(task, tasks);
            return (
              <div className="task" role="listitem" key={task.id}>
                <span className={`st-ico tone-${tone}`} aria-hidden="true">
                  {glyph}
                </span>
                <div className="grow">
                  <div className="title">
                    {task.title} <span className="pill">{CHANGE_TEXT[task.change]}</span>
                  </div>
                  <div className={`task-state tone-${tone}`}>{taskStateText(task.state)}</div>
                  <div className="desc">
                    Queued {formatDateTime(task.queued_at)} · <span className="mono">{task.item}</span>
                  </div>
                  {task.state.state === "finished" && task.entry && (
                    <StepList steps={task.entry.steps} label={`Steps of ${task.title}`} />
                  )}
                  {downloadsToInstall(task, tasks).map(({ after, index }) => (
                    <div className="callout info with-action" key={after.file}>
                      <span className="grow">
                        <b>Downloaded.</b> <span className="mono">{after.file}</span> is installed in place of{" "}
                        <span className="mono">{after.replacing}</span> once you review it.
                      </span>
                      <button
                        type="button"
                        className="btn small primary"
                        onClick={() => onInstallDownload({ task: task.id, index, file: after.file, own: task.own })}
                      >
                        Review install…
                      </button>
                    </div>
                  ))}
                  {retry && (
                    <div className="callout warn with-action">
                      <span className="grow">
                        <b>The root helper stopped it:</b> the update would now also remove{" "}
                        <span className="mono">{listText(retry.reported)}</span>, which its plan did not show. Nothing
                        was installed.
                      </span>
                      <button
                        type="button"
                        className="btn small"
                        onClick={() => onUpdateAgain({ items: retry.items, allowRemovals: retry.allowRemovals })}
                      >
                        Update again, allowing this…
                      </button>
                    </div>
                  )}
                  {task.history_error && (
                    <div className="callout warn">
                      <b>It is missing from the history.</b> {task.history_error}
                    </div>
                  )}
                  {error && (
                    <div className="callout err" role="alert">
                      <b>It could not be cancelled.</b> {error}
                    </div>
                  )}
                </div>
                {isCancellable(task) && (
                  <button
                    type="button"
                    className="btn small"
                    onClick={() => void cancel(task.id)}
                    disabled={cancelling.has(task.id)}
                  >
                    Cancel
                  </button>
                )}
              </div>
            );
          })}
          </div>
        </>
      )}
      <PastChanges
        version={props.historyVersion}
        onUndo={props.onUndo}
        shown={now}
        anythingAbove={now.length > 0}
      />
    </>
  );
}
