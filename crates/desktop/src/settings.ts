// The page's own settings, kept in localStorage (the backend has none), and the theme they pick.

export type Theme = "system" | "dark" | "light";

export interface Settings {
  theme: Theme;
  /** Source IDs hidden from Installed; they are still scanned. */
  hiddenSources: string[];
  /** The Library's "Show components" toggle when the app starts. */
  showComponents: boolean;
  /** First-run setup was finished or skipped. */
  setupDone: boolean;
}

export const DEFAULT_SETTINGS: Settings = { theme: "system", hiddenSources: [], showComponents: false, setupDone: false };

const KEYS: Record<keyof Settings, string> = {
  theme: "housekeeper.theme",
  hiddenSources: "housekeeper.hiddenSources",
  showComponents: "housekeeper.showComponents",
  setupDone: "housekeeper.setupDone",
};

const THEMES: readonly string[] = ["system", "dark", "light"] satisfies Theme[];

/** The storage the settings live in: `localStorage`, or `null` where there is none. */
export type SettingsStore = Pick<Storage, "getItem" | "setItem">;

function read(store: SettingsStore | null, key: string): string | null {
  try {
    return store?.getItem(key) ?? null;
  } catch {
    // Storage can refuse access (disabled, or a broken profile); the defaults stand.
    return null;
  }
}

function parseBoolean(raw: string | null, fallback: boolean): boolean {
  return raw === "true" ? true : raw === "false" ? false : fallback;
}

function parseIds(raw: string | null): string[] {
  if (raw === null) return [];
  try {
    const value: unknown = JSON.parse(raw);
    if (!Array.isArray(value)) return [];
    return [...new Set(value.filter((id): id is string => typeof id === "string" && id !== ""))];
  } catch {
    return [];
  }
}

/** The stored settings; anything missing or unreadable is its default. */
export function readSettings(store: SettingsStore | null): Settings {
  const theme = read(store, KEYS.theme);
  return {
    theme: theme !== null && THEMES.includes(theme) ? (theme as Theme) : DEFAULT_SETTINGS.theme,
    hiddenSources: parseIds(read(store, KEYS.hiddenSources)),
    showComponents: parseBoolean(read(store, KEYS.showComponents), DEFAULT_SETTINGS.showComponents),
    setupDone: parseBoolean(read(store, KEYS.setupDone), DEFAULT_SETTINGS.setupDone),
  };
}

/** Stores one setting; a store that refuses leaves it for this session only. */
export function writeSetting<K extends keyof Settings>(store: SettingsStore | null, key: K, value: Settings[K]): void {
  const raw = key === "theme" ? String(value) : JSON.stringify(value);
  try {
    store?.setItem(KEYS[key], raw);
  } catch {
    // Full or refused: the setting still applies until the app closes.
  }
}

/** `localStorage` when the page may use it. */
export function browserStore(): SettingsStore | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

const PREFERS_LIGHT = "(prefers-color-scheme: light)";

/** The theme shown: "system" follows the desktop's light or dark preference. */
export function resolveTheme(theme: Theme, prefersLight: boolean): "dark" | "light" {
  return theme === "system" ? (prefersLight ? "light" : "dark") : theme;
}

/** Shows `theme` now; the stylesheet reads `data-theme` on `<html>`. */
export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = resolveTheme(theme, window.matchMedia(PREFERS_LIGHT).matches);
}

/** Applies `theme`, and with "system" again each time the desktop's preference changes. Returns the stop function. */
export function followTheme(theme: Theme): () => void {
  applyTheme(theme);
  if (theme !== "system") return () => {};
  const query = window.matchMedia(PREFERS_LIGHT);
  const onChange = () => applyTheme(theme);
  query.addEventListener("change", onChange);
  return () => query.removeEventListener("change", onChange);
}
