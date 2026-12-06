import { useEffect, useRef, useState } from "react";
import { errorMessage, planRemoval, remove } from "./api";
import { filesText, LEFTOVER_KIND_TEXT, leftoverSize, lineText, listText, TIER_TEXT } from "./changes";
import { displayName, packageIcon, packageKey } from "./library";
import { Busy, ListCallout, Modal, RootHelperWarning, SourceBadge, Tile } from "./parts";
import { PackageList, Simulated, StepList } from "./Plan";
import type { Package, RemovalReview, SourceInfo, Task } from "./types";

/** How many of the items that need it are named before "and N more". */
const NEEDED_BY_SHOWN = 12;

interface Props {
  /** The item to remove, `source:id`. */
  itemKey: string;
  /** The item as the Library knows it, for the title while the plan is made. */
  pkg: Package | undefined;
  sourceOf: (id: string) => SourceInfo;
  onCancel: () => void;
  onQueued: (task: Task) => void;
}

type Phase = { kind: "planning" } | { kind: "failed"; error: string } | { kind: "review"; review: RemovalReview };

/** The removal review: what Housekeeper would do, and Remove to queue it. */
export function RemoveModal({ itemKey, pkg, sourceOf, onCancel, onQueued }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "planning" });
  const [ticked, setTicked] = useState<Set<number>>(new Set());
  const [tickedLines, setTickedLines] = useState<Set<number>>(new Set());
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let current = true;
    planRemoval(itemKey).then(
      (review) => {
        if (!current) return;
        setPhase({ kind: "review", review });
        setTicked(new Set(review.preselected));
        setTickedLines(new Set(review.preselected_lines));
      },
      (error: unknown) => {
        if (current) setPhase({ kind: "failed", error: errorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [itemKey]);

  const review = phase.kind === "review" ? phase.review : null;
  const title = review ? displayName(review.package) : pkg ? displayName(pkg) : itemKey;
  const icon = review ? packageIcon(review.package) : pkg ? packageIcon(pkg) : null;
  const source = review ? review.source : pkg ? sourceOf(pkg.source) : null;

  const submit = async () => {
    if (!review) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      const folders = [...ticked].sort((a, b) => a - b);
      const lines = [...tickedLines].sort((a, b) => a - b);
      onQueued(await remove(review.review, folders, lines));
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  // Where focus goes after it closes is the caller's: the drawer may close with it.
  return (
    <Modal labelledBy="remove-title" onClose={onCancel} busy={submitting} wide initialFocus={cancelRef} restoreFocus={false}>
      <div className="modal-head">
        <Tile name={title} icon={icon} />
        <div>
          <h2 id="remove-title">Remove {title}?</h2>
          {source && <SourceBadge source={source} />}
        </div>
      </div>
      <div className="modal-body">
        {phase.kind === "planning" && (
          <Busy
            title="Planning the removal…"
            detail="Housekeeper checks with the package manager what it would take."
          />
        )}
        {phase.kind === "failed" && (
          <div className="callout err" role="alert">
            <b>Housekeeper could not plan the removal.</b> {phase.error}
          </div>
        )}
        {review && (
          <ReviewBody
            review={review}
            ticked={ticked}
            onTick={(index, on) => setTicked((previous) => toggled(previous, index, on))}
            tickedLines={tickedLines}
            onTickLine={(index, on) => setTickedLines((previous) => toggled(previous, index, on))}
            disabled={submitting}
          />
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
            className="btn danger"
            onClick={() => void submit()}
            disabled={review.refusal !== null || submitting}
            title={review.refusal ?? undefined}
          >
            {submitting ? "Queuing…" : "Remove"}
          </button>
        )}
      </div>
    </Modal>
  );
}

/** `set` with `index` in it or not. */
function toggled(set: Set<number>, index: number, on: boolean): Set<number> {
  const next = new Set(set);
  if (on) next.add(index);
  else next.delete(index);
  return next;
}

interface BodyProps {
  review: RemovalReview;
  ticked: Set<number>;
  onTick: (index: number, on: boolean) => void;
  tickedLines: Set<number>;
  onTickLine: (index: number, on: boolean) => void;
  disabled: boolean;
}

function ReviewBody({ review, ticked, onTick, tickedLines, onTickLine, disabled }: BodyProps) {
  const plan = review.removal;
  const neededBy = review.needed_by ?? [];
  const { folders, shell_lines: shellLines } = review.leftovers;
  const neededNames = neededBy.slice(0, NEEDED_BY_SHOWN).map((other) => `${displayName(other)} (${packageKey(other)})`);
  if (neededBy.length > NEEDED_BY_SHOWN) neededNames.push(`${neededBy.length - NEEDED_BY_SHOWN} more`);

  return (
    <>
      {review.refusal && (
        <div className="callout err">
          <b>It cannot be removed.</b> {review.refusal}
        </div>
      )}
      <ListCallout tone="err" title="Something stands in the way" items={plan?.blockers ?? []} />
      {neededBy.length > 0 && (
        <div className="callout warn">
          <b>Needed by:</b> {listText(neededNames)}
        </div>
      )}
      {plan && (
        <>
          <div className="section-title">How it is removed</div>
          <div className="method">
            <b>{TIER_TEXT[plan.tier]}</b>
          </div>
          <StepList steps={plan.steps.map((step) => ({ step }))} label="Steps, in order" />
          {plan.simulation && (
            <>
              <PackageList
                title={<Simulated by={plan.simulation.by} what="would remove" />}
                packages={plan.simulation.removes}
              />
              <ListCallout
                tone="err"
                title={<Simulated by={plan.simulation.by} what="refuses" />}
                items={plan.simulation.refused ?? []}
              />
            </>
          )}
          {plan.restart && <div className="callout info">Takes effect after a restart.</div>}
        </>
      )}
      {review.files && (
        <>
          <div className="section-title">Its files</div>
          <div className="muted">{filesText(review.files)}</div>
        </>
      )}
      {folders.length > 0 && (
        <>
          <div className="section-title">Folders it leaves behind</div>
          <div className="dim note">Ticked folders go to the Trash with it; the others stay.</div>
          {folders.map((folder, index) => {
            const notes = [`${LEFTOVER_KIND_TEXT[folder.kind]}, ${leftoverSize(folder)}`];
            if (folder.also_used_by && folder.also_used_by.length > 0)
              notes.push(`${listText(folder.also_used_by)} may still use it`);
            if (folder.unseen_copies)
              notes.push("copies in projects or virtual environments Housekeeper does not read may still use it");
            return (
              <label className="check" key={folder.path}>
                <input
                  type="checkbox"
                  checked={ticked.has(index)}
                  disabled={disabled}
                  onChange={(event) => onTick(index, event.target.checked)}
                />
                <span>
                  <span className="mono">{folder.path}</span>
                  <small>{notes.join("; ")}</small>
                </span>
              </label>
            );
          })}
        </>
      )}
      {shellLines.length > 0 && (
        <>
          <div className="section-title">Lines in shell startup files</div>
          <div className="dim note">
            Ticked lines come out with it, each file copied first to Housekeeper's backups; the others stay.
          </div>
          {shellLines.map((line, index) => (
            <label className="check" key={`${line.file}:${line.line}`}>
              <input
                type="checkbox"
                checked={tickedLines.has(index)}
                disabled={disabled || line.stays !== undefined}
                onChange={(event) => onTickLine(index, event.target.checked)}
              />
              <span>
                <span className="mono">{line.text}</span>
                <small>
                  {line.file}:{line.line}; {lineText(line)}
                </small>
              </span>
            </label>
          ))}
        </>
      )}
      <ListCallout tone="warn" title="Worth knowing" items={review.warnings} />
      <RootHelperWarning reason={review.root_helper} />
    </>
  );
}
