import { useEffect, useRef, useState, type RefObject, type SubmitEvent } from "react";
import {
  changeEnvironment,
  errorMessage,
  planEnvironmentChange,
  planFix,
  planUndo,
  undo as queueUndo,
} from "./api";
import { changeTitle, isSecret, lineGroups, tilde } from "./environment";
import { Busy, ListCallout, Modal } from "./parts";
import { StepList } from "./Plan";
import type { EnvChange, EnvChangeReview, Reach, Task, UndoChangeReview } from "./types";

/** What the user fills in before a variable, an alias or a PATH folder is planned. */
export type EnvForm =
  | { kind: "variable"; name: string; value: string; reach: Reach | null; named: boolean }
  | { kind: "alias"; name: string; value: string; named: boolean }
  | { kind: "path"; folder: string; end: boolean; reach: Reach | null };

/** What the review is of: a change asked for, one to fill in first, a suggested fix, or undoing a change. */
export type EnvTarget =
  | { kind: "change"; change: EnvChange }
  | { kind: "form"; form: EnvForm }
  | { kind: "fix"; id: string; finding: string }
  | { kind: "undo"; number: number; title: string };

interface Props {
  target: EnvTarget;
  /** Paths in it are shown from `~`. */
  home: string;
  onCancel: () => void;
  onQueued: (task: Task) => void;
}

type Reviewed = { kind: "change"; review: EnvChangeReview } | { kind: "undo"; review: UndoChangeReview };

type Phase =
  | { kind: "form"; form: EnvForm }
  | { kind: "planning" }
  | { kind: "failed"; error: string }
  | { kind: "review"; reviewed: Reviewed };

const REACHES: { value: Reach | null; label: string }[] = [
  { value: null, label: "Where it is set now" },
  { value: "everywhere", label: "Shells and menu apps" },
  { value: "shells", label: "Shells" },
  { value: "menu", label: "Menu apps" },
];

/** The change a filled-in form asks for. */
function changeOf(form: EnvForm): EnvChange {
  switch (form.kind) {
    case "variable": {
      // A secret is for the shells alone: the keyring keeps it, which the menu apps' file cannot read (D65).
      const name = form.name.trim();
      return { kind: "set-variable", name, value: form.value, reach: isSecret(name) ? undefined : (form.reach ?? undefined) };
    }
    case "alias":
      return { kind: "set-alias", name: form.name.trim(), value: form.value };
    case "path":
      return { kind: "add-path", folder: form.folder.trim(), end: form.end, moves: false, reach: form.reach ?? undefined };
  }
}

/** Whether the fields that must be filled are: a name, what an alias runs, a folder. Review waits for them. */
function formReady(form: EnvForm): boolean {
  switch (form.kind) {
    case "variable":
      return form.name.trim() !== "";
    case "alias":
      return form.name.trim() !== "" && form.value.trim() !== "";
    case "path":
      return form.folder.trim() !== "";
  }
}

