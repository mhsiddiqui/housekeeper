// Small pieces the views share.

import type { ReactNode } from "react";
import { sourceColour, tileHue, tileLetter } from "./library";
import type { SourceInfo } from "./types";

/** The coloured letter tile standing in for an app icon. */
export function Tile({ name }: { name: string }) {
  const hue = tileHue(name);
  const background = `linear-gradient(135deg, hsl(${hue} 55% 45%), hsl(${(hue + 40) % 360} 60% 35%))`;
  return (
    <span className="app-ico" aria-hidden="true" style={{ background }}>
      {tileLetter(name)}
    </span>
  );
}

export function SourceBadge({ source }: { source: Pick<SourceInfo, "id" | "kind" | "label"> }) {
  const colour = sourceColour(source);
  return (
    <span className="src" style={{ color: colour, borderColor: colour }}>
      <span className="dot" style={{ background: colour }} />
      {source.label}
    </span>
  );
}

export function SourceDot({ source }: { source: Pick<SourceInfo, "id" | "kind"> }) {
  return <span className="dot" style={{ background: sourceColour(source) }} />;
}

/** Text in which `backquoted` parts are code, as sources write their evidence. */
export function CodeSpans({ text }: { text: string }) {
  return (
    <>
      {text.split("`").map((part, index) => (index % 2 === 1 ? <code key={index}>{part}</code> : part))}
    </>
  );
}

/** A spinner and what is being waited for, announced to screen readers. */
export function Busy({ title, detail }: { title: string; detail?: ReactNode }) {
  return (
    <div className="busy" role="status">
      <span className="spinner" aria-hidden="true" />
      <div>
        <b>{title}</b>
        {detail && <div className="muted">{detail}</div>}
      </div>
    </div>
  );
}

/** A callout listing `items` under `title`; nothing when there are none. */
export function ListCallout({ tone, title, items }: { tone: "warn" | "err" | "info"; title: string; items: string[] }) {
  if (items.length === 0) return null;
  return (
    <div className={`callout ${tone}`}>
      <b>{title}</b>
      <ul>
        {items.map((item, index) => (
          <li key={index}>{item}</li>
        ))}
      </ul>
    </div>
  );
}
