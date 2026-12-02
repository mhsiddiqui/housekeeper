import { useEffect, useRef, useState } from "react";
import { changeIcon, errorMessage, planIcon } from "./api";
import { Busy, ListCallout, Modal, Tile } from "./parts";
import { StepList } from "./Plan";
import type { IconChangeReview, Launcher, Task } from "./types";

/** Which menu entry of which app, and the image chosen for it: `null` puts the app's own icon back. */
export interface IconTarget {
  /** The app, `source:id`. */
  itemKey: string;
  title: string;
  launcher: Launcher;
  image: string | null;
}

interface Props {
  target: IconTarget;
  onCancel: () => void;
  onQueued: (task: Task) => void;
}

type Phase = { kind: "planning" } | { kind: "failed"; error: string } | { kind: "review"; review: IconChangeReview };

/** The review of a new icon for an app's menu entry, or of its own put back (D56), and the button that queues it. */
export function IconModal({ target, onCancel, onQueued }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "planning" });
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    planIcon(target.itemKey, target.launcher.id, target.image).then(
      (review) => {
        if (current) setPhase({ kind: "review", review });
      },
      (error: unknown) => {
        if (current) setPhase({ kind: "failed", error: errorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [target]);

  const review = phase.kind === "review" ? phase.review : null;
  const submit = async () => {
    if (!review) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(await changeIcon(review.review));
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  const restore = target.image === null;
  return (
    <Modal labelledBy="icon-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef} restoreFocus={false}>
      <div className="modal-head">
        <Tile name={target.title} icon={target.launcher.icon} />
        <div>
          <h2 id="icon-title">
            {restore ? `Put back the icon of ${target.title}?` : `Change the icon of ${target.title}?`}
          </h2>
          <span className="dim mono">{target.launcher.id}</span>
        </div>
      </div>
      <div className="modal-body">
        {phase.kind === "planning" && (
          <Busy title="Planning the change…" detail="Housekeeper reads the app's menu entry." />
        )}
        {phase.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>Housekeeper could not plan the change.</b> {phase.error}
          </div>
        )}
        {review && (
          <>
            <div className="icon-swap">
              <figure>
                <Tile name={target.title} icon={target.launcher.icon} />
                <figcaption>Now</figcaption>
              </figure>
              <span aria-hidden="true">→</span>
              <figure>
                {target.image !== null ? (
                  <Tile name={target.title} icon={target.image} />
                ) : (
                  <span className="app-ico" aria-hidden="true">
                    ↺
                  </span>
                )}
                <figcaption>{restore ? "Its own icon" : "New"}</figcaption>
              </figure>
            </div>
            {target.image !== null && <p className="mono dim">{target.image}</p>}
            <ListCallout tone="err" title="Something stands in the way" items={review.plan.blockers} />
            <ListCallout tone="warn" title="Worth knowing" items={review.plan.cautions} />
            <div className="section-title">What Housekeeper does</div>
            <p className="note muted">
              {restore
                ? "Housekeeper's copy of the menu entry and the image go to the Trash, so your menus show the app's own entry again."
                : "The app's own menu entry stays as it is: a copy of it with the new icon goes where your menus look first. Putting the icon back moves that copy and the image to the Trash."}
            </p>
            <StepList steps={review.plan.steps.map((step) => ({ step }))} label="Steps, in order" />
          </>
        )}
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
        {review && (
          <button
            type="button"
            className="btn primary"
            onClick={() => void submit()}
            disabled={review.refusal !== null || submitting}
            title={review.refusal ?? undefined}
          >
            {submitting ? "Queuing…" : restore ? "Put it back" : "Change icon"}
          </button>
        )}
      </div>
    </Modal>
  );
}
