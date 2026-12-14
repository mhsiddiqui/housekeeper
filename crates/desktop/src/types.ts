// The scan as core serialises it (serde: `Option` is `null`, fields marked `?` may be absent).

export type SourceKind = "system" | "universal" | "language" | "portable" | "manual";

export interface SourceInfo {
  id: string;
  label: string;
  kind: SourceKind;
  evidence?: string;
}

export type SourceStatus =
  | { state: "ok"; version: string | null; packages: number; warnings?: string[] }
  | { state: "unavailable"; reason: string }
  | { state: "failed"; error: string };

export interface SourceReport extends SourceInfo {
  status: SourceStatus;
  elapsed_ms: number;
  fingerprint?: string;
}

export type PackageKind = "app" | "runtime" | "library" | "component" | "unknown";
export type InstallReason = "explicit" | "dependency" | "system" | "unknown";
export type Scope = "system" | "user";

export interface Launcher {
  id: string;
  name: string;
  icon: string | null;
  path: string;
  shadows?: string[];
  program: string | null;
  hidden: boolean;
}

export interface Package {
  source: string;
  id: string;
  name: string;
  title: string | null;
  version: string | null;
  summary: string | null;
  kind: PackageKind;
  reason: InstallReason;
  scope: Scope;
  size_bytes: number | null;
  /** Unix seconds. */
  installed_at: number | null;
  origin: string | null;
  location: string | null;
  commands: string[];
  launchers: Launcher[];
  icon: string | null;
  app_ids: string[];
  /** Why removing it could break the system. */
  protected: string | null;
  /** How its package manager keeps it at its version (`held with apt-mark`); missing when it is not held. */
  held?: string;
  sandboxed: boolean;
}

export type Shared = { kind: "app-id" | "name" | "command"; value: string };

export interface AppGroup {
  name: string;
  /** Package keys, `${source}:${id}`. */
  packages: string[];
  shared: Shared[];
}

export interface SystemInfo {
  os: string;
  name: string;
  id: string;
  version: string | null;
  family: string;
  image_based: boolean;
  arch: string;
}

export interface Scan {
  schema: number;
  system: SystemInfo;
  sources: SourceReport[];
  /** Sorted by display name. */
  packages: Package[];
  groups: AppGroup[];
  warnings?: string[];
}

export interface StoredScan {
  /** Unix seconds. */
  saved_at: number;
  scan: Scan;
  /** IDs of the sources whose database changed since the scan was saved. */
  changed: string[];
}

// Settings and first-run setup (chunk 6.3).

export type Availability = { state: "available"; version: string | null } | { state: "unavailable"; reason: string };

/** What the backend can tell about itself and this computer without reading any package database. */
export interface About {
  /** Housekeeper's version. */
  version: string;
  system: SystemInfo;
  /** Every source of this system, in order. */
  sources: { info: SourceInfo; availability: Availability }[];
  /** What each source's updater can do, in platform order; sources without one are missing. */
  updaters: UpdaterInfo[];
  /** `null`: steps that need root can run. Otherwise why they cannot. */
  root_helper: string | null;
  /** Where Housekeeper keeps its own files. */
  files: { history: string; seen: string; last_scan: string };
  /** The user's home folder, which paths are shown from as `~`. */
  home: string;
}

// Removing and installing (chunk 6.2). The page never sends a plan: it shows a review and carries it out by its number.

/** `helper`: Housekeeper's root helper, which asks for an administrator's password. */
export type Actor = "user" | "helper";

