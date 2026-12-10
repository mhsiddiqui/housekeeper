import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { chooseFile, errorMessage, inspectDownload, inspectFile, install, onDragDrop } from "./api";
import { fitText, sentence } from "./changes";
import { Busy, CodeSpans, ListCallout, Modal, RootHelperWarning, SourceBadge, Tile } from "./parts";
import { PackageList, Simulated, StepList } from "./Plan";
import type { FileReview, Task } from "./types";

type Phase =
  | { kind: "choose" }
  | { kind: "reading"; path: string }
  | { kind: "review"; review: FileReview };

/** Install from file: drop an installer or choose one from anywhere, read its review, and queue the install. */
export function Install({
  onQueued,
  opened,
  onOpenedTaken,
}: {
  onQueued: (task: Task) => void;
  /** An installer the desktop asked the app to open; it is reviewed once, then `onOpenedTaken` says it was. */
  opened: { path: string } | null;
  onOpenedTaken: () => void;
}) {
  const [phase, setPhase] = useState<Phase>({ kind: "choose" });
  const [inspectError, setInspectError] = useState<{ path: string; error: string } | null>(null);
  const [chooseError, setChooseError] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const reading = useRef(false);
  const headingRef = useRef<HTMLHeadingElement>(null);

  const inspect = useCallback(async (path: string) => {
    if (reading.current) return;
    reading.current = true;
    setPhase({ kind: "reading", path });
    setInspectError(null);
    setSubmitError(null);
    try {
      setPhase({ kind: "review", review: await inspectFile(path) });
    } catch (error) {
      setInspectError({ path, error: errorMessage(error) });
      setPhase({ kind: "choose" });
    } finally {
      reading.current = false;
    }
  }, []);

  // The desktop's own file chooser, opened by the backend; a file chosen there is read like a dropped one.
  const choose = async () => {
    setChoosing(true);
    setChooseError(null);
    try {
      const path = await chooseFile("installer");
      if (path !== null) await inspect(path);
    } catch (error) {
      setChooseError(errorMessage(error));
    } finally {
      setChoosing(false);
    }
  };

  // A file the desktop opened with Housekeeper ("Open with") is read like a dropped one.
  useEffect(() => {
    if (opened === null) return;
    onOpenedTaken();
    void inspect(opened.path);
  }, [opened, onOpenedTaken, inspect]);

  // A file dropped anywhere on the window while this view shows; only the first of several is read.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let current = true;
    onDragDrop((event) => {
      if (event.type === "enter" || event.type === "over") setDragging(true);
      else if (event.type === "leave") setDragging(false);
      else {
        setDragging(false);
        if (event.paths.length > 0) void inspect(event.paths[0]);
      }
    }).then((stop) => {
      if (current) unlisten = stop;
      else stop();
    });
    return () => {
      current = false;
      unlisten?.();
    };
  }, [inspect]);

  // Move focus to the review's heading when it appears, so keyboard and screen reader users land on it.
  const reviewNumber = phase.kind === "review" ? phase.review.review : null;
  useEffect(() => {
    if (reviewNumber !== null) headingRef.current?.focus();
  }, [reviewNumber]);

  const submit = async (review: FileReview) => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(await install(review.review));
      setPhase({ kind: "choose" });
    } catch (error) {
      setSubmitError(errorMessage(error));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <>
      <h1>Install from file</h1>
      <p className="sub">Drop a downloaded installer here, or choose one from anywhere on this computer.</p>
      {phase.kind === "reading" && (
        <div className="card">
          <Busy
            title="Reading the file…"
            detail={
              <>
                <span className="mono">{phase.path}</span>
                <div>It is read whole to take its checksum, so a large file takes a while.</div>
              </>
            }
          />
        </div>
      )}
      {phase.kind === "review" && (
        <ReviewCard
          review={phase.review}
          headingRef={headingRef}
          submitting={submitting}
          error={submitError}
          onInstall={() => void submit(phase.review)}
          onBack={() => setPhase({ kind: "choose" })}
        />
      )}
      {phase.kind === "choose" && (
        <>
          <div className={`dropzone${dragging ? " drag" : ""}`}>
            <div className="big" aria-hidden="true">
              ⇣
            </div>
            <h2>{dragging ? "Let go to read it" : "Drop an installer here"}</h2>
            <div className="muted">
              Housekeeper reads it and shows what installing it would do. Nothing changes until you choose Install.
            </div>
            <div className="dropzone-or">
              <span className="muted">or</span>
              <button type="button" className="btn primary" onClick={() => void choose()} disabled={choosing}>
                {choosing ? "Choosing…" : "Choose a file…"}
              </button>
            </div>
          </div>
          {chooseError && (
            <div className="callout err" role="alert">
              <b>The file chooser could not be opened.</b> {chooseError}
            </div>
          )}
          {inspectError && (
            <div className="callout err" role="alert">
              <b>Housekeeper could not read {inspectError.path}.</b> {inspectError.error}
            </div>
          )}
        </>
      )}
    </>
  );
}

/** Which file of which finished update to install: its install review, shown before anything is installed (D61). */
export interface DownloadTarget {
  task: number;
  index: number;
  file: string;
}

