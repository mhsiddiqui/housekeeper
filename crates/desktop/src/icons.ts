// Apps' real icons, asked from the backend in batches and kept for the session.

/** The most names one `icons` call takes. */
export const ICON_BATCH = 512;

/** Answers icon names with `data:` URIs for the ones found; names not found are absent. */
export type IconFetcher = (names: string[]) => Promise<Record<string, string>>;

/**
 * Icons by name. Names wanted in the same moment go out together, in batches of at most `ICON_BATCH`; each name is
 * asked once: a name the backend did not find stays without an icon. A call that fails is forgotten, so its names are
 * asked again the next time they are wanted.
 */
export class IconStore {
  private readonly found = new Map<string, string>();
  /** Asked, or waiting to be. */
  private readonly asked = new Set<string>();
  private pending: string[] = [];
  private readonly listeners = new Set<() => void>();

  constructor(
    private readonly fetch: IconFetcher,
    private readonly schedule: (flush: () => void) => void = (flush) => setTimeout(flush, 0),
  ) {}

  /** The icon's `data:` URI, once found. */
  get = (name: string): string | undefined => this.found.get(name);

  /** Calls `listener` whenever icons arrive; returns the unsubscribe function. */
  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** Asks for `name` soon, unless it was asked already. */
  want(name: string): void {
    if (name === "" || this.asked.has(name)) return;
    this.asked.add(name);
    this.pending.push(name);
    if (this.pending.length === 1) this.schedule(() => void this.flush());
  }

  /** Sends every name wanted so far, one batch after the other. */
  async flush(): Promise<void> {
    const names = this.pending;
    this.pending = [];
    for (let start = 0; start < names.length; start += ICON_BATCH) {
      const batch = names.slice(start, start + ICON_BATCH);
      let answer: Record<string, string>;
      try {
        answer = await this.fetch(batch);
      } catch {
        for (const name of batch) this.asked.delete(name);
        continue;
      }
      let changed = false;
      for (const name of batch) {
        const uri = answer[name];
        if (typeof uri !== "string") continue;
        this.found.set(name, uri);
        changed = true;
      }
      if (changed) for (const listener of this.listeners) listener();
    }
  }
}
