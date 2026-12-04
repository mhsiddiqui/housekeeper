import { useRef } from "react";
import { Busy, Modal, SourceDot } from "./parts";
import type { Theme } from "./settings";
import { RootHelperStatus, ThemeChoice } from "./Settings";
import type { About } from "./types";

interface SetupProps {
  about: About | null;
  aboutError: string | null;
  theme: Theme;
  onTheme: (theme: Theme) => void;
  /** "Get started", Escape or close: setup counts as done either way. */
  onDone: () => void;
}

/** First-run setup: what Housekeeper does, what it found here, and the theme. The first scan runs beneath it. */
export function SetupDialog({ about, aboutError, theme, onTheme, onDone }: SetupProps) {
  const startRef = useRef<HTMLButtonElement>(null);
  return (
    <Modal labelledBy="setup-title" describedBy="setup-intro" onClose={onDone} initialFocus={startRef}>
      <div className="modal-head">
        <div>
          <h2 id="setup-title">Welcome to Housekeeper</h2>
        </div>
        <button type="button" className="close-x" onClick={onDone} aria-label="Close">
          ✕
        </button>
      </div>
      <div className="modal-body">
        <div id="setup-intro">
          <ul className="facts">
            <li>It shows everything installed on this computer, however it got here.</li>
            <li>It removes and installs things the way each installer intended.</li>
            <li>Nothing changes until you have reviewed it and confirmed.</li>
          </ul>
        </div>
        {aboutError && (
          <div className="callout err">
            <b>Housekeeper could not describe this computer.</b> {aboutError}
          </div>
        )}
        {!about && !aboutError && <Busy title="Looking at this computer…" />}
        {about && (
          <>
            <h3 className="section-title">Found on {about.system.name}</h3>
            <ul className="src-list" aria-label="Sources">
              {about.sources.map(({ info, availability }) => (
                <li key={info.id}>
                  <SourceDot source={info} />
                  <span>{info.label}</span>
                  <span className="res">
                    {availability.state === "available"
                      ? `available${availability.version ? ` (${availability.version})` : ""}`
                      : "not here"}
                  </span>
                </li>
              ))}
            </ul>
            <h3 className="section-title">Administrator rights</h3>
            <p className="fact-line">
              Root helper: <RootHelperStatus reason={about.root_helper} />
            </p>
            {about.root_helper !== null && (
              <div className="callout warn">
                Removals and installs that need root will fail until Housekeeper's package is installed.
              </div>
            )}
          </>
        )}
        <h3 className="section-title">Privacy</h3>
        <p className="fact-line">
          Online only when you check for or install updates. No account, no telemetry.
        </p>
        <h3 className="section-title">Appearance</h3>
        <ThemeChoice name="setup-theme" value={theme} onChange={onTheme} />
      </div>
      <div className="actions">
        <button type="button" className="btn primary" ref={startRef} onClick={onDone}>
          Get started
        </button>
      </div>
    </Modal>
  );
}

/** The keyboard shortcuts the page has: the keys (any of them) and what they do. */
export const SHORTCUTS: [string[], string][] = [
  [["/"], "Search installed apps"],
  [["j", "↓"], "Next app in Installed"],
  [["k", "↑"], "Previous app in Installed"],
  [["Enter"], "Open the details of the current app"],
  [["Esc"], "Close the details or a dialog"],
  [["?"], "Show the keyboard shortcuts"],
];

/** Each shortcut and what it does, as the shortcuts dialog and Help & about show them. */
export function ShortcutList({ shortcuts }: { shortcuts: [string[], string][] }) {
  return (
    <dl className="keys">
      {shortcuts.map(([keys, what]) => (
        <div className="kbd-row" key={what}>
          <dt>{what}</dt>
          <dd>
            {keys.map((key, index) => (
              <span key={key}>
                {index > 0 && " or "}
                <kbd>{key}</kbd>
              </span>
            ))}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** The keyboard shortcuts the page has. */
export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <Modal labelledBy="keys-title" onClose={onClose}>
      <div className="modal-head">
        <h2 id="keys-title">Keyboard shortcuts</h2>
      </div>
      <div className="modal-body">
        <ShortcutList shortcuts={SHORTCUTS} />
        <p className="dim note">Every control can also be reached with Tab.</p>
      </div>
      <div className="actions">
        <button type="button" className="btn" onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