export type Action =
  | { kind: "run"; argv: string[] }
  | { kind: "trash"; path: string }
  | { kind: "remove-packages"; tool: string; packages: string[]; argv: string[] }
  | { kind: "move"; from: string; to: string }
  | { kind: "write-file"; path: string; contents: string }
  | { kind: "install-package-file"; tool: string; file: string; argv: string[] }
  | { kind: "copy-file"; from: string; to: string; sha256: string }
  | { kind: "upgrade-packages"; tool: string; packages: UpgradeTo[]; argv: string[] }
  | { kind: "upgrade-system"; tool: string; argv: string[] }
  | { kind: "hold-package"; tool: string; package: string; hold: boolean; argv: string[] }
  | { kind: "clean-package-cache"; tool: string; argv: string[] }
  | { kind: "download"; url: string; to: string; digest?: FileDigest }
  /** Writes one of Housekeeper's files whole, while it has checksum `sha256` (none: while it is not there; D63). */
  | { kind: "replace-file"; path: string; contents: string; sha256?: string }
  /**
   * Replaces line `line` with `with`, or takes it out when there is no `with`, while it reads `text` (D63); a line
   * that sets a secret shows no value in `text` and is checked by its checksum, `sha256` (D65).
   */
  | { kind: "edit-line"; path: string; line: number; text: string; with?: string; sha256?: string }
  | { kind: "append-text"; path: string; text: string }
  /** Puts back the copy a change kept, or removes the file when there was none (D63). */
  | { kind: "restore-file"; path: string; copy?: string; sha256?: string }
  /** Keeps a variable's value in the keyring: `argv` reads it on its standard input, and it is never sent (D65). */
  | { kind: "store-secret"; name: string; argv: string[] };

/** A checksum a file's publisher gives, to check a download against (D61). */
export interface FileDigest {
  algorithm: "sha256" | "sha1";
  hex: string;
  from: string;
}

/** One package of an update and the version it was reviewed at (D58). */
export interface UpgradeTo {
  package: string;
  version: string;
}

/** A package's version before and after a change; `from` is missing for a package new to the system. */
export interface VersionChange {
  package: string;
  from?: string;
  to: string;
}

export interface Step {
  by: Actor;
  action: Action;
}

export type Tier = "own-uninstaller" | "package-manager" | "format-convention" | "recipe" | "manifest" | "unknown";

export interface RemovalPlan {
  tier: Tier;
  steps: Step[];
  blockers?: string[];
  restart?: boolean;
  /** `removes`: every package that would go. */
  simulation?: { by: string; removes: string[]; refused?: string[] };
}

export type LeftoverKind = "config" | "cache" | "data" | "state";

export interface Leftover {
  path: string;
  kind: LeftoverKind;
  size_bytes: number | null;
  /** False when only part of it was measured: the size is a lower bound. */
  size_complete: boolean;
  /** Other installed items that may use it. */
  also_used_by?: string[];
  /** A language package: copies Housekeeper cannot see may use it. */
  unseen_copies: boolean;
}

/** A line in a shell startup file that names an item's folder or that its installer added (D66). */
export interface ShellLine {
  file: string;
  line: number;
  text: string;
  /** What it does with the item when that is all it does, or that its installer added it; absent when it does more. */
  only?: LineUse;
  /** Why it cannot come out on its own, so it stays. */
  stays?: string;
}

export type LineUse =
  | { kind: "path" }
  | { kind: "variable"; name: string }
  | { kind: "source" }
  | { kind: "installer" };

export interface FilesSummary {
  from: { kind: "recorded" } | { kind: "location"; path: string };
  count: number;
  missing: number;
  size_bytes: number;
}

export interface RemovalReview {
  review: number;
  package: Package;
  source: SourceInfo;
  also_installed: Package[];
  shared: Shared[];
  /** `null`: the source cannot tell. */
  needed_by: Package[] | null;
  files: FilesSummary | null;
  /** `null`: the source could not plan it (the warnings say why). */
  removal: RemovalPlan | null;
  /** Why it cannot be removed; removing is then not offered. */
  refusal: string | null;
  leftovers: { folders: Leftover[]; shell_lines: ShellLine[] };
  /** Indexes of the folders ticked by default (D38). */
  preselected: number[];
  /** Indexes of the startup-file lines ticked by default (D66). */
  preselected_lines: number[];
  warnings: string[];
  /** Set when a step runs through the root helper and the helper cannot be reached: why. */
  root_helper: string | null;
}

export interface FileFormat {
  id: string;
  title: string;
}

export interface FilePackage {
  name: string | null;
  version: string | null;
  title: string | null;
  arch: string | null;
  origin: string | null;
}

