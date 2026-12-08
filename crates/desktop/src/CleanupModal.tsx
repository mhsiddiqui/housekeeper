import { useRef, useState } from "react";
import { cleanCaches, cleanLeftovers, errorMessage, removeOrphans } from "./api";
import {
  cacheHow,
  cacheKeeps,
  cacheSize,
  cleanedByTool,
  cleanupTitle,
  count,
  folderSizeText,
  orphanBlocked,
  orphanHeadline,
  orphanNeedsHelper,
  orphanSize,
  sizeText,
  TRASH_SENTENCE,
} from "./cleanup";
import "./cleanup.css";
import { useTilde } from "./home";
import type { CleanupTarget } from "./Cleanup";
import { CodeSpans, Modal, RootHelperWarning } from "./parts";
import { PackageList, Simulated, StepList } from "./Plan";
import type { Task } from "./types";

interface Props {
  target: CleanupTarget;
  onCancel: () => void;
  /** The tasks the change was queued as (a cleaning of caches may be several). */
  onQueued: (tasks: Task[]) => void;
}

/** The review of cleaning what the Cleanup view chose: what goes where, then queue it. */
export function CleanupModal({ target, onCancel, onQueued }: Props) {
  const tilde = useTilde();
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  // The root helper is needed when a step runs as root; if it cannot be reached, the change would fail.
  let helperReason: string | null = null;
  let blocked = false;
  if (target.kind === "caches" && target.entries.some(cleanedByTool)) helperReason = target.rootHelper;
  if (target.kind === "orphans") {
    if (orphanNeedsHelper(target.set)) helperReason = target.rootHelper;
    blocked = orphanBlocked(target.set);
  }

  const submit = async () => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      switch (target.kind) {
        case "leftovers":
          onQueued([await cleanLeftovers(target.review, target.itemIndex, target.folders)]);
          break;
        case "caches":
          onQueued(await cleanCaches(target.review, target.indexes));
          break;
        case "orphans":
          onQueued([await removeOrphans(target.review, target.set.source)]);
          break;
      }
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  return (
    <Modal labelledBy="cleanup-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef} restoreFocus={false}>
      <div className="modal-head">
        <div>
          <h2 id="cleanup-title">{cleanupTitle(target)}</h2>
        </div>
      </div>
      <div className="modal-body">
        {target.kind === "leftovers" && (
          <>
            <ul className="cu-review-list" aria-label="Folders">
              {target.folders.map((index) => {
                const folder = target.item.folders[index];
                return (
                  <li key={folder.path}>
                    <span className="mono cu-path">{tilde(folder.path)}</span>
                    <span className="pill">{folder.kind}</span> <span className="dim">{folderSizeText(folder)}</span>
                  </li>
                );
              })}
            </ul>
            <p className="note muted">{TRASH_SENTENCE}</p>
          </>
        )}
        {target.kind === "caches" && (
          <>
            <ul className="cu-review-list" aria-label="Caches">
              {target.entries.map((cache) => {
                const keeps = cacheKeeps(cache);
                return (
                  <li key={cache.id}>
                    <b>{cache.label}</b> <span className="dim mono">{cache.id}</span>{" "}
                    <span className="dim">{sizeText(cacheSize(cache))}</span>
                    <div className="muted">
                      <CodeSpans text={cacheHow(cache)} />
                      {keeps && `; ${keeps}`}
                    </div>
                  </li>
                );
              })}
            </ul>
            {target.entries.some((cache) => !cleanedByTool(cache)) && <p className="note muted">{TRASH_SENTENCE}</p>}
          </>
        )}
        {target.kind === "orphans" && (
          <>
            <p className="note muted">
              {orphanHeadline(target.set)}, {sizeText(orphanSize(target.set))}, by <CodeSpans text={target.set.by} />.
            </p>
            <PackageList
              title={count(target.set.packages.length, "package")}
              packages={target.set.packages.map((orphan) => (orphan.version ? `${orphan.name} ${orphan.version}` : orphan.name))}
            />
            {target.set.plan.simulation && (
              <PackageList
                title={<Simulated by={target.set.plan.simulation.by} what="would remove" />}
                packages={target.set.plan.simulation.removes}
              />
            )}
            {(target.set.plan.blockers ?? []).length > 0 && (
              <div className="callout warn" role="alert">
                <b>It cannot be removed now.</b>
                <ul>
                  {(target.set.plan.blockers ?? []).map((blocker, index) => (
                    <li key={index}>
                      <CodeSpans text={blocker} />
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="section-title">What Housekeeper does</div>
            <StepList steps={target.set.plan.steps.map((step) => ({ step }))} label="Steps, in order" />
            <p className="note muted">It is planned again just before it starts, so what is removed is what the package manager says then.</p>
          </>
        )}
        <RootHelperWarning reason={helperReason} />
        {submitError && (
          <div className="callout err" role="alert">
            <b>It was not queued.</b> {submitError}
          </div>
        )}
      </div>
      <div className="actions">
        <button type="button" className="btn" ref={cancelRef} onClick={onCancel} disabled={submitting}>
          Cancel
        </button>
        <button
          type="button"
          className="btn primary"
          onClick={() => void submit()}
          disabled={submitting || blocked || helperReason !== null}
        >
          {submitting ? "Queuing…" : target.kind === "orphans" ? "Remove" : target.kind === "caches" ? "Clean" : "Move to the Trash"}
        </button>
      </div>
    </Modal>
  );
}
