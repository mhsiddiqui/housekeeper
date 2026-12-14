import { useCallback, useEffect, useMemo, useState, type SubmitEvent } from "react";
import { environment as readEnvironment, errorMessage, which as lookUp } from "./api";
import type { EnvTarget } from "./EnvModal";
import {
  READER_NAME,
  type EnvTab,
  addedByText,
  changeTitle,
  findingText,
  fixTab,
  folderNotes,
  locationText,
  pathAddedBy,
  preferredPath,
  readersText,
  scopeSettings,
  setInText,
  settingsByKind,
  tilde,
} from "./environment";
import { displayName } from "./library";
import { Breakable, Busy, ListCallout } from "./parts";
import { ProfilesPanel } from "./ProfilesPanel";
import { profileHue, writtenByProfile } from "./profiles";
import type { EnvironmentView, Reader, Setting, ShellPath, Uncertain, Which } from "./types";
import { useProfiles } from "./useProfiles";

interface Props {
  /** Changes when a change to the startup files ends, to read them again. */
  version: number;
  /** Paths in it are shown from `~`; empty until known. */
  home: string;
  /** Opens the review of a change, a fix, or a form to fill in first. */
  onReview: (target: EnvTarget) => void;
}

type Tab = EnvTab;

/** How many suggested fixes show before "Show all". */
const FIXES_SHOWN = 3;

const UNCERTAIN_TEXT: Record<Uncertain["why"], string> = {
  computed: "sets PATH to what only running it tells",
  function: "in a function, which changes PATH when called",
  command: "runs a command that may change anything",
};