export type Fit =
  | { kind: "fits" }
  | { kind: "other-system"; families: string[] }
  | { kind: "source-missing"; reason: string }
  | { kind: "other-arch"; arch: string };

export interface InstallPlan {
  steps: Step[];
  blockers?: string[];
  cautions?: string[];
  restart?: boolean;
  /** The installed version it replaces. */
  replaces?: string;
  simulation?: { by: string; installs?: string[]; needs?: string[]; removes?: string[]; refused?: string[] };
}

export interface Inspection {
  path: string;
  sha256: string;
  format: FileFormat;
  evidence: string;
  source: SourceInfo | null;
  package: FilePackage | null;
  fit: Fit;
  install: InstallPlan | null;
  warnings: string[];
}

export interface FileReview {
  review: number;
  inspection: Inspection;
  title: string;
  refusal: string | null;
  /** Set when a step runs through the root helper and the helper cannot be reached: why. */
  root_helper: string | null;
}

/** What an app's menu entry should show: another image, or its own icon back. */
export type IconChoice = { kind: "image"; path: string } | { kind: "original" };

/** A new icon for one menu entry, or its own put back, for review; carried out by `change_icon` with its number. */
export interface IconChangeReview {
  review: number;
  /** The app's `source:id`. */
  item: string;
  title: string;
  launcher: Launcher;
  choice: IconChoice;
  plan: { steps: Step[]; blockers: string[]; cautions: string[] };
  refusal: string | null;
}

/** Who holds a package manager's lock. */
export interface LockHolder {
  lock: string;
  pid: number | null;
  program: string | null;
}

export type StepOutcome = { state: "done" } | { state: "failed"; reason: string } | { state: "skipped"; reason: string };

export type Change =
  | "remove"
  | "install"
  | "icon"
  | "update"
  | "hold"
  | "unhold"
  | "environment"
  | "undo"
  | "leftovers"
  | "caches"
  | "orphans"
  | "startup"
  | "defaults";
export type ChangeOutcome = "done" | "failed" | "not-done";

export interface HistoryEntry {
  /** Unix seconds. */
  at: number;
  change: Change;
  item: string;
  title: string;
  file?: string;
  /** For an update, each package's version before and the one it was reviewed to get. */
  versions?: VersionChange[];
  /** For an undo, when the change it undoes ended. */
  undoes?: number;
  /**
   * `would_remove`: what the root helper said an update step would now also remove, which its plan did not show.
   * `backup`: the copy of a file a step kept before changing it, which undoing the change puts back.
   */
  steps: { step: Step; outcome: StepOutcome; would_remove?: string[]; backup?: Backup }[];
  outcome: ChangeOutcome;
}

/** The copy of a file a step kept before changing it (D63). */
export interface Backup {
  file: string;
  /** None when there was no file. */
  copy?: string;
  /** The file's SHA-256 after the step; none when the step left no file. */
  sha256?: string;
}

export type TaskState =
  | { state: "queued" }
  /** Checking the plan again against the live system (D37). */
  | { state: "checking" }
  /** Another program holds the package manager's lock. */
  | { state: "waiting"; holder: LockHolder }
  | { state: "running" }
  /** The task's entry holds each step. */
  | { state: "finished"; outcome: ChangeOutcome }
  /** Changed since it was reviewed; nothing was done. */
  | { state: "refused"; reason: string }
  /** Cancelled before it started; nothing was done. */
  | { state: "cancelled" };

export interface Task {
  id: number;
  change: Change;
  item: string;
  title: string;
  /** Unix seconds. */
  queued_at: number;
  state: TaskState;
  entry: HistoryEntry | null;
  history_error: string | null;
  /** Files an update downloads, each installed through its own review once the update is done (D61). */
  installs: InstallAfter[];
  /** The updates an update task carries out (`source:id`) and the removals it allowed, to plan them again. */
  updates: string[];
  allowed_removals: string[];
}

// Updates and holds (chunk 7.10).

