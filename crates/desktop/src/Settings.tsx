import { Busy, SourceDot } from "./parts";
import type { Settings as SettingsValues, Theme } from "./settings";
import type { About } from "./types";

const THEME_CHOICES: [Theme, string][] = [
  ["system", "Follow system"],
  ["dark", "Dark"],
  ["light", "Light"],
];

/** The theme radio group; `name` keeps two groups on the page apart. */
export function ThemeChoice({ name, value, onChange }: { name: string; value: Theme; onChange: (theme: Theme) => void }) {
  return (
    <fieldset className="choice">
      <legend>Theme</legend>
      <div className="chk-row">
        {THEME_CHOICES.map(([theme, label]) => (
          <label className="toggle" key={theme}>
            <input
              type="radio"
              name={name}
              value={theme}
              checked={value === theme}
              onChange={() => onChange(theme)}
            />
            {label}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

/** Whether the root helper can run steps that need root, in words. */
export function RootHelperStatus({ reason }: { reason: string | null }) {
  if (reason === null) return <span className="ok-text">✓ Ready</span>;
  return <span className="warn-text">⚠ Not available: {reason}</span>;
}

const COMMANDS = [
  "housekeeper list",
  "housekeeper show <id>",
  "housekeeper remove --dry-run <id>",
  "housekeeper inspect <file>",
  "housekeeper history",
];

interface Props {
  settings: SettingsValues;
  onChange: (patch: Partial<SettingsValues>) => void;
  about: About | null;
  aboutError: string | null;
  onRetryAbout: () => void;
  onShortcuts: () => void;
  onSetup: () => void;
}

/** The page's settings, and facts about Housekeeper and this computer. */
export function Settings({ settings, onChange, about, aboutError, onRetryAbout, onShortcuts, onSetup }: Props) {
  const hidden = new Set(settings.hiddenSources);
  const available = about?.sources.filter((source) => source.availability.state === "available") ?? [];
  const setShown = (id: string, shown: boolean) => {
    const next = new Set(hidden);
    if (shown) next.delete(id);
    else next.add(id);
    onChange({ hiddenSources: [...next] });
  };

  return (
    <>
      <h1>Settings</h1>
      <p className="sub">How Housekeeper looks, what Installed lists, and what it knows about this computer.</p>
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
      {/* Two stacks of cards whose heights roughly match, then "This computer" across the width: a grid row would
          leave a gap beside every short card. */}
      <div className="set-cols">
        <div className="set-col">
          <section className="card" aria-labelledby="set-appearance">
            <h2 id="set-appearance">Appearance</h2>
            <ThemeChoice name="theme" value={settings.theme} onChange={(theme) => onChange({ theme })} />
          </section>

          <section className="card" aria-labelledby="set-installed">
            <h2 id="set-installed">Installed list</h2>
            <label className="check">
              <input
                type="checkbox"
                checked={settings.showComponents}
                onChange={(event) => onChange({ showComponents: event.target.checked })}
              />
              <span>
                Show components by default
                <small>Libraries, runtimes and dependencies, besides the apps and tools you installed.</small>
              </span>
            </label>
            {available.length > 0 && (
              <fieldset className="choice">
                <legend>Sources shown in Installed</legend>
                {available.map(({ info }) => (
                  <label className="check" key={info.id}>
                    <input
                      type="checkbox"
                      checked={!hidden.has(info.id)}
                      onChange={(event) => setShown(info.id, event.target.checked)}
                    />
                    <span>
                      <SourceDot source={info} /> {info.label}
                    </span>
                  </label>
                ))}
                <p className="dim note">
                  Hidden sources are still scanned, and their changes still show in Activity and History.
                </p>
              </fieldset>
            )}
          </section>

          <section className="card" aria-labelledby="set-help">
            <h2 id="set-help">Help</h2>
            <div className="chk-row">
              <button type="button" className="btn small" onClick={onShortcuts}>
                Keyboard shortcuts
              </button>
              <button type="button" className="btn small" onClick={onSetup}>
                Run first-time setup again
              </button>
            </div>
            {about && <p className="dim note">Housekeeper {about.version}</p>}
          </section>
        </div>

        <div className="set-col">
          <section className="card" aria-labelledby="set-safety">
            <h2 id="set-safety">Safety and privacy</h2>
            <ul className="facts">
              <li>Removed files, and the leftovers you pick, go to the Trash.</li>
              <li>Nothing changes until you have reviewed it and confirmed.</li>
              <li>
                Steps that need root run through Housekeeper's root helper, which asks for an administrator's password
                every time.
              </li>
              <li>
                Housekeeper makes no network connections, has no account and sends no telemetry. Everything it reads
                stays on this computer.
              </li>
            </ul>
            {about && (
              <p className="fact-line">
                Root helper: <RootHelperStatus reason={about.root_helper} />
              </p>
            )}
          </section>

          {about && (
            <section className="card" aria-labelledby="set-files">
              <h2 id="set-files">Files Housekeeper keeps</h2>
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

          <section className="card" aria-labelledby="set-cli">
            <h2 id="set-cli">Command line</h2>
            <pre className="cmd">{COMMANDS.join("\n")}</pre>
            <p className="dim note">The command line uses the same engine as this app.</p>
          </section>
        </div>
      </div>

      {about && (
        <section className="card set-wide" aria-labelledby="set-computer">
          <h2 id="set-computer">This computer</h2>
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