/** Every variable, alias and PATH folder the startup files set, with where and who added it, and the fixes (D62, D64). */
export function Environment({ version, home, onReview }: Props) {
  const profiles = useProfiles(version);
  const [data, setData] = useState<EnvironmentView | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("variables");
  const [query, setQuery] = useState("");
  const [reader, setReader] = useState<Reader | null>(null);
  const [allFixes, setAllFixes] = useState(false);
  const [showSystem, setShowSystem] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setData(await readEnvironment());
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load, version]);

  const kinds = useMemo(() => (data ? settingsByKind(data.environment) : null), [data]);
  const path: ShellPath | undefined = data
    ? (data.environment.paths.find((shell) => shell.reader === reader) ?? preferredPath(data.environment))
    : undefined;
  const warnings = data ? [...new Set([...data.environment.warnings, ...data.suggestions.warnings])] : [];
  const fixes = data?.suggestions.suggestions ?? [];
  // A fix is listed on the tab of what it is about: a variable's on Variables, a PATH folder's on PATH.
  const tabFixes = fixes.filter((fix) => fixTab(fix) === tab);
  // The active profile, for a line it wrote: its changes go to the profile, not to the default.
  const profileOf = (setting: Setting) => (profiles.data ? writtenByProfile(profiles.data, setting) : null);
  const q = query.trim().toLowerCase();
  const matches = (setting: Setting) =>
    !q ||
    ((setting.kind === "variable" || setting.kind === "alias") && setting.name.toLowerCase().includes(q)) ||
    (setting.text ?? "").toLowerCase().includes(q) ||
    setting.location.file.toLowerCase().includes(q);

  const variables = scopeSettings(kinds?.variables.filter(matches) ?? [], home, showSystem);
  const aliases = scopeSettings(kinds?.aliases.filter(matches) ?? [], home, showSystem);

  const add = () =>
    onReview({
      kind: "form",
      form:
        tab === "variables"
          ? { kind: "variable", name: "", value: "", reach: null, named: false }
          : tab === "aliases"
            ? { kind: "alias", name: "", value: "", named: false }
            : { kind: "path", folder: "", end: false, reach: null },
    });

  return (
    <>
      <h1>Environment</h1>
      <p className="sub">
        Variables, PATH and aliases your shells and the apps started from the menu get from their startup files, read
        without running them. Every change is reviewed first, copies each file before it changes it, and can be undone
        from Activity.
      </p>
      <ProfilesPanel kept={profiles} environment={data} onReview={onReview} />
      <div className="toolbar">
        <div className="segmented" role="radiogroup" aria-label="Show">
          {(
            [
              ["variables", "Variables", kinds?.variables.length],
              ["aliases", "Aliases", kinds?.aliases.length],
              ["path", "PATH", undefined],
            ] as const
          ).map(([value, label, count]) => {
            const toFix = fixes.filter((fix) => fixTab(fix) === value).length;
            return (
              <label key={value}>
                <input type="radio" name="env-tab" checked={tab === value} onChange={() => setTab(value)} />
                {label}
                {count !== undefined && <span className="dim">{count}</span>}
                {toFix > 0 && (
                  <span className="pill warn" title={`${toFix} suggested fix${toFix === 1 ? "" : "es"}`}>
                    {toFix} to fix
                  </span>
                )}
              </label>
            );
          })}
        </div>
        <div className="grow" />
        {tab !== "path" && (
          <label className="toggle">
            <input type="checkbox" checked={showSystem} onChange={(event) => setShowSystem(event.target.checked)} />
            Show the system's files
          </label>
        )}
        {tab !== "path" && (
          <input
            type="search"
            className="text"
            placeholder={tab === "variables" ? "Filter variables" : "Filter aliases"}
            aria-label={tab === "variables" ? "Filter variables" : "Filter aliases"}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        )}
        <button type="button" className="btn" onClick={() => void load()} disabled={loading}>
          {loading ? "Reading…" : "Read again"}
        </button>
        <button type="button" className="btn primary" onClick={add}>
          {tab === "variables" ? "Set a variable…" : tab === "aliases" ? "Set an alias…" : "Put a folder on PATH…"}
        </button>
      </div>
      {error && (
        <div className="callout err with-action" role="alert">
          <span className="grow">
            <b>The startup files could not be read.</b> {error}
          </span>
          <button type="button" className="btn small" onClick={() => void load()}>
            Try again
          </button>
        </div>
      )}
      {!data && loading && (
        <div className="card">
          <Busy
            title="Reading the startup files…"
            detail="Housekeeper reads them without running them, and asks every source who added what."
          />
        </div>
      )}
      {data && kinds && (
        <>
          <ListCallout tone="warn" title="Worth knowing" items={warnings} />
          {tabFixes.length > 0 && (
            <section className="env-fixes" aria-label="Suggested fixes">
              <div className="section-title">Suggested fixes</div>
              <div className="list" role="list">
                {(allFixes ? tabFixes : tabFixes.slice(0, FIXES_SHOWN)).map((fix) => {
                  const finding = findingText(fix, home);
                  const blocked = fix.review.blockers.join("; ");
                  return (
                    <div className="li" role="listitem" key={fix.id}>
                      <div className="grow">
                        <span className="title">{finding}</span>
                        <span className="desc mono">{fix.lines.map((at) => locationText(at, home)).join(", ")}</span>
                        <span className="desc">
                          Fix: {changeTitle(fix.review.change)}
                          {blocked && <span className="warn-text"> (cannot be made now: {blocked})</span>}
                        </span>
                      </div>
                      <button
                        type="button"
                        className="btn small"
                        onClick={() => onReview({ kind: "fix", id: fix.id, finding })}
                        disabled={blocked !== ""}
                      >
                        Fix…
                      </button>
                    </div>
                  );
                })}
              </div>
              {tabFixes.length > FIXES_SHOWN && (
                <button type="button" className="link env-showall" onClick={() => setAllFixes((all) => !all)}>
                  {allFixes ? "Show fewer" : `Show all ${tabFixes.length} suggestions`}
                </button>
              )}
            </section>
          )}
          {tab === "variables" && (
            <>
              <SettingsTable
                settings={variables.shown}
                home={home}
                label="Variables"
                empty={q ? "No variable matches." : "None of your startup files sets a variable."}
                hidden={variables.hidden}
                onShowSystem={() => setShowSystem(true)}
                onReview={onReview}
                profileOf={profileOf}
              />
              {kinds.commands.length > 0 && (
                <details className="env-more">
                  <summary>
                    {kinds.commands.length} line{kinds.commands.length === 1 ? "" : "s"} may set more; only running them
                    would tell
                  </summary>
                  <ul className="env-lines">
                    {kinds.commands.map((setting) => (
                      <li key={locationText(setting.location, home)}>
                        <span className="mono">{setInText(setting, home)}</span> <code>{setting.text}</code>
                      </li>
                    ))}
                  </ul>
                </details>
              )}
              {data.environment.session && (
                <SessionOnly variables={data.environment.session.here.filter((variable) => !variable.from_files)} />
              )}
            </>
          )}
          {tab === "aliases" && (
            <SettingsTable
              settings={aliases.shown}
              home={home}
              label="Aliases"
              empty={q ? "No alias matches." : "None of your startup files sets an alias."}
              hidden={aliases.hidden}
              onShowSystem={() => setShowSystem(true)}
              onReview={onReview}
              profileOf={profileOf}
            />
          )}
          {tab === "path" && (
            <>
              {path && (
                <PathTable
                  data={data}
                  path={path}
                  home={home}
                  onReader={setReader}
                  onReview={onReview}
                />
              )}
              <WhichCard home={home} />
            </>
          )}
        </>
      )}
    </>
  );
}

