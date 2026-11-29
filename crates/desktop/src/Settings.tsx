import { SourceDot } from "./parts";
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

interface Props {
  settings: SettingsValues;
  onChange: (patch: Partial<SettingsValues>) => void;
  /** For the sources this computer has; what Housekeeper knows about it is in Help & about. */
  about: About | null;
  aboutError: string | null;
  onRetryAbout: () => void;
}

/** What the user can change: how the page looks and what Installed lists. */
export function Settings({ settings, onChange, about, aboutError, onRetryAbout }: Props) {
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
      <p className="sub">How Housekeeper looks and what Installed lists.</p>
      {aboutError && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>Housekeeper could not list this computer's sources.</b> {aboutError}
          </span>
          <button type="button" className="btn small" onClick={onRetryAbout}>
            Try again
          </button>
        </div>
      )}
      {/* Two cards of very different heights: one column, so neither leaves a gap beside the other. */}
      <div className="set-stack">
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
      </div>
    </>
  );
}