/** What one source's updater can do. */
export interface UpdaterInfo {
  source: string;
  /** "Update all" takes its updates; the others are updated only when chosen. */
  in_update_all: boolean;
  /** Its tool keeps holds Housekeeper can change. */
  holds: boolean;
  takes_update_source: boolean;
}

/** A newer version of an installed package. */
export interface Update {
  source: string;
  /** The installed package's `id`. */
  id: string;
  name: string;
  installed: string | null;
  version: string;
  origin?: string;
  security?: boolean;
}

export type CheckStatus =
  | { state: "ok"; updates: number; data_from?: number; warnings?: string[] }
  | { state: "failed"; error: string };

export interface CheckReport extends SourceInfo {
  status: CheckStatus;
  elapsed_ms: number;
}

/** What a check of Housekeeper's own releases found, without asking any package manager (D76, D80). */
export interface OwnCheck {
  checked_at: number;
  /** Installed as a package or an AppImage Housekeeper keeps: only then can a release be compared. */
  found: boolean;
  installed?: string;
  update?: Update;
  /** Why it could not be checked. */
  error?: string;
}

export interface UpdateCheck {
  schema: number;
  /** Unix seconds. */
  checked_at: number;
  /** The sources that can tell, in platform order. */
  sources: CheckReport[];
  /** In source order, then by name. */
  updates: Update[];
  warnings?: string[];
}

/** What the package manager says an update takes, asked without root where it can. */
export interface UpdateSimulation {
  by: string;
  upgrades?: VersionChange[];
  installs?: VersionChange[];
  /** Package ids. */
  removes?: string[];
  refused?: string[];
}

/** A file an update downloads, installed in place of the package `replacing` (its id) through its own review. */
export interface InstallAfter {
  file: string;
  replacing: string;
}

export interface UpdatePlan {
  updates: Update[];
  steps: Step[];
  blockers?: string[];
  cautions?: string[];
  restart?: boolean;
  simulation?: UpdateSimulation;
  installs?: InstallAfter[];
  /** Packages the user allowed the update to remove after the root helper named them. */
  allowed_removals?: string[];
}

export interface SourcePlan extends SourceInfo {
  plan: UpdatePlan;
}

/** Updates checked afresh and planned, for review; carried out by `update` with its number. */
export interface UpdatesReview {
  review: number;
  /** The fresh check the plans come from, now the last check. */
  check: UpdateCheck;
  /** One per source, in platform order. */
  plans: SourcePlan[];
  /** Items asked for that have no update now. */
  unmatched?: string[];
  warnings?: string[];
  refusal: string | null;
  root_helper: string | null;
}

export interface ReleaseNotes {
  /** Where they come from: "`apt-get changelog`". */
  from: string;
  /** Plain text, shown as it is. */
  text: string;
}

export type NotesLookup =
  | { found: "update"; update: Update; notes?: ReleaseNotes; error?: string }
  | { found: "several"; updates: Update[] }
  | { found: "none" };

/** Holding an item at its version, or releasing it, for review; carried out by `hold` with its number. */
export interface HoldChangeReview {
  review: number;
  package: Package;
  /** `true` holds it, `false` releases it. */
  hold: boolean;
  plan: { steps: Step[]; blockers?: string[]; cautions?: string[] };
  refusal: string | null;
  root_helper: string | null;
}

// ---------- the environment (D62–D65) ----------

/** Who reads a startup file. */
export type Reader = "bash-login" | "bash-interactive" | "zsh-login" | "zsh-interactive" | "sh-login" | "fish" | "menu";

/** A line of a file (1-based). */
export interface Location {
  file: string;
  line: number;
}

/** What a line sets: a variable (no value when computed or a secret), a change to PATH, an alias, or a command. */
export type Sets =
  | { kind: "variable"; name: string; value?: string; secret?: boolean }
  | { kind: "path"; before: string[]; after: string[]; replaces: boolean }
  | { kind: "alias"; name: string; value: string }
  | { kind: "command" };

/** The installed item or known tool whose folder a line names. */
export interface AddedBy {
  title: string;
  /** Its `source:id`, when it is installed. */
  item?: string;
  folder: string;
}