/** Variables or aliases, one row per line that sets one, with what can be changed. */
function SettingsTable({
  settings,
  home,
  label,
  empty,
  hidden,
  onShowSystem,
  onReview,
  profileOf,
}: {
  settings: Setting[];
  home: string;
  label: string;
  empty: string;
  /** How many of the system's are left out. */
  hidden: number;
  onShowSystem: () => void;
  onReview: (target: EnvTarget) => void;
  profileOf: (setting: Setting) => string | null;
}) {
  return (<>
    <div className="table" role="table" aria-label={label}>
      <div className="tr env-row th" role="row">
        <div role="columnheader">Name</div>
        <div role="columnheader">{label === "Aliases" ? "Runs" : "Value"}</div>
        <div role="columnheader">For</div>
        <div role="columnheader">Set in</div>
        <div role="columnheader">
          <span className="sr-only">Changes</span>
        </div>
      </div>
      {settings.length === 0 ? (
        <div className="empty">{empty}</div>
      ) : (
        settings.map((setting) => (
          <SettingRow
            key={`${setting.location.file}:${setting.location.line}:${setting.kind}`}
            setting={setting}
            home={home}
            onReview={onReview}
            profile={profileOf(setting)}
          />
        ))
      )}
    </div>
    {hidden > 0 && (
      <p className="note muted">
        {hidden} more {hidden === 1 ? "is" : "are"} set by the system's own files, which Housekeeper does not change.{" "}
        <button type="button" className="link" onClick={onShowSystem}>
          Show them
        </button>
      </p>
    )}
    </>
  );
}

function SettingRow({
  setting,
  home,
  onReview,
  profile,
}: {
  setting: Setting;
  home: string;
  onReview: (target: EnvTarget) => void;
  /** The active profile that wrote this line: a change then goes to the profile. */
  profile: string | null;
}) {
  if (setting.kind !== "variable" && setting.kind !== "alias") return null;
  const alias = setting.kind === "alias";
  const value = setting.value;
  const secret = setting.kind === "variable" && setting.secret === true;
  const change = () =>
    onReview({
      kind: "form",
      form: alias
        ? { kind: "alias", name: setting.name, value: value ?? "", named: true, profile: profile ?? undefined }
        : {
            kind: "variable",
            name: setting.name,
            value: secret ? "" : (value ?? ""),
            reach: null,
            named: true,
            profile: profile ?? undefined,
          },
    });
  const unset = () =>
    onReview({
      kind: "change",
      change: alias
        ? { kind: "unset-alias", name: setting.name, profile: profile ?? undefined }
        : { kind: "unset-variable", name: setting.name, profile: profile ?? undefined },
    });
  // Housekeeper changes only the user's own startup files; a line elsewhere can be outdone, not taken out.
  const yours = profile !== null || (home !== "" && setting.location.file.startsWith(`${home}/`));
  const addedBy = addedByText(setting.added_by);
  return (
    <div className="tr env-row" role="row">
      <div role="cell" className="mono env-name">
        {setting.name}
      </div>
      <div role="cell" className="env-value" data-label={alias ? "Runs" : "Value"}>
        {secret ? (
          <span className="dim">hidden: its name says it holds a secret</span>
        ) : setting.computed ? (
          <>
            <code className="dim">{setting.text}</code> <span className="pill">computed</span>
          </>
        ) : (
          <span className="mono">{value}</span>
        )}
        {setting.conditional && <span className="pill">conditional</span>}
        {profile && (
          <span className="pill pf-tag" style={{ ["--pf-hue" as string]: profileHue(profile) }} title="Written by the profile in use">
            {profile}
          </span>
        )}
      </div>
      <div role="cell" data-label="For">
        {readersText(setting.seen_by)}
      </div>
      <div role="cell" className="env-loc" data-label="Set in">
        <span className="mono">
          <Breakable text={setInText(setting, home)} />
        </span>
        {addedBy && <div className="dim env-added">Added by {addedBy}</div>}
      </div>
      <div role="cell" className="row-actions">
        <button type="button" className="btn small" onClick={change} aria-label={`Change ${setting.name}`}>
          Change…
        </button>
        {yours && (
          <button type="button" className="btn small" onClick={unset} aria-label={`Remove ${setting.name}`}>
            Remove…
          </button>
        )}
      </div>
    </div>
  );
}

