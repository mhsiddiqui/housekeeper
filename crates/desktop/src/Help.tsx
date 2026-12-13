// Help & about: what there is to read rather than change. Keyboard shortcuts, the command line, this computer, how
// Housekeeper keeps you safe, the files it keeps, and its version.

import { SHORTCUTS, ShortcutList } from "./Dialogs";
import { relativeTime } from "./library";
import { Busy, SourceDot } from "./parts";
import { RootHelperStatus } from "./Settings";
import type { About, OwnCheck, UpdateCheck } from "./types";
import { ownVersion, updateKey } from "./updates";

/** The CLI's commands, as `housekeeper --help` lists them, with what each is for. */
const COMMANDS: [string, string][] = [
  ["housekeeper list", "Everything installed; --all adds components, --duplicates only apps installed twice"],
  ["housekeeper show <id or name>", "Everything about one item: files, menu entries, what needs it, how it is removed"],
  ["housekeeper who <command or path>", "Which source and package a command or file comes from"],
  ["housekeeper remove --dry-run <id>", "The removal plan and leftovers, changing nothing"],
  ["housekeeper remove <id>", "Remove it the way its installer intended, after asking"],
  ["housekeeper inspect <file>", "What a downloaded installer is, whether it fits, and how it would be installed"],
  ["housekeeper install <file>", "Install it the way its format intends, after asking"],
  ["housekeeper history", "Every change Housekeeper made or tried"],
  ["housekeeper sources", "Which sources this computer has"],
];

interface Props {
  about: About | null;
  aboutError: string | null;
  onRetryAbout: () => void;
  onSetup: () => void;
  /** The last update check, if there is one, and the last check of Housekeeper alone of this session. */
  check: UpdateCheck | null;
  own: OwnCheck | null;
  checking: boolean;
  checkError: string | null;
  onCheck: () => void;
  /** Opens the review of updating `items` (`source:id` keys). */
  onUpdate: (items: string[]) => void;
}

