import type { CSSProperties, ReactNode } from "react";
import logo from "../src-tauri/icons/icon-small.svg";
import { countBySource, formatSize, sizeBySource, sourceColour, type SourceFilter } from "./library";
import { SourceDot } from "./parts";
import type { Package, SourceInfo, SystemInfo } from "./types";

/** The page's views; the Library is the one with the drawer. */
export type View =
  | "home"
  | "library"
  | "updates"
  | "storage"
  | "cleanup"
  | "startup"
  | "environment"
  | "install"
  | "activity"
  | "history"
  | "settings"
  | "help";

interface Props {
  system: SystemInfo | null;
  /** The packages the visibility rule keeps, in source order. */
  shown: Package[];
  /** Sources in scan order. */
  sources: SourceInfo[];
  sourceOf: (id: string) => SourceInfo;
  filter: SourceFilter;
  /** Picks a source in the Library, which it also shows. */
  onFilter: (filter: SourceFilter) => void;
  view: View;
  onView: (view: View) => void;
  /** Tasks not over yet, for Activity's badge. */
  activeTasks: number;
  /** Updates the last check found, for Updates' badge; `null` before the first check. */
  updates: number | null;
}

export function Sidebar(props: Props) {
  const { system, shown, sources, sourceOf, filter, onFilter, view, onView, activeTasks, updates } = props;
  const library = view === "library";
  const counts = countBySource(shown);
  const sizes = sizeBySource(shown);
  let total = 0;
  for (const bytes of sizes.values()) total += bytes;

  return (
    <aside className="sidebar">
      <div className="brand">
        <img className="logo" src={logo} alt="" />
        Housekeeper
      </div>
      <nav aria-label="Views">
        <NavItem label="Home" current={view === "home"} onClick={() => onView("home")}>
          <path d="M4 11l8-7 8 7" />
          <path d="M6 10v10h12V10" />
          <path d="M10 20v-6h4v6" />
        </NavItem>
        <button
          type="button"
          className={`nav-item${library && filter.kind === "all" ? " active" : ""}`}
          aria-current={library && filter.kind === "all" ? "page" : undefined}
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
            const active = library && filter.kind === "source" && filter.id === source.id;
            return (
              <button
                type="button"
                key={source.id}
                className={`nav-item nav-sub${active ? " active" : ""}`}
                aria-current={active ? "page" : undefined}
                onClick={() => onFilter({ kind: "source", id: source.id })}
              >
                <SourceDot source={source} />
                <span className="lbl" title={source.label}>
                  {source.label}
                </span>
                <span className="count">{counts.get(source.id)}</span>
              </button>
            );
          })}
        <NavItem
          label="Updates"
          current={view === "updates"}
          onClick={() => onView("updates")}
          badge={updates !== null && updates > 0 ? updates : undefined}
          badgeText="available"
        >
          <path d="M12 20V8" />
          <path d="M7 13l5-5 5 5" />
          <path d="M4 4h16" />
        </NavItem>
        <NavItem label="Storage" current={view === "storage"} onClick={() => onView("storage")}>
          <ellipse cx="12" cy="6" rx="8" ry="3" />
          <path d="M4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6" />
          <path d="M4 12v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" />
        </NavItem>
        <NavItem label="Cleanup" current={view === "cleanup"} onClick={() => onView("cleanup")}>
          <path d="M4 7h16" />
          <path d="M9 7V4h6v3" />
          <path d="M6 7l1 13h10l1-13" />
          <path d="M10 11v6M14 11v6" />
        </NavItem>
        <NavItem label="Startup & defaults" current={view === "startup"} onClick={() => onView("startup")}>
          <path d="M12 3v9" />
          <path d="M7.5 6.5a7 7 0 1 0 9 0" />
        </NavItem>
        <NavItem label="Environment" current={view === "environment"} onClick={() => onView("environment")}>
          <path d="M8 4C6 4 5 5 5 7v2c0 1-1 2-2 2 1 0 2 1 2 2v2c0 2 1 3 3 3" />
          <path d="M16 4c2 0 3 1 3 3v2c0 1 1 2 2 2-1 0-2 1-2 2v2c0 2-1 3-3 3" />
        </NavItem>
        <NavItem label="Install from file" current={view === "install"} onClick={() => onView("install")}>
          <path d="M12 3v12" />
          <path d="M7 10l5 5 5-5" />
          <path d="M4 20h16" />
        </NavItem>
        <NavItem
          label="Activity"
          current={view === "activity"}
          onClick={() => onView("activity")}
          badge={activeTasks > 0 ? activeTasks : undefined}
        >
          <path d="M3 12h4l3-8 4 16 3-8h4" />
        </NavItem>
        <NavItem label="History" current={view === "history"} onClick={() => onView("history")}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 7v5l3 2" />
        </NavItem>
        <NavItem label="Settings" current={view === "settings"} onClick={() => onView("settings")}>
          <circle cx="12" cy="12" r="3" />
          <path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1" />
        </NavItem>
        <NavItem label="Help & about" current={view === "help"} onClick={() => onView("help")}>
          <circle cx="12" cy="12" r="9" />
          <path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6v.6" />
          <path d="M12 17h.01" />
        </NavItem>
      </nav>
      {system && (
        <div className="sidebar-foot">
          <div className="name">{system.name}</div>
          <div>{[system.family, system.image_based ? "image-based" : null, system.arch].filter(Boolean).join(" · ")}</div>
          {total > 0 && (
            <div
              className="bar"
              role="img"
              aria-label={`Disk used by source: ${[...sizes]
                .map(([id, bytes]) => `${sourceOf(id).label} ${formatSize(bytes)}`)
                .join(", ")}`}
            >
              {[...sizes].map(([id, bytes]) => (
                <i
                  key={id}
                  title={`${sourceOf(id).label}: ${formatSize(bytes)}`}
                  style={{ width: `${(bytes / total) * 100}%`, "--src": sourceColour(sourceOf(id)) } as CSSProperties}
                />
              ))}
            </div>
          )}
          <div className="dim">{formatSize(total)} in apps' own files</div>
        </div>
      )}
    </aside>
  );
}

function NavItem(props: {
  label: string;
  current: boolean;
  onClick: () => void;
  badge?: number;
  /** What the badge counts, for screen readers: "not finished". */
  badgeText?: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className={`nav-item${props.current ? " active" : ""}`}
      aria-current={props.current ? "page" : undefined}
      onClick={props.onClick}
    >
      <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
        {props.children}
      </svg>
      <span className="lbl">{props.label}</span>
      {props.badge !== undefined && (
        <span className="badge">
          {props.badge}
          <span className="sr-only"> {props.badgeText ?? "not finished"}</span>
        </span>
      )}
    </button>
  );
}