/** The variables this app's session has that no startup file read sets: the login or the desktop set them. */
function SessionOnly({ variables }: { variables: { name: string; value?: string; secret?: boolean }[] }) {
  if (variables.length === 0) return null;
  return (
    <details className="env-more">
      <summary>
        {variables.length} more in this app's session, set by no startup file read (the login or the desktop sets
        them)
      </summary>
      <ul className="env-lines">
        {variables.map((variable) => (
          <li key={variable.name}>
            <span className="mono">{variable.name}</span>{" "}
            {variable.secret ? <span className="dim">hidden</span> : <code>{variable.value}</code>}
          </li>
        ))}
      </ul>
    </details>
  );
}

/** One shell's PATH in order, worked out from its files, with what to know about each folder. */
function PathTable({
  data,
  path,
  home,
  onReader,
  onReview,
}: {
  data: EnvironmentView;
  path: ShellPath;
  home: string;
  onReader: (reader: Reader) => void;
  onReview: (target: EnvTarget) => void;
}) {
  const { environment } = data;
  const menuNow = path.reader === "menu" ? environment.session?.menu_path : undefined;
  const textAt = (at: { file: string; line: number }) =>
    environment.settings.find((setting) => setting.location.file === at.file && setting.location.line === at.line)
      ?.text;
  return (
    <>
      <div className="toolbar">
        <label className="env-shell">
          PATH of{" "}
          <select className="sel" value={path.reader} onChange={(event) => onReader(event.target.value as Reader)}>
            {environment.paths.map((shell) => (
              <option key={shell.reader} value={shell.reader}>
                {READER_NAME[shell.reader]}
              </option>
            ))}
          </select>
          , worked out from its startup files
        </label>
      </div>
      <p className="note muted">A command runs from the first folder that has it, from the top.</p>
      <div className="table" role="table" aria-label={`PATH of ${READER_NAME[path.reader]}`}>
        <div className="tr path-row th" role="row">
          <div role="columnheader">#</div>
          <div role="columnheader">Folder</div>
          <div role="columnheader">Set in</div>
          <div role="columnheader">
            <span className="sr-only">Changes</span>
          </div>
        </div>
        {path.folders.length === 0 && <div className="empty">Its startup files put no folder on PATH.</div>}
        {path.folders.map((folder, index) => {
          const notes = folderNotes(folder, menuNow);
          return (
            <div className="tr path-row" role="row" key={`${folder.folder}:${index}`}>
              <div role="cell" className="dim">
                {index + 1}
              </div>
              <div role="cell">
                <span className="mono">
                  <Breakable text={tilde(folder.folder, home)} />
                </span>{" "}
                {notes.map((note) => (
                  <span className={`pill${note === "conditional" ? "" : " warn"}`} key={note}>
                    {note}
                  </span>
                ))}
              </div>
              <div role="cell" className="env-loc" data-label="Set in">
                <span className="mono">
                  <Breakable text={folder.from ? locationText(folder.from, home) : "where a login starts"} />
                </span>
                {pathAddedBy(environment, folder.from) && (
                  <div className="dim env-added">Added by {pathAddedBy(environment, folder.from)}</div>
                )}
              </div>
              <div role="cell" className="row-actions">
                {folder.from && (
                  <>
                    <button
                      type="button"
                      className="btn small"
                      disabled={index === 0}
                      title="Move it to the front, out of the other lines of yours"
                      aria-label={`Move ${folder.folder} to the front`}
                      onClick={() =>
                        onReview({ kind: "change", change: { kind: "add-path", folder: folder.folder, end: false, moves: true } })
                      }
                    >
                      ↑ Front
                    </button>
                    <button
                      type="button"
                      className="btn small"
                      disabled={index === path.folders.length - 1}
                      title="Move it to the end, out of the other lines of yours"
                      aria-label={`Move ${folder.folder} to the end`}
                      onClick={() =>
                        onReview({ kind: "change", change: { kind: "add-path", folder: folder.folder, end: true, moves: true } })
                      }
                    >
                      ↓ End
                    </button>
                    {home !== "" && folder.from.file.startsWith(`${home}/`) && (
                      <button
                        type="button"
                        className="btn small"
                        aria-label={`Take ${folder.folder} off PATH`}
                        onClick={() => onReview({ kind: "change", change: { kind: "remove-path", folder: folder.folder } })}
                      >
                        Remove…
                      </button>
                    )}
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>
      {menuNow && menuNow.some((folder) => !folder.from_files) && (
        <ListCallout
          tone="info"
          title="On the menu apps' PATH now, put there by no line read (the login or the desktop adds them)"
          items={menuNow.filter((folder) => !folder.from_files).map((folder) => tilde(folder.folder, home))}
        />
      )}
      <ListCallout
        tone="info"
        title="These lines may change it too; only running them would tell how"
        items={(path.uncertain ?? []).map(
          (uncertain) =>
            `${locationText(uncertain.location, home)}: ${textAt(uncertain.location) ?? ""} (${UNCERTAIN_TEXT[uncertain.why]})`,
        )}
      />
      {(path.reader === "bash-interactive" || path.reader === "zsh-interactive") && (
        <p className="note dim">
          A shell in a terminal starts from what the apps started from the menu get, then reads its own files.
        </p>
      )}
    </>
  );
}

/** "Which command runs?": its aliases, the program on the PATH that runs and the copies behind it, with their owners. */
function WhichCard({ home }: { home: string }) {
  const [command, setCommand] = useState("");
  const [result, setResult] = useState<Which | null>(null);
  const [looking, setLooking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const look = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = command.trim();
    if (!name) return;
    setLooking(true);
    setError(null);
    try {
      setResult(await lookUp(name));
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setLooking(false);
    }
  };

  return (
    <section className="card env-which" aria-label="Which command runs">
      <h2>Which command runs?</h2>
      <p className="muted">Every copy of a command on this app's PATH, in the order a shell finds them, and its aliases.</p>
      <form className="toolbar" onSubmit={(event) => void look(event)}>
        <input
          className="text mono"
          value={command}
          placeholder="python"
          aria-label="Command"
          spellCheck={false}
          onChange={(event) => setCommand(event.target.value)}
        />
        <button type="submit" className="btn" disabled={looking || !command.trim()}>
          {looking ? "Looking…" : "Look up"}
        </button>
      </form>
      {error && (
        <div className="callout err" role="alert">
          {error}
        </div>
      )}
      {result && (
        <div className="env-which-result" role="status">
          {result.aliases.length === 0 && result.programs.found.length === 0 && (
            <p className="muted">No alias and no program on the PATH is called {result.command}.</p>
          )}
          {result.aliases.map((alias) =>
            alias.kind === "alias" ? (
              <div className="fact-line" key={locationText(alias.location, home)}>
                <span className="pill info">alias</span> <code>{alias.value}</code>{" "}
                <span className="dim">
                  in {readersText(alias.seen_by)}; {locationText(alias.location, home)}
                  {alias.conditional ? ", conditional" : ""}
                </span>
              </div>
            ) : null,
          )}
          {result.programs.found.map((found, index) => (
            <div className="fact-line" key={found.path}>
              <span className={`pill${index === 0 ? " ok" : " warn"}`}>{index === 0 ? "runs" : "hidden"}</span>{" "}
              <span className="mono">{[found.path, ...found.links].join(" → ")}</span>{" "}
              <span className="dim">
                {found.owner
                  ? `${found.owner.source.label}${found.owner.package ? ` · ${displayName(found.owner.package)}` : ""}`
                  : "no source accounts for it"}
              </span>
            </div>
          ))}
          <ListCallout tone="warn" title="Worth knowing" items={result.programs.warnings} />
        </div>
      )}
    </section>
  );
}
