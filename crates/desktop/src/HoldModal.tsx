import { useEffect, useRef, useState } from "react";
import { errorMessage, hold as queueHold, planHold } from "./api";
import { Busy, ListCallout, Modal, RootHelperWarning, Tile } from "./parts";
import { StepList } from "./Plan";
import type { HoldChangeReview, Task } from "./types";

/** Which item, and whether to hold it at its version or release it. */
export interface HoldTarget {
  /** The item, `source:id`. */
  itemKey: string;
  title: string;
  icon: string | null;
  hold: boolean;
}

interface Props {
  target: HoldTarget;
  onCancel: () => void;
  onQueued: (task: Task) => void;
}

type Phase = { kind: "planning" } | { kind: "failed"; error: string } | { kind: "review"; review: HoldChangeReview };

/** The review of holding an item at its version with its tool's own hold, or of releasing it (D60). */
export function HoldModal({ target, onCancel, onQueued }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "planning" });
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    planHold(target.itemKey, target.hold).then(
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
      onQueued(await queueHold(review.review));
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  return (
    <Modal labelledBy="hold-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef} restoreFocus={false}>
      <div className="modal-head">
        <Tile name={target.title} icon={target.icon} />
        <div>
          <h2 id="hold-title">
            {target.hold ? `Hold ${target.title} at its version?` : `Release the hold on ${target.title}?`}
          </h2>
          <span className="dim mono">{target.itemKey}</span>
        </div>
      </div>
      <div className="modal-body">
        {phase.kind === "planning" && <Busy title="Planning the change…" detail="Housekeeper asks its package manager." />}
        {phase.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>Housekeeper could not plan the change.</b> {phase.error}
          </div>
        )}
        {review && (
          <>
            <p className="note muted">
              {target.hold
                ? "Its package manager keeps it at the version it has: every update, Housekeeper's or the package manager's own, leaves it out until the hold is released."
                : "Its package manager updates it again like everything else."}
            </p>
            <ListCallout tone="err" title="Something stands in the way" items={review.plan.blockers ?? []} />
            <ListCallout tone="warn" title="Worth knowing" items={review.plan.cautions ?? []} />
            <div className="section-title">What Housekeeper does</div>
            <StepList steps={review.plan.steps.map((step) => ({ step }))} label="Steps, in order" />
            <RootHelperWarning reason={review.root_helper} />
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
            {submitting ? "Queuing…" : target.hold ? "Hold" : "Release"}
          </button>
        )}
      </div>
    </Modal>
  );
}
