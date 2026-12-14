import { useState, type CSSProperties, type ReactNode } from "react";
import { REACH_TEXT } from "./environment";
import type { EnvForm, EnvTarget } from "./EnvModal";
import { relativeTime } from "./library";
import { Busy } from "./parts";
import { defaultValue, profileHue, profileSummary } from "./profiles";
import "./profiles.css";
import type { EnvironmentView, ProfileEntry, ProfileView, Profiles } from "./types";
import type { Kept } from "./useKept";

interface Props {
  /** The profiles, kept by the app while other views are open. */
  kept: Kept<Profiles>;
  /** What the startup files set, to show what a profile replaces; `null` until it is read. */
  environment: EnvironmentView | null;
  /** Opens the review of a change, or a form to fill in first. */
  onReview: (target: EnvTarget) => void;
}

/** The hue a profile is drawn in, as the style the card sets it with. */
const hueOf = (name: string): CSSProperties => ({ ["--pf-hue" as string]: profileHue(name) });

/**
 * Profiles of the environment (D81): a card for the default and one for each profile, with the one in use marked, and
 * under them the profile being edited. Using a profile, going back and every edit are reviewed changes like all others.
 */
export function ProfilesPanel({ kept, environment, onReview }: Props) {
  const { data, error, loading, at, reload } = kept;
  const [editing, setEditing] = useState<string | null>(null);
  const names = data?.profiles.map((profile) => profile.name) ?? [];
  const open = data?.profiles.find((profile) => profile.name === editing) ?? null;

  const use = (name: string | null) => onReview({ kind: "change", change: { kind: "use-profile", name } });
  const make = () =>
    onReview({ kind: "form", form: { kind: "profile", mode: "new", name: "", note: "", original: null, others: names } });

  return (
    <section className="pf" aria-labelledby="pf-title">
      <div className="pf-head">
        <div>
          <h2 id="pf-title">Profiles</h2>
          <p className="muted">Sets of variables, aliases and PATH folders that apply only while you use them.</p>
        </div>
        <div className="grow" />
        {data && at !== null && !loading && (
          <span className="dim pf-age">Checked {relativeTime(at, Math.floor(Date.now() / 1000))}</span>
        )}
        {data && data.profiles.length > 0 && (
          <button type="button" className="btn small primary" onClick={make}>
            New profile…
          </button>
        )}
      </div>

      {error && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>The profiles could not be read.</b> {error}
          </span>
          <button type="button" className="btn small" onClick={reload}>
            Try again
          </button>
        </div>
      )}
      {!data && loading && <Busy title="Reading the profiles…" />}

      {data && data.profiles.length === 0 && <Empty onMake={make} />}

      {data && data.profiles.length > 0 && (
        <div className="pf-strip" role="list" aria-label="Profiles">
          <Card
            name="Default"
            tone="default"
            note="What your startup files say"
            active={data.active === null}
            onUse={() => use(null)}
          />
          {data.profiles.map((profile) => (
            <Card
              key={profile.name}
              name={profile.name}
              note={profile.note}
              summary={profileSummary(profile)}
              active={data.active === profile.name}
              editing={editing === profile.name}
              onUse={() => use(profile.name)}
              onEdit={() => setEditing(editing === profile.name ? null : profile.name)}
            />
          ))}
        </div>
      )}

      {data && open && (
        <Editor
          key={open.name}
          profile={open}
          active={data.active === open.name}
          names={names}
          environment={environment}
          ownFiles={data.own_files}
          onReview={onReview}
          onClose={() => setEditing(null)}
        />
      )}
    </section>
  );
}

/** Shown before the first profile: what a profile is, and the way to make one. */
function Empty({ onMake }: { onMake: () => void }) {
  return (
    <div className="pf-empty">
      <svg className="pf-art" viewBox="0 0 120 84" aria-hidden="true">
        <rect x="14" y="30" width="72" height="44" rx="9" className="pf-art-back" />
        <rect x="24" y="18" width="72" height="44" rx="9" className="pf-art-mid" />
        <rect x="34" y="6" width="72" height="44" rx="9" className="pf-art-front" />
        <circle cx="48" cy="22" r="4" className="pf-art-dot" />
        <rect x="58" y="19" width="34" height="6" rx="3" className="pf-art-line" />
        <rect x="46" y="34" width="46" height="5" rx="2.5" className="pf-art-line soft" />
      </svg>
      <div className="pf-empty-text">
        <h3>One environment for each kind of work</h3>
        <p className="muted">
          Make a profile for a job, a client or a project, put its variables, aliases and PATH folders in it, and use it
          when you need them. While it is in use its values replace the default's; when you stop, the default comes
          back. Nothing changes until you use it, and each switch can be undone from Activity.
        </p>
        <button type="button" className="btn primary" onClick={onMake}>
          Make your first profile…
        </button>
      </div>
    </div>
  );
}