/** One thing a startup file sets. */
export type Setting = Sets & {
  location: Location;
  /** The line as written; none when it sets a secret. */
  text?: string;
  seen_by: Reader[];
  conditional: boolean;
  computed: boolean;
  /** The lines that load its file. */
  loaded_from?: Location[];
  added_by?: AddedBy;
};

/** A folder of a worked-out PATH. */
export interface PathFolder {
  folder: string;
  /** The line that puts it there; none for the PATH a login starts with. */
  from?: Location;
  conditional: boolean;
  exists: boolean;
  /** Where the same folder comes earlier (its index), so this one never counts. */
  same_as?: number;
}

/** A line that may change PATH in a way only running it would tell. */
export interface Uncertain {
  location: Location;
  why: "computed" | "function" | "command";
}

/** One shell's PATH (or the menu apps'), worked out from its startup files. */
export interface ShellPath {
  reader: Reader;
  folders: PathFolder[];
  uncertain?: Uncertain[];
}

export interface SessionVariable {
  name: string;
  value?: string;
  secret?: boolean;
  from_files: boolean;
}

export interface SessionFolder {
  folder: string;
  exists: boolean;
  same_as?: number;
  from_files: boolean;
}

/** What the running session has: the app's own environment and what the menu apps get now. */
export interface Session {
  here: SessionVariable[];
  menu: SessionVariable[] | null;
  path: SessionFolder[];
  menu_path: SessionFolder[] | null;
}

export interface Environment {
  settings: Setting[];
  files: { path: string; seen_by: Reader[] }[];
  paths: ShellPath[];
  session?: Session;
  warnings: string[];
}

/** Who gets an entry of Housekeeper's. */
export type Reach = "everywhere" | "shells" | "menu";

/** A change to the environment, as the user asks for it (D63). */
export type EnvChange =
  /** A review of a secret's leaves `value` out and says `secret` (D65). `profile`: in that profile alone (D81). */
  | { kind: "set-variable"; name: string; value: string; reach?: Reach; profile?: string; secret?: true }
  | { kind: "unset-variable"; name: string; profile?: string }
  | { kind: "set-alias"; name: string; value: string; profile?: string }
  | { kind: "unset-alias"; name: string; profile?: string }
  | { kind: "add-path"; folder: string; end: boolean; moves: boolean; reach?: Reach; profile?: string }
  | { kind: "remove-path"; folder: string; profile?: string }
  | { kind: "drop-repeats"; folder: string }
  | { kind: "share"; name: string; alias?: boolean; reach: Reach }
  | { kind: "move-to-keyring"; name: string }
  | { kind: "create-profile"; name: string; note?: string; from?: string }
  | { kind: "delete-profile"; name: string }
  | { kind: "rename-profile"; from: string; to: string }
  /** `null` goes back to the default. */
  | { kind: "use-profile"; name: string | null };

/** One entry of a profile; a secret's value is never sent (D65). */
export type ProfileEntry =
  | { kind: "variable"; name: string; value: string | null; secret: boolean; reach: Reach }
  | { kind: "alias"; name: string; value: string }
  | { kind: "path"; folder: string; end: boolean; reach: Reach };

export interface ProfileView {
  name: string;
  note: string;
  entries: ProfileEntry[];
}

/** The profiles (D81): sets of entries Housekeeper writes to the startup files only while the profile is active. */
export interface Profiles {
  schema: number;
  /** `null`: the default alone. */
  active: string | null;
  profiles: ProfileView[];
  /** Housekeeper's own files: a setting read from one of them was written by Housekeeper. */
  own_files: string[];
}

/** A line a change writes, replaces or takes out; `line` is none in a file Housekeeper writes whole. */
export interface LineChange {
  file: string;
  line?: number;
  old?: string;
  new?: string;
}

/** A change to the startup files, planned for review; carried out by `change_environment` with its number. */
export interface EnvChangeReview {
  review: number;
  change: EnvChange;
  lines: LineChange[];
  steps: Step[];
  blockers: string[];
  cautions: string[];
  refusal: string | null;
}

