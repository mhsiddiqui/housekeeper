// Small pieces the sidebar, table and drawer share.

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