/** The review of a change to the startup files, a suggested fix, or undoing a change (D63), as `env set` shows it. */
export function EnvModal({ target, home, onCancel, onQueued }: Props) {
  const [phase, setPhase] = useState<Phase>(() =>
    target.kind === "form" ? { kind: "form", form: target.form } : { kind: "planning" },
  );
  const [asked, setAsked] = useState<EnvForm | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const firstFieldRef = useRef<HTMLInputElement>(null);

  const plan = (planned: Promise<Reviewed>) => {
    setPhase({ kind: "planning" });
    planned.then(
      (reviewed) => setPhase({ kind: "review", reviewed }),
      (error: unknown) => setPhase({ kind: "failed", error: errorMessage(error) }),
    );
  };

  useEffect(() => {
    if (target.kind === "change")
      plan(planEnvironmentChange(target.change).then((review) => ({ kind: "change", review })));
    else if (target.kind === "fix") plan(planFix(target.id).then((review) => ({ kind: "change", review })));
    else if (target.kind === "undo") plan(planUndo(target.number).then((review) => ({ kind: "undo", review })));
    // Planned once, when it opens.
  }, []);

  const reviewed = phase.kind === "review" ? phase.reviewed : null;
  const refusal = reviewed ? reviewed.review.refusal : null;

  const submitForm = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (phase.kind !== "form" || !formReady(phase.form)) return;
    setAsked(phase.form);
    plan(planEnvironmentChange(changeOf(phase.form)).then((review) => ({ kind: "change", review })));
  };

  const submit = async () => {
    if (!reviewed) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(
        reviewed.kind === "change"
          ? await changeEnvironment(reviewed.review.review)
          : await queueUndo(reviewed.review.review),
      );
    } catch (error) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  };

  const heading =
    target.kind === "undo"
      ? `Undo change ${target.number}?`
      : phase.kind === "form"
        ? phase.form.kind === "variable"
          ? "Set a variable"
          : phase.form.kind === "alias"
            ? "Set an alias"
            : "Put a folder on PATH"
        : reviewed?.kind === "change"
          ? `${changeTitle(reviewed.review.change)}?`
          : "Change the startup files?";

  return (
    <Modal
      labelledBy="env-title"
      onClose={onCancel}
      busy={submitting}
      wide
      initialFocus={phase.kind === "form" ? firstFieldRef : cancelRef}
    >
      <div className="modal-head">
        <div>
          <h2 id="env-title">{heading}</h2>
          {target.kind === "undo" && <span className="dim">{target.title}</span>}
        </div>
      </div>
      {phase.kind === "form" ? (
        <form id="env-form" className="modal-body env-form" onSubmit={submitForm} noValidate>
          <EnvFields form={phase.form} onForm={(form) => setPhase({ kind: "form", form })} firstFieldRef={firstFieldRef} />
        </form>
      ) : (
        <div className="modal-body">
          {target.kind === "fix" && <p className="note">{target.finding}</p>}
          {phase.kind === "planning" && (
            <Busy title="Planning the change…" detail="Housekeeper reads the startup files; it changes nothing yet." />
          )}
          {phase.kind === "failed" && (
            <div className="callout err" role="alert">
              <b>Housekeeper could not plan it.</b> {phase.error}
            </div>
          )}
          {reviewed?.kind === "change" && <ChangeReview review={reviewed.review} home={home} />}
          {reviewed?.kind === "undo" && <UndoReview review={reviewed.review} />}
          {submitError && (
            <div className="callout err" role="alert">
              <b>It was not queued.</b> {submitError}
            </div>
          )}
        </div>
      )}
      <div className="actions">
        <button type="button" className="btn" ref={cancelRef} onClick={onCancel} disabled={submitting}>
          Cancel
        </button>
        {asked && phase.kind !== "form" && (
          <button
            type="button"
            className="btn"
            onClick={() => setPhase({ kind: "form", form: asked })}
            disabled={submitting || phase.kind === "planning"}
          >
            Back
          </button>
        )}
        {phase.kind === "form" ? (
          <button type="submit" form="env-form" className="btn primary" disabled={!formReady(phase.form)}>
            Review…
          </button>
        ) : (
          reviewed && (
            <button
              type="button"
              className="btn primary"
              onClick={() => void submit()}
              disabled={refusal !== null || submitting}
              title={refusal ?? undefined}
            >
              {submitting ? "Queuing…" : reviewed.kind === "undo" ? "Undo" : "Change"}
            </button>
          )
        )}
      </div>
    </Modal>
  );
}