/** The install review of a new build an update downloaded, which replaces the copy it updates. */
export function DownloadModal(props: { target: DownloadTarget; onCancel: () => void; onQueued: (task: Task) => void }) {
  const { target, onCancel, onQueued } = props;
  const [phase, setPhase] = useState<Phase>({ kind: "reading", path: target.file });
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let current = true;
    inspectDownload(target.task, target.index).then(
      (review) => {
        if (current) setPhase({ kind: "review", review });
      },
      (failure: unknown) => {
        if (current) setError(errorMessage(failure));
      },
    );
    return () => {
      current = false;
    };
  }, [target]);

  const submit = async (review: FileReview) => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      onQueued(await install(review.review));
    } catch (failure) {
      setSubmitError(errorMessage(failure));
      setSubmitting(false);
    }
  };

  return (
    <Modal labelledBy="download-title" onClose={onCancel} busy={submitting} wide>
      <div className="modal-body">
        <h2 id="download-title" className="sr-only">
          Install the new build
        </h2>
        {phase.kind === "reading" && !error && (
          <Busy
            title="Reading the new build…"
            detail={
              <>
                <span className="mono">{target.file}</span>
                <div>It is read whole to take its checksum, so a large file takes a while.</div>
              </>
            }
          />
        )}
        {error && (
          <>
            <div className="callout err" role="alert">
              <b>Housekeeper could not read {target.file}.</b> {error}
            </div>
            <div className="actions">
              <button type="button" className="btn" onClick={onCancel}>
                Close
              </button>
            </div>
          </>
        )}
        {phase.kind === "review" && (
          <ReviewCard
            review={phase.review}
            headingRef={headingRef}
            submitting={submitting}
            error={submitError}
            onInstall={() => void submit(phase.review)}
            onBack={onCancel}
            backLabel="Not now"
          />
        )}
      </div>
    </Modal>
  );
}

interface CardProps {
  review: FileReview;
  headingRef: RefObject<HTMLHeadingElement | null>;
  submitting: boolean;
  error: string | null;
  onInstall: () => void;
  onBack: () => void;
  /** What the button that leaves the review says. */
  backLabel?: string;
}

function ReviewCard({ review, headingRef, submitting, error, onInstall, onBack, backLabel }: CardProps) {
  const { inspection } = review;
  const pkg = inspection.package;
  const plan = inspection.install;
  const fits = inspection.fit.kind === "fits";
  // The version installed already: installing it again changes nothing, so it is not the way on (core says so below).
  const same = plan?.replaces !== undefined && plan.replaces === pkg?.version;
  const rows: [string, ReactNode, boolean?][] = [
    [
      "Format",
      <>
        {inspection.format.title}
        {inspection.evidence && (
          <span className="dim">
            {" · "}
            <CodeSpans text={inspection.evidence} />
          </span>
        )}
      </>,
    ],
    ["Source", inspection.source?.label ?? null],
    ["Package", pkg?.name ?? null, true],
    ["Version", pkg?.version ?? null, true],
    ["Processor", pkg?.arch ?? null],
    ["Origin", pkg?.origin ?? null],
    ["File", inspection.path, true],
    ["SHA-256", inspection.sha256, true],
    ["Fit", <span className={fits ? "ok-text" : "warn-text"}>{fitText(inspection.fit)}</span>],
  ];

  return (
    <div className="card">
      <div className="plan-head">
        <Tile name={review.title} />
        <div>
          <h2 ref={headingRef} tabIndex={-1}>
            {review.title}
            {pkg?.version && <span className="ver"> {pkg.version}</span>}
          </h2>
          {inspection.source && <SourceBadge source={inspection.source} />}
        </div>
      </div>
      <dl className="kv">
        {rows
          .filter(([, value]) => value !== null && value !== "")
          .map(([term, value, mono]) => (
            <Fragment key={term}>
              <dt>{term}</dt>
              <dd className={mono ? "mono selectable" : undefined}>{value}</dd>
            </Fragment>
          ))}
      </dl>
      {review.refusal && (
        <div className="callout err">
          <b>It cannot be installed.</b> {review.refusal}
        </div>
      )}
      <ListCallout tone="err" title="Something stands in the way" items={plan?.blockers ?? []} />
      {plan && (
        <>
          <div className="section-title">How it is installed</div>
          {plan.replaces && !same && <div className="callout info">Replaces version {plan.replaces} installed now.</div>}
          <StepList steps={plan.steps.map((step) => ({ step }))} label="Steps, in order" />
          {plan.simulation && (
            <>
              <PackageList
                title={<Simulated by={plan.simulation.by} what="would install" />}
                packages={plan.simulation.installs}
              />
              <PackageList title="Needed from your repositories" packages={plan.simulation.needs} />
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
          {(plan.cautions ?? []).map((caution, index) => (
            <div className="callout warn" key={index}>
              <CodeSpans text={sentence(caution)} />
            </div>
          ))}
          {plan.restart && <div className="callout info">Takes effect after a restart.</div>}
        </>
      )}
      <ListCallout tone="warn" title="Worth knowing" items={inspection.warnings} />
      <RootHelperWarning reason={review.root_helper} />
      {error && (
        <div className="callout err" role="alert">
          <b>It was not queued.</b> {error}
        </div>
      )}
      <div className="actions">
        <button type="button" className="btn" onClick={onBack} disabled={submitting}>
          {backLabel ?? "Choose another file"}
        </button>
        <button
          type="button"
          className={`btn${same ? "" : " primary"}`}
          onClick={onInstall}
          disabled={review.refusal !== null || submitting}
          title={review.refusal ?? (same ? "This version is installed already" : undefined)}
        >
          {submitting ? "Queuing…" : same ? "Install again" : "Install"}
        </button>
      </div>
    </div>
  );
}