interface CardProps {
  name: string;
  note: string;
  summary?: string;
  active: boolean;
  tone?: "default";
  editing?: boolean;
  onUse: () => void;
  onEdit?: () => void;
}

/** One profile (or the default) as a card: its name, what it is for, what it sets, and how to switch to it. */
function Card({ name, note, summary, active, tone, editing, onUse, onEdit }: CardProps) {
  return (
    <article
      role="listitem"
      className={`pf-card${active ? " is-active" : ""}${tone === "default" ? " is-default" : ""}${editing ? " is-editing" : ""}`}
      style={tone === "default" ? undefined : hueOf(name)}
      aria-current={active ? "true" : undefined}
    >
      <div className="pf-card-top">
        <span className="pf-dot" aria-hidden="true" />
        <h3 className="pf-name" title={name}>
          {name}
        </h3>
        {active && (
          <span className="pill ok pf-live">
            <span className="pf-pulse" aria-hidden="true" />
            In use
          </span>
        )}
      </div>
      <p className="pf-note">{note || (tone === "default" ? "" : "No description")}</p>
      {summary && <p className="pf-summary">{summary}</p>}
      <div className="pf-actions">
        {active ? (
          tone === "default" ? (
            <span className="dim pf-state">In use</span>
          ) : (
            <button type="button" className="btn small" onClick={onUse} aria-label={`Stop using ${name}`}>
              Stop using
            </button>
          )
        ) : (
          <button
            type="button"
            className="btn small primary"
            onClick={onUse}
            aria-label={tone === "default" ? "Use the default" : `Use ${name}`}
          >
            {tone === "default" ? "Use the default" : "Use"}
          </button>
        )}
        {onEdit && (
          <button
            type="button"
            className="btn small"
            onClick={onEdit}
            aria-expanded={editing}
            aria-label={editing ? `Close ${name}` : `Edit ${name}`}
          >
            {editing ? "Close" : "Edit"}
          </button>
        )}
      </div>
    </article>
  );
}

interface EditorProps {
  profile: ProfileView;
  active: boolean;
  names: string[];
  environment: EnvironmentView | null;
  ownFiles: string[];
  onReview: (target: EnvTarget) => void;
  onClose: () => void;
}

