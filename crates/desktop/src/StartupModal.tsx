import { useEffect, useRef, useState } from "react";
import { changeDefault, changeStartup, errorMessage, planDefault, planStartup } from "./api";
import { Busy, ListCallout, Modal } from "./parts";
import { StepList } from "./Plan";
import { SAFETY_TEXT, defaultHowText, modalTitle, startupHowText } from "./startup";
import type { StartupTarget } from "./StartupView";
import type { DefaultChangeReview, StartupChangeReview, Task } from "./types";

interface Props {
  target: StartupTarget;
  onCancel: () => void;
  onQueued: (task: Task) => void;
}

type Review = StartupChangeReview | DefaultChangeReview;
type Phase = { kind: "planning" } | { kind: "failed"; error: string } | { kind: "review"; review: Review };

/** The review of turning an entry that starts at login on or off, or of choosing the app for a type. */
export function StartupModal({ target, onCancel, onQueued }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "planning" });
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    const planning: Promise<Review> =
      target.kind === "startup"
        ? planStartup(target.entry.id, target.enable)
        : planDefault(target.entry.mime, target.appId);
    planning.then(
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
  const blocked = review !== null && (review.refusal !== null || review.blockers.length > 0);
  const submit = async () => {
    if (!review) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(target.kind === "startup" ? await changeStartup(review.review) : await changeDefault(review.review));
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  const confirm = target.kind === "default" ? "Change" : target.enable ? "Turn on" : "Turn off";
  const sentences =
    target.kind === "startup"
      ? [startupHowText(target.entry.from)]
      : defaultHowText(review && "now" in review ? review.now : null);

  return (
    <Modal labelledBy="startup-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef} restoreFocus={false}>
      <div className="modal-head">
        <div>
          <h2 id="startup-title">{modalTitle(target)}</h2>
          <span className="dim mono">{target.kind === "startup" ? target.entry.id : target.entry.mime}</span>
        </div>
      </div>
      <div className="modal-body">
        {phase.kind === "planning" && <Busy title="Planning the change…" />}
        {phase.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>Housekeeper could not plan the change.</b> {phase.error}
          </div>
        )}
        {review && (
          <>
            <div className="su-modal-sentences">
              {sentences.map((sentence) => (
                <p key={sentence} className="note muted">
                  {sentence}
                </p>
              ))}
              <p className="note muted">{SAFETY_TEXT}</p>
            </div>
            <ListCallout tone="warn" title="Something stands in the way" items={review.blockers} />
            <ListCallout tone="info" title="Worth knowing" items={review.cautions} />
            <div className="section-title">What Housekeeper does</div>
            <StepList steps={review.steps.map((step) => ({ step }))} label="Steps, in order" />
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
            disabled={blocked || submitting}
            title={review.refusal ?? undefined}
          >
            {submitting ? "Queuing…" : confirm}
          </button>
        )}
      </div>
    </Modal>
  );
}
