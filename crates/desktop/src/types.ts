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