/** What one profile sets, with what each entry replaces, and the ways to change it. */
function Editor({ profile, active, names, environment, ownFiles, onReview, onClose }: EditorProps) {
  const settings = environment?.environment.settings ?? [];
  const form = (form: EnvForm) => onReview({ kind: "form", form });
  const change = (change: Extract<EnvTarget, { kind: "change" }>["change"]) => onReview({ kind: "change", change });

  const variables = profile.entries.filter((entry): entry is Extract<ProfileEntry, { kind: "variable" }> => entry.kind === "variable");
  const folders = profile.entries.filter((entry): entry is Extract<ProfileEntry, { kind: "path" }> => entry.kind === "path");
  const aliases = profile.entries.filter((entry): entry is Extract<ProfileEntry, { kind: "alias" }> => entry.kind === "alias");

  return (
    <div className="pf-editor" style={hueOf(profile.name)} role="region" aria-label={`Edit ${profile.name}`}>
      <div className="pf-editor-head">
        <span className="pf-dot" aria-hidden="true" />
        <div className="pf-editor-title">
          <h3>{profile.name}</h3>
          <span className="muted">{profile.note || "No description"}</span>
        </div>
        <div className="grow" />
        <button
          type="button"
          className="btn small"
          onClick={() =>
            form({ kind: "profile", mode: "rename", name: profile.name, note: profile.note, original: profile.name, others: names })
          }
        >
          Rename…
        </button>
        <button
          type="button"
          className="btn small"
          onClick={() =>
            form({ kind: "profile", mode: "copy", name: `${profile.name} copy`, note: profile.note, original: profile.name, others: names })
          }
        >
          Copy…
        </button>
        <button type="button" className="btn small danger" onClick={() => change({ kind: "delete-profile", name: profile.name })}>
          Delete…
        </button>
        <button type="button" className="btn small" onClick={onClose} aria-label={`Close ${profile.name}`}>
          Close
        </button>
      </div>

      <p className={`pf-banner ${active ? "on" : ""}`} role="status">
        {active
          ? "In use: what you change here is written to your startup files as soon as you confirm."
          : "Not in use: what you change here is kept by Housekeeper and reaches your files when you use this profile."}
      </p>

      <Group
        title="Variables"
        count={variables.length}
        empty="No variables yet. A profile can set JAVA_HOME, an API key or anything a tool reads."
        add="Add a variable…"
        onAdd={() => form({ kind: "variable", name: "", value: "", reach: null, named: false, profile: profile.name })}
      >
        {variables.map((entry) => {
          const before = entry.secret ? null : defaultValue(settings, ownFiles, entry.name);
          return (
            <Row
              key={entry.name}
              name={entry.name}
              value={
                entry.secret ? (
                  <span className="dim">
                    <span aria-hidden="true">••••••••</span> in the keyring
                  </span>
                ) : (
                  <span className="mono">{entry.value}</span>
                )
              }
              hint={
                before !== null && before !== entry.value ? (
                  <span className="pf-hint" title="The default's value, which this profile replaces while it is in use">
                    replaces <code>{before}</code>
                  </span>
                ) : (
                  <span className="pf-hint new">{entry.secret ? "secret" : "added"}</span>
                )
              }
              reach={REACH_TEXT[entry.reach]}
              onChange={() =>
                form({
                  kind: "variable",
                  name: entry.name,
                  value: entry.secret ? "" : (entry.value ?? ""),
                  reach: entry.reach,
                  named: true,
                  profile: profile.name,
                })
              }
              onRemove={() => change({ kind: "unset-variable", name: entry.name, profile: profile.name })}
            />
          );
        })}
      </Group>

      <Group
        title="PATH folders"
        count={folders.length}
        empty="No folders. Put a tool's bin folder here to have its commands only while the profile is in use."
        add="Add a folder…"
        onAdd={() => form({ kind: "path", folder: "", end: false, reach: null, profile: profile.name })}
      >
        {folders.map((entry) => (
          <Row
            key={entry.folder}
            name={entry.folder}
            mono
            value={<span className="dim">{entry.end ? "at the end of PATH" : "at the front of PATH"}</span>}
            hint={null}
            reach={REACH_TEXT[entry.reach]}
            onRemove={() => change({ kind: "remove-path", folder: entry.folder, profile: profile.name })}
          />
        ))}
      </Group>

      <Group
        title="Aliases"
        count={aliases.length}
        empty="No aliases. An alias is a shortcut a shell expands, like gs for git status."
        add="Add an alias…"
        onAdd={() => form({ kind: "alias", name: "", value: "", named: false, profile: profile.name })}
      >
        {aliases.map((entry) => (
          <Row
            key={entry.name}
            name={entry.name}
            value={<span className="mono">{entry.value}</span>}
            hint={null}
            reach="Shells"
            onChange={() => form({ kind: "alias", name: entry.name, value: entry.value, named: true, profile: profile.name })}
            onRemove={() => change({ kind: "unset-alias", name: entry.name, profile: profile.name })}
          />
        ))}
      </Group>
    </div>
  );
}

/** A heading with a count, its rows (or why there are none), and the button that adds one. */
function Group(props: { title: string; count: number; empty: string; add: string; onAdd: () => void; children: ReactNode }) {
  return (
    <section className="pf-group" aria-label={props.title}>
      <div className="pf-group-head">
        <h4>{props.title}</h4>
        <span className="pill">{props.count}</span>
        <div className="grow" />
        <button type="button" className="btn small" onClick={props.onAdd}>
          {props.add}
        </button>
      </div>
      {props.count === 0 ? <p className="pf-none">{props.empty}</p> : <div className="pf-rows">{props.children}</div>}
    </section>
  );
}

interface RowProps {
  name: string;
  mono?: boolean;
  value: ReactNode;
  hint: ReactNode;
  reach: string;
  onChange?: () => void;
  onRemove: () => void;
}

function Row({ name, mono = true, value, hint, reach, onChange, onRemove }: RowProps) {
  return (
    <div className="pf-row">
      <div className={`pf-row-name${mono ? " mono" : ""}`}>{name}</div>
      <div className="pf-row-value">
        {value}
        {hint}
      </div>
      <div className="pf-row-for dim">{reach}</div>
      <div className="pf-row-actions">
        {onChange && (
          <button type="button" className="btn small" onClick={onChange} aria-label={`Change ${name}`}>
            Change…
          </button>
        )}
        <button type="button" className="btn small" onClick={onRemove} aria-label={`Remove ${name}`}>
          Remove…
        </button>
      </div>
    </div>
  );
}