/** What a suggested fix is for (D64). */
export type Finding =
  | { kind: "bash-only"; name: string; alias?: boolean }
  | { kind: "menu-lacks"; name: string }
  | { kind: "library-path" }
  | { kind: "repeated"; folder: string }
  | { kind: "missing"; folder: string; file?: boolean }
  | { kind: "hides"; name: string; program: string; runs: string }
  | { kind: "obsolete"; name: string; command: string }
  | { kind: "plain-secret"; name: string };

/** A finding and the change that fixes it, planned. */
export type Suggestion = Finding & {
  id: string;
  lines: Location[];
  review: { change: EnvChange; lines: LineChange[]; steps: Step[]; blockers: string[]; cautions: string[] };
};

/** The Environment view's data: what the files set, and the fixes suggested. */
export interface EnvironmentView {
  environment: Environment;
  suggestions: { suggestions: Suggestion[]; warnings: string[] };
}

/** Why a source owns a file. */
export type Evidence =
  | { kind: "listed-file"; path: string; packages: string[] }
  | { kind: "inside-install"; path: string; location: string }
  | { kind: "inside-folder"; path: string; folder: string };

/** One program found for a command, the symlinks it goes through, and who installed it. */
export interface Found {
  path: string;
  links: string[];
  owner: { source: SourceInfo; package: Package | null; evidence: Evidence } | null;
}

/** What runs for a command: its aliases, then every program of that name on the PATH, the first one running. */
export interface Which {
  command: string;
  aliases: Setting[];
  programs: { query: string; found: Found[]; warnings: string[] };
}

/** Undoing a change of the history, for review; carried out by `undo` with its number. */
export interface UndoChangeReview {
  review: number;
  /** Its place in the history, the oldest being 1. */
  number: number;
  entry: HistoryEntry;
  steps: Step[];
  blockers: string[];
  refusal: string | null;
}

// ---------- housekeeping: storage, cleanup, startup and defaults (D67–D72) ----------

/** Where a sign that an app was used came from. */
export type SignFrom = "folders" | "documents";

/** The latest sign that an app was used (D74): not proof that it is, and no sign is not proof that it is not. */
export interface LastSign {
  /** Seconds since the Unix epoch. */
  at: number;
  from: SignFrom;
}

/** What a sign of use says, for people. */
export function signText(from: SignFrom): string {
  return from === "folders" ? "something in its own folders was written then" : "it last opened a document then";
}

/** A folder of an item that takes disk, as the storage view lists it. */
export interface StorageFolder {
  path: string;
  kind: LeftoverKind;
  bytes: number;
  /** False when only part of it was counted: `bytes` is a lower bound. */
  complete: boolean;
  /** When anything in it was last written (seconds since the Unix epoch); only when it was looked at to the end. */
  last_written?: number;
  /** Other items that use the same folder (it is counted once in the totals). */
  shared_with?: string[];
}

/** One installed item and what it takes: its own files where its source knows them, and its folders. */
export interface StorageItem {
  source: string;
  id: string;
  name: string;
  /** An app or tool installed on purpose, which Installed lists by default; not a library, runtime or component. */
  listed: boolean;
  /** `null` when the source reports no size. */
  installed_bytes: number | null;
  /** The latest sign that it was used; absent when there is none, which does not mean it is unused (D74). */
  last_sign?: LastSign;
  folders: StorageFolder[];
  total_bytes: number;
}

export interface SourceStorage {
  id: string;
  label: string;
  items: number;
  installed_bytes: number | null;
  folders_bytes: number;
}

/** Where the disk goes (`storage`), biggest first. */
export interface Storage {
  schema: number;
  /** Seconds since the Unix epoch. */
  measured_at: number;
  items: StorageItem[];
  sources: SourceStorage[];
  installed_bytes: number;
  folders_bytes: number;
  /** Items no source reports a size for and that have no folder: in no total. */
  unmeasured: number;
  warnings?: string[] | null;
}

