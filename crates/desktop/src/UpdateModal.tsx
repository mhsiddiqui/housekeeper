import { useEffect, useRef, useState } from "react";
import { errorMessage, planUpdates, update as queueUpdates } from "./api";
import { listText } from "./changes";
import { Busy, CodeSpans, ListCallout, Modal, RootHelperWarning, SourceBadge } from "./parts";
import { PackageList, Simulated, StepList } from "./Plan";
import { changeText, versionText } from "./updates";
import type { SourcePlan, Task, UpdateCheck, UpdatesReview } from "./types";

/** Which updates to plan, and the removals the user allowed after the root helper named them. */
export interface UpdateTarget {
  /** `source:id` keys, or `null` for every update "Update all" takes. */
  items: string[] | null;
  allowRemovals: string[];
}

interface Props {
  target: UpdateTarget;
  onCancel: () => void;
  /** The updates were queued: one change per source. */
  onQueued: (tasks: Task[]) => void;
  /** Planning checked afresh; the Updates view shows this check from now on. */
  onChecked: (check: UpdateCheck) => void;
}

type Phase = { kind: "planning" } | { kind: "failed"; error: string } | { kind: "review"; review: UpdatesReview };

/** The update review (D58, D59): each source's plan by its own tool's rules, and Update to queue them all. */
export function UpdateModal({ target, onCancel, onQueued, onChecked }: Props) {
  const { items } = target;
  const [phase, setPhase] = useState<Phase>({ kind: "planning" });
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    planUpdates(target.items, target.allowRemovals).then(
      (review) => {
        onChecked(review.check);
        if (current) setPhase({ kind: "review", review });
      },
      (error: unknown) => {
        if (current) setPhase({ kind: "failed", error: errorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
    // Planned once when it opens; `onChecked` is the caller's and may change while it is open.
  }, [target]);

  const review = phase.kind === "review" ? phase.review : null;
  const count = review ? review.plans.reduce((sum, planned) => sum + planned.plan.updates.length, 0) : 0;
  const submit = async () => {
    if (!review) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(await queueUpdates(review.review));
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  return (
    <Modal labelledBy="update-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef}>
      <div className="modal-head">
        <span className="app-ico" aria-hidden="true">
          ↑
        </span>
        <div>
          <h2 id="update-title">
            {items === null ? "Update all?" : `Update ${items.length === 1 ? "this item" : `${items.length} items`}?`}
          </h2>
          {review && (
            <span className="dim">
              {count} update{count === 1 ? "" : "s"} from {listText(review.plans.map((planned) => planned.label))}
            </span>
          )}
        </div>
      </div>
      <div className="modal-body">
        {phase.kind === "planning" && (
          <Busy
            title="Checking and planning…"
            detail="Housekeeper checks for updates again and asks each package manager what they would take."
          />
        )}
        {phase.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>Housekeeper could not plan the updates.</b> {phase.error}
          </div>
        )}
        {review && (
          <>
            {review.refusal && (
              <div className="callout err">
                <b>They cannot be installed.</b> {review.refusal}
              </div>
            )}
            <ListCallout tone="warn" title="Worth knowing" items={review.warnings ?? []} />
            {review.plans.map((planned) => (
              <PlanSection key={planned.id} planned={planned} />
            ))}
            <RootHelperWarning reason={review.root_helper} />
          </>
        )}
        {submitError && (
          <div className="callout err" role="alert">
            <b>They were not queued.</b> {submitError}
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
            {submitting ? "Queuing…" : `Install ${count} update${count === 1 ? "" : "s"}`}
          </button>
        )}
      </div>
    </Modal>
  );
}

/** One source's plan: its updates, its steps, what its tool says they take, and what to know. */
function PlanSection({ planned }: { planned: SourcePlan }) {
  const { plan } = planned;
  const simulation = plan.simulation;
  return (
    <section className="update-plan" aria-label={planned.label}>
      <div className="section-title">
        <SourceBadge source={planned} />
      </div>
      <ul className="update-list">
        {plan.updates.map((update) => (
          <li key={update.id}>
            <b>{update.name}</b> <span className="mono">{versionText(update.installed, update.version)}</span>
            {update.security && <span className="pill warn">security fix</span>}
          </li>
        ))}
      </ul>
      <ListCallout tone="err" title="Something stands in the way" items={plan.blockers ?? []} />
      <StepList steps={plan.steps.map((step) => ({ step }))} label={`Steps for ${planned.label}, in order`} />
      {(plan.installs ?? []).map((after) => (
        <div className="callout info" key={after.file}>
          Then <span className="mono">{after.file}</span> is installed in place of{" "}
          <span className="mono">{after.replacing}</span>: its install plan is shown once the download is done, and the file is removed once it is installed.
        </div>
      ))}
      {simulation && (
        <>
          <PackageList
            title={<Simulated by={simulation.by} what="would update" />}
            packages={simulation.upgrades?.map(changeText)}
          />
          <PackageList
            title={<Simulated by={simulation.by} what="would also install" />}
            packages={simulation.installs?.map(changeText)}
          />
          <PackageList title={<Simulated by={simulation.by} what="would remove" />} packages={simulation.removes} />
          <ListCallout
            tone="err"
            title={<Simulated by={simulation.by} what="refuses" />}
            items={simulation.refused ?? []}
          />
        </>
      )}
      {(plan.cautions ?? []).map((caution, index) => (
        <div className="callout warn" key={index}>
          <CodeSpans text={caution} />
        </div>
      ))}
      {plan.restart && <div className="callout info">Takes effect after a restart.</div>}
    </section>
  );
}