export function Help({
  about,
  aboutError,
  onRetryAbout,
  onSetup,
  check,
  own,
  checking,
  checkError,
  onCheck,
  onUpdate,
}: Props) {
  const version = ownVersion(check, own);
  return (
    <>
      <h1>Help &amp; about</h1>
      <p className="sub">Shortcuts, the command line, and what Housekeeper knows about this computer.</p>
      {aboutError && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>Housekeeper could not describe this computer.</b> {aboutError}
          </span>
          <button type="button" className="btn small" onClick={onRetryAbout}>
            Try again
          </button>
        </div>
      )}
      {!about && !aboutError && <Busy title="Looking at this computer…" />}
      {/* Two stacks of cards of about equal height, then the wide ones: a grid row would leave a gap beside every
          short card. */}
      <div className="set-cols">
        <div className="set-col">
          <section className="card" aria-labelledby="help-about">
            <h2 id="help-about">About Housekeeper</h2>
            <p className="fact-line">
              <b>Version {about ? about.version : "…"}</b>
            </p>
            <p className="dim note">Every app, however it got here. Free software under the GPL-3.0-or-later.</p>
            <p className="fact-line" role="status">
              {checking ? (
                <span className="muted">Checking Housekeeper's releases…</span>
              ) : version.kind === "available" ? (
                <span>
                  <b>Version {version.update.version} is available.</b>
                </span>
              ) : version.kind === "none" ? (
                <span className="muted">
                  No newer version was found {relativeTime(version.checkedAt, Math.floor(Date.now() / 1000))}.
                </span>
              ) : version.kind === "unknown" ? (
                <span className="muted">
                  This copy was not installed as a package or an AppImage Housekeeper keeps, so it cannot tell whether
                  a newer version exists. See{" "}
                  <span className="mono selectable">github.com/mhsiddiqui/housekeeper/releases</span>.
                </span>
              ) : (
                <span className="muted">Not checked yet.</span>
              )}
            </p>
            {checkError && (
              <div className="callout err" role="alert">
                <b>The check failed.</b> {checkError}
              </div>
            )}
            <div className="chk-row">
              <button type="button" className="btn small" onClick={onCheck} disabled={checking}>
                Check for updates
              </button>
              {version.kind === "available" && !checking && (
                <button type="button" className="btn small primary" onClick={() => onUpdate([updateKey(version.update)])}>
                  Update Housekeeper…
                </button>
              )}
              <button type="button" className="btn small" onClick={onSetup}>
                Show the welcome again
              </button>
            </div>
            <p className="dim note about-note">
              Looks only at Housekeeper's own releases on GitHub (it needs the network). Your other software is checked
              in Updates.
            </p>
          </section>

          <section className="card" aria-labelledby="help-keys">
            <h2 id="help-keys">Keyboard shortcuts</h2>
            <ShortcutList shortcuts={SHORTCUTS} />
            <p className="dim note">Every control can also be reached with Tab.</p>
          </section>

        </div>

        <div className="set-col">
          <section className="card" aria-labelledby="help-safety">
            <h2 id="help-safety">Safety and privacy</h2>
            <ul className="facts">
              <li>Removed files, and the leftovers you pick, go to the Trash.</li>
              <li>Nothing changes until you have reviewed it and confirmed.</li>
              <li>
                Steps that need root run through Housekeeper's root helper, which asks for an administrator's password
                every time.
              </li>
              <li>
                Housekeeper goes online only when you check for updates, read what is new, or install an update: its
                package managers fetch their lists, and its own lookups use HTTPS only. It has no account and sends no
                telemetry.
              </li>
            </ul>
            {about && (
              <p className="fact-line">
                Root helper: <RootHelperStatus reason={about.root_helper} />
              </p>
            )}
          </section>

          {about && (
            <section className="card" aria-labelledby="help-files">
              <h2 id="help-files">Files Housekeeper keeps</h2>
              <dl className="files">
                <dt className="mono selectable">{about.files.history}</dt>
                <dd>The history of the changes Housekeeper made.</dd>
                <dt className="mono selectable">{about.files.seen}</dt>
                <dd>The items it has seen, so leftovers can be named after their app later.</dd>
                <dt className="mono selectable">{about.files.last_scan}</dt>
                <dd>The last scan, shown at start while a fresh one runs; safe to delete.</dd>
              </dl>
            </section>
          )}
        </div>
      </div>

      <section className="card set-wide" aria-labelledby="help-cli">
        <h2 id="help-cli">Command line</h2>
        <p className="fact-line">
          The <code>housekeeper</code> command uses the same engine as this app, for terminals, scripts and computers
          without a desktop. Every command takes <code>--json</code>; <code>housekeeper &lt;command&gt; --help</code>{" "}
          lists the rest.
        </p>
        <dl className="cli-list">
          {COMMANDS.map(([command, what]) => (
            <div key={command}>
              <dt className="mono selectable">{command}</dt>
              <dd>{what}</dd>
            </div>
          ))}
        </dl>
      </section>

      {about && (
        <section className="card set-wide" aria-labelledby="help-computer">
          <h2 id="help-computer">This computer</h2>
          <dl className="kv">
            <dt>System</dt>
            <dd>{about.system.name}</dd>
            <dt>Family</dt>
            <dd>{about.system.family}</dd>
            <dt>Image-based</dt>
            <dd>{about.system.image_based ? "Yes" : "No"}</dd>
            <dt>Architecture</dt>
            <dd>{about.system.arch}</dd>
          </dl>
          <ul className="src-list src-cols" aria-label="Sources">
            {about.sources.map(({ info, availability }) => (
              <li key={info.id}>
                <SourceDot source={info} />
                <span>{info.label}</span>
                <span className="res">
                  {availability.state === "available"
                    ? `available${availability.version ? ` (${availability.version})` : ""}`
                    : `not available (${availability.reason})`}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
