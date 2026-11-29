// The steps of a plan, before or after they ran: the removal review, the file review, Activity and History.

import type { ReactNode } from "react";
import { describeStep, stepOutcomeText } from "./changes";
import { CodeSpans } from "./parts";
import type { Step, StepOutcome } from "./types";

const OUTCOME_MARK: Record<StepOutcome["state"], string> = { done: "✓", failed: "✕", skipped: "–" };

/** Each step in order: who runs it, what it does, its command, and how it went when it ran. */
export function StepList({ steps, label }: { steps: { step: Step; outcome?: StepOutcome }[]; label: string }) {
  if (steps.length === 0) return null;
  return (
    <ol className="steps" aria-label={label}>
      {steps.map(({ step, outcome }, index) => {
        const text = describeStep(step);
        return (
          <li key={index} className={outcome ? `step ${outcome.state}` : "step"}>
            <span className="st" aria-hidden="true">
              {outcome ? OUTCOME_MARK[outcome.state] : index + 1}
            </span>
            <div className="step-body">
              <div>
                <span className={`pill${step.by === "helper" ? " warn" : ""}`}>{text.who}</span> {text.text}
              </div>
              {text.command && <code className="cmd">{text.command}</code>}
              {outcome && <div className="step-outcome">{stepOutcomeText(outcome)}</div>}
            </div>
          </li>
        );
      })}
    </ol>
  );
}

/** What a package manager said the change takes, in a short labelled mono list. */
export function PackageList({ title, packages }: { title: ReactNode; packages: string[] | undefined }) {
  if (!packages || packages.length === 0) return null;
  return (
    <>
      <div className="plan-label">{title}</div>
      <div className="plan-list">
        {packages.map((name) => (
          <div key={name}>{name}</div>
        ))}
      </div>
    </>
  );
}

/** `by` ("`apt-get --simulate remove`"), with its command shown as code, then `what` ("would remove"). */
export function Simulated({ by, what }: { by: string; what: string }) {
  return (
    <>
      <CodeSpans text={by} /> {what}
    </>
  );
}