/** An app that is no longer installed, and the folders it left. */
export interface RemovedItem {
  /** `source:id`. */
  key: string;
  source: string;
  name: string;
  title: string | null;
  /** Seconds since the Unix epoch. */
  last_seen: number;
  /** Largest first. */
  folders: Leftover[];
}

/** What a removal's leftovers rule preselects (D38): a cache nothing else may use. */
export function leftoverPreselected(folder: Leftover): boolean {
  return folder.kind === "cache" && !(folder.also_used_by?.length ?? 0) && !folder.unseen_copies;
}

export interface LeftoversView {
  /** Names this listing in `clean_leftovers`. */
  review: number;
  removed: { items: RemovedItem[]; warnings?: string[] };
}

export type CacheKind = "package-manager" | "unnamed";

/** How a cache is cleaned: its folders go to the Trash, or the system's package tool empties it (as root). */
export type CacheClean = { how: "trash" } | { how: "tool"; tool: string; argv: string[] };

export interface Cache {
  /** `apt`, `npm`, `folder:ms-playwright`. */
  id: string;
  kind: CacheKind;
  label: string;
  folders: Leftover[];
  clean: CacheClean;
  /** When anything in it was last written (seconds since the Unix epoch); only for folders nobody is named after. */
  last_written?: number;
  /** What cleaning does not take (the tool keeps what is installed). */
  keeps?: string;
  /** Ticked unless the user says otherwise. */
  selected: boolean;
}

export interface CachesView {
  review: number;
  caches: { entries: Cache[]; warnings?: string[] };
  /** Why the system tool's cache cannot be cleaned here (the root helper cannot be reached). */
  root_helper: string | null;
}

export interface Orphan {
  key: string;
  name: string;
  version: string | null;
  size_bytes: number | null;
}

export interface OrphanSet {
  source: string;
  label: string;
  /** Who said they are orphans. */
  by: string;
  packages: Orphan[];
  /** Listed by the tool and left out: protected packages. */
  kept?: { key: string; name: string; why: string }[];
  plan: { tier: Tier; steps: Step[]; blockers?: string[]; simulation?: { by: string; removes: string[]; refused?: string[] } };
}

export interface OrphansView {
  review: number;
  orphans: { sets: OrphanSet[]; warnings?: string[] };
  root_helper: string | null;
}

export type StartupKind = "autostart" | "user-unit";

export interface StartupEntry {
  /** `autostart:foo.desktop`, `unit:pipewire.service`. */
  id: string;
  kind: StartupKind;
  name: string;
  command: string | null;
  /** The file that decides it. */
  file: string;
  from: "user" | "system";
  enabled: boolean;
  off_because: string | null;
  /** `null` when no source accounts for the file: you or a program made it. */
  owner: { source: string; key: string | null; name: string } | null;
}

export interface Startup {
  schema: number;
  /** Entries that start first. */
  entries: StartupEntry[];
  warnings?: string[];
}

/** An app that opens a type. */
export interface DefaultApp {
  /** The desktop entry ID. */
  id: string;
  name: string | null;
  item: string | null;
  item_name: string | null;
}

export type DefaultHow = { how: "chosen"; file: string; user: boolean } | { how: "first" };

export interface DefaultEntry {
  mime: string;
  app: DefaultApp | null;
  how: DefaultHow | null;
  others: DefaultApp[];
  /** One of the common types. */
  common: boolean;
}

export interface Defaults {
  schema: number;
  entries: DefaultEntry[];
}

/** Turning something that starts at login on or off, for review; carried out by `change_startup` with its number. */
export interface StartupChangeReview {
  review: number;
  entry: Omit<StartupEntry, "owner">;
  /** `true` turns it on. */
  enable: boolean;
  steps: Step[];
  blockers: string[];
  cautions: string[];
  refusal: string | null;
}

/** Choosing the app that opens a type, for review; carried out by `change_default` with its number. */
export interface DefaultChangeReview {
  review: number;
  mime: string;
  /** The desktop entry ID chosen. */
  app: string;
  app_name: string | null;
  /** The app that opens the type now. */
  now: DefaultApp | null;
  steps: Step[];
  blockers: string[];
  cautions: string[];
  refusal: string | null;
}
