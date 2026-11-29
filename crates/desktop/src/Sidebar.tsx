import logo from "../src-tauri/icons/icon-small.svg";
import { formatSize, sizeBySource, sourceColour, type SourceFilter } from "./library";
import { SourceDot } from "./parts";
import type { Package, SourceInfo, SystemInfo } from "./types";

interface Props {
  system: SystemInfo | null;
  /** The packages the visibility rule keeps, in source order. */
  shown: Package[];
  /** Sources in scan order. */
  sources: SourceInfo[];
  sourceOf: (id: string) => SourceInfo;
  filter: SourceFilter;
  onFilter: (filter: SourceFilter) => void;
}

export function Sidebar({ system, shown, sources, sourceOf, filter, onFilter }: Props) {
  const counts = new Map<string, number>();
  for (const pkg of shown) counts.set(pkg.source, (counts.get(pkg.source) ?? 0) + 1);
  const sizes = sizeBySource(shown);
  let total = 0;
  for (const bytes of sizes.values()) total += bytes;

  return (
    <aside className="sidebar">
      <div className="brand">
        <img className="logo" src={logo} alt="" />
        Housekeeper
      </div>
      <nav aria-label="Library">
        <button
          type="button"
          className={`nav-item${filter.kind === "all" ? " active" : ""}`}
          aria-current={filter.kind === "all" ? "page" : undefined}
          onClick={() => onFilter({ kind: "all" })}
        >
          <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M21 8l-9-5-9 5 9 5 9-5z" />
            <path d="M3 8v8l9 5 9-5V8" />
            <path d="M12 13v8" />
          </svg>
          <span className="lbl">Installed</span>
          {system && <span className="count">{shown.length}</span>}
        </button>
        {sources
          .filter((source) => counts.has(source.id))
          .map((source) => {
            const active = filter.kind === "source" && filter.id === source.id;
            return (
              <button
                type="button"
                key={source.id}
                className={`nav-item nav-sub${active ? " active" : ""}`}
                aria-current={active ? "page" : undefined}
                onClick={() => onFilter({ kind: "source", id: source.id })}
              >
                <SourceDot source={source} />
                <span className="lbl">{source.label}</span>
                <span className="count">{counts.get(source.id)}</span>
              </button>
            );
          })}
      </nav>
      {system && (
        <div className="sidebar-foot">
          <div className="name">{system.name}</div>
          <div>{[system.family, system.image_based ? "image-based" : null, system.arch].filter(Boolean).join(" · ")}</div>
          {total > 0 && (
            <div className="bar">
              {[...sizes].map(([id, bytes]) => (
                <i
                  key={id}
                  title={`${sourceOf(id).label}: ${formatSize(bytes)}`}
                  style={{ width: `${(bytes / total) * 100}%`, background: sourceColour(sourceOf(id)) }}
                />
              ))}
            </div>
          )}
          <div className="dim">{formatSize(total)} used by apps</div>
        </div>
      )}
    </aside>
  );
}