/** The fields of a variable, an alias or a PATH folder. */
function EnvFields({
  form,
  onForm,
  firstFieldRef,
}: {
  form: EnvForm;
  onForm: (form: EnvForm) => void;
  firstFieldRef: RefObject<HTMLInputElement | null>;
}) {
  const reachChoice = (reach: Reach | null, onReach: (reach: Reach | null) => void) => (
    <fieldset className="field">
      <legend>Who gets it from Housekeeper's own files</legend>
      <div className="segmented">
        {REACHES.map((choice) => (
          <label key={choice.label}>
            <input
              type="radio"
              name="reach"
              checked={reach === choice.value}
              onChange={() => onReach(choice.value)}
            />
            {choice.label}
          </label>
        ))}
      </div>
      <small className="dim">
        "Where it is set now" changes the lines of yours that set it plainly, and uses Housekeeper's file only when none
        does.
      </small>
    </fieldset>
  );

  switch (form.kind) {
    case "variable": {
      const secret = isSecret(form.name.trim());
      return (
        <>
          <label className="field">
            <span>Name</span>
            <input
              ref={firstFieldRef}
              className="text mono"
              value={form.name}
              readOnly={form.named}
              aria-required="true"
              spellCheck={false}
              onChange={(event) => onForm({ ...form, name: event.target.value })}
            />
          </label>
          <label className="field">
            <span>Value</span>
            <input
              ref={form.named ? firstFieldRef : undefined}
              className="text mono"
              type={secret ? "password" : "text"}
              autoComplete="off"
              value={form.value}
              spellCheck={false}
              onChange={(event) => onForm({ ...form, value: event.target.value })}
            />
          </label>
          {secret ? (
            <p className="note dim">
              Its name says it holds a secret, so the value goes into the keyring, never into a file: the shells read it
              from there as each starts. The apps started from the menu cannot get it.
            </p>
          ) : (
            reachChoice(form.reach, (reach) => onForm({ ...form, reach }))
          )}
        </>
      );
    }
    case "alias":
      return (
        <>
          <label className="field">
            <span>Name</span>
            <input
              ref={firstFieldRef}
              className="text mono"
              value={form.name}
              readOnly={form.named}
              aria-required="true"
              spellCheck={false}
              onChange={(event) => onForm({ ...form, name: event.target.value })}
            />
          </label>
          <label className="field">
            <span>Runs</span>
            <input
              ref={form.named ? firstFieldRef : undefined}
              className="text mono"
              value={form.value}
              aria-required="true"
              spellCheck={false}
              placeholder="ls -l"
              onChange={(event) => onForm({ ...form, value: event.target.value })}
            />
          </label>
          <p className="note dim">Shells get it from their startup files; fish gets it as an abbreviation.</p>
        </>
      );
    case "path":
      return (
        <>
          <label className="field">
            <span>Folder</span>
            <input
              ref={firstFieldRef}
              className="text mono"
              value={form.folder}
              aria-required="true"
              spellCheck={false}
              placeholder="/home/you/tools/bin"
              onChange={(event) => onForm({ ...form, folder: event.target.value })}
            />
          </label>
          <fieldset className="field">
            <legend>Where</legend>
            <div className="segmented">
              <label>
                <input type="radio" name="end" checked={!form.end} onChange={() => onForm({ ...form, end: false })} />
                At the front (wins)
              </label>
              <label>
                <input type="radio" name="end" checked={form.end} onChange={() => onForm({ ...form, end: true })} />
                At the end
              </label>
            </div>
          </fieldset>
          {reachChoice(form.reach, (reach) => onForm({ ...form, reach }))}
        </>
      );
  }
}

/** The lines a change writes, changes or takes out, file by file, then the plan. */
function ChangeReview({ review, home }: { review: EnvChangeReview; home: string }) {
  return (
    <>
      <ListCallout tone="err" title="Something stands in the way" items={review.blockers} />
      {review.lines.length > 0 && (
        <>
          <div className="section-title">What the files will say</div>
          {lineGroups(review.lines).map((group, index) => (
            <div className="env-diff" key={`${group.file}:${group.line ?? "whole"}:${index}`}>
              <div className="env-diff-file mono">
                {tilde(group.file, home)}
                {group.line !== undefined && `:${group.line}`}
              </div>
              {group.changes.map((change, at) => (
                <div key={at}>
                  {change.old !== undefined && <div className="env-del mono">- {change.old}</div>}
                  {change.new !== undefined && <div className="env-add mono">+ {change.new}</div>}
                </div>
              ))}
            </div>
          ))}
        </>
      )}
      <ListCallout tone="warn" title="Worth knowing" items={review.cautions} />
      <div className="section-title">What Housekeeper does</div>
      <StepList steps={review.steps.map((step) => ({ step }))} label="Steps, in order" />
      {review.steps.some(({ action }) =>
        ["replace-file", "edit-line", "append-text", "restore-file"].includes(action.kind),
      ) && (
        <p className="note dim">Each step that changes a file keeps a copy of it first, so Activity can undo the change.</p>
      )}
    </>
  );
}

/** Putting back the copies a change kept, the last file it changed first. */
function UndoReview({ review }: { review: UndoChangeReview }) {
  return (
    <>
      <p className="note muted">
        Puts back the copies of the files this change changed, kept just before it changed them. Each file is copied
        again first, so undoing this undo puts the change back.
      </p>
      <ListCallout tone="err" title="Something stands in the way" items={review.blockers} />
      <div className="section-title">What Housekeeper does</div>
      <StepList steps={review.steps.map((step) => ({ step }))} label="Steps, in order" />
    </>
  );
}
