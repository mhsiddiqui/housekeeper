// Small pieces the views share.

import {
  Fragment,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { icons } from "./api";
import { IconStore } from "./icons";
import { sentence } from "./changes";
import { sourceColour, tileHue, tileLetter } from "./library";
import type { SourceInfo } from "./types";

/** Every icon the page shows, asked from the backend once per name for the session. */
export const iconStore = new IconStore(icons);

/** The `data:` URI of the icon `name` (an icon-theme name or a path) once found; asks for it when first wanted. */
export function useIcon(name: string | null | undefined): string | undefined {
  useEffect(() => {
    if (name) iconStore.want(name);
  }, [name]);
  return useSyncExternalStore(iconStore.subscribe, () => (name ? iconStore.get(name) : undefined));
}

/** The app's icon when it has one that was found, otherwise a coloured letter tile; decorative either way. */
export function Tile({ name, icon }: { name: string; icon?: string | null }) {
  const url = useIcon(icon);
  if (url) return <img className="app-ico app-img" src={url} alt="" />;
  return (
    <span className="app-ico" aria-hidden="true" style={{ "--hue": tileHue(name) } as CSSProperties}>
      {tileLetter(name)}
    </span>
  );
}

/** A menu entry's icon, small, or nothing until one is found. */
export function SmallIcon({ icon }: { icon: string | null }) {
  const url = useIcon(icon);
  return url ? <img className="small-ico" src={url} alt="" /> : null;
}

/** The source's label in its colour; a label longer than its cell is cut with an ellipsis and keeps its full text as a tooltip. */
export function SourceBadge({ source }: { source: Pick<SourceInfo, "id" | "kind" | "label"> }) {
  return (
    <span className="src" style={{ "--src": sourceColour(source) } as CSSProperties} title={source.label}>
      <span className="dot" />
      <span className="src-label">{source.label}</span>
    </span>
  );
}

export function SourceDot({ source }: { source: Pick<SourceInfo, "id" | "kind"> }) {
  return <span className="dot" style={{ "--src": sourceColour(source) } as CSSProperties} />;
}

/** Text in which `backquoted` parts are code, as sources write their evidence. */
export function CodeSpans({ text }: { text: string }) {
  return (
    <>
      {text.split("`").map((part, index) => (index % 2 === 1 ? <code key={index}>{part}</code> : part))}
    </>
  );
}

/** A path or other text with `/` in it, which may break after each `/` rather than anywhere in a word. */
export function Breakable({ text }: { text: string }) {
  const parts = text.split("/");
  return (
    <>
      {parts.map((part, index) => (
        <Fragment key={index}>
          {part}
          {index < parts.length - 1 && (
            <>
              /<wbr />
            </>
          )}
        </Fragment>
      ))}
    </>
  );
}

/** Whole seconds since it was mounted. */
function useElapsed(): number {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const start = Date.now();
    const timer = setInterval(() => setSeconds(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(timer);
  }, []);
  return seconds;
}

/** After this many seconds, a wait says how long it has lasted, so a slow one does not look stuck. */
const SLOW_AFTER = 4;

/** A spinner and what is being waited for, announced to screen readers; a slow wait also counts its seconds. */
export function Busy({ title, detail }: { title: string; detail?: ReactNode }) {
  const seconds = useElapsed();
  return (
    <div className="busy" role="status">
      <span className="spinner" aria-hidden="true" />
      <div>
        <b>{title}</b>
        {detail && <div className="muted">{detail}</div>}
        {seconds >= SLOW_AFTER && (
          <div className="dim" aria-hidden="true">
            Still working… {seconds} s
          </div>
        )}
      </div>
    </div>
  );
}

/** A callout listing `items` under `title`; nothing when there are none. Items are core's clauses: capitalised, with their `code` set as code. */
export function ListCallout({ tone, title, items }: { tone: "warn" | "err" | "info"; title: ReactNode; items: string[] }) {
  if (items.length === 0) return null;
  return (
    <div className={`callout ${tone}`}>
      <b>{title}</b>
      <ul>
        {items.map((item, index) => (
          <li key={index}>
            <CodeSpans text={sentence(item)} />
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Before Remove or Install: a step needs the root helper, which cannot be reached. The button stays enabled. */
export function RootHelperWarning({ reason }: { reason: string | null }) {
  if (reason === null) return null;
  return (
    <div className="callout warn">
      <b>Warning:</b> This needs administrator rights through Housekeeper's root helper, which is not available here:{" "}
      {reason}. That step will fail.
    </div>
  );
}

const FOCUSABLE = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

interface ModalProps {
  /** The ID of the dialog's title. */
  labelledBy: string;
  describedBy?: string;
  /** Escape, a click beside the dialog, or a close button. */
  onClose: () => void;
  /** While true, Escape and clicks beside it do nothing. */
  busy?: boolean;
  wide?: boolean;
  /** What gets focus when it opens; otherwise the first control. */
  initialFocus?: RefObject<HTMLElement | null>;
  /** Give focus back to what had it when the dialog closes. Off when the caller decides where it goes. */
  restoreFocus?: boolean;
  children: ReactNode;
}

/**
 * A modal dialog: labelled, focus kept inside while it is open and given back when it closes, Escape closes it. The
 * caller makes the rest of the page inert.
 */
export function Modal({ labelledBy, describedBy, onClose, busy, wide, initialFocus, restoreFocus = true, children }: ModalProps) {
  const dialogRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const target = initialFocus?.current ?? dialogRef.current?.querySelector<HTMLElement>(FOCUSABLE) ?? dialogRef.current;
    target?.focus();
    return () => {
      if (restoreFocus && before?.isConnected) before.focus();
    };
    // Only on opening and closing: the caller's props may change while it is open.
  }, []);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!busy) onClose();
      return;
    }
    if (event.key !== "Tab" || !dialogRef.current) return;
    const controls = [...dialogRef.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
    if (controls.length === 0) return;
    const first = controls[0];
    const last = controls[controls.length - 1];
    const outside = !dialogRef.current.contains(document.activeElement);
    if (event.shiftKey && (document.activeElement === first || outside)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (document.activeElement === last || outside)) {
      event.preventDefault();
      first.focus();
    }
  };

  return (
    <div
      className="modal-wrap"
      onClick={(event) => {
        if (event.target === event.currentTarget && !busy) onClose();
      }}
    >
      <div
        ref={dialogRef}
        className={`modal${wide ? " wide" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        aria-describedby={describedBy}
        aria-busy={busy || undefined}
        tabIndex={-1}
        onKeyDown={onKeyDown}
      >
        {children}
      </div>
    </div>
  );
}
