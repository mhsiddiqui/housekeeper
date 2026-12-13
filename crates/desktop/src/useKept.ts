import { useEffect, useRef, useState } from "react";
import { errorMessage } from "./api";
import { MAX_AGE_SECONDS, needsLoad } from "./kept";

/** A result the app keeps while other views are open, and whether it is being read again. */
export interface Kept<T> {
  data: T | null;
  error: string | null;
  /** A read is under way; `data`, when there is some, is the previous result and stays on screen. */
  loading: boolean;
  /** When `data` was made (Unix seconds); `null` when there is none. */
  at: number | null;
  /** Reads it again now. */
  reload: () => void;
}

interface Options<T> {
  /** A quick read of a result stored earlier, shown while `load` runs (and enough when it is recent). */
  first?: () => Promise<T | null>;
  /** When a result was made, if it says; otherwise the time `load` finished. */
  madeAt?: (data: T) => number;
  maxAge?: number;
}

const nowSeconds = () => Math.floor(Date.now() / 1000);

/**
 * Keeps what `load` reads, so a view that shows it opens on the last result at once instead of reading it again each
 * time. It is read when `active` first becomes true, and again when `active` is true and a change ended (`version`
 * changed), `reload` was called, the last read failed, or the result is older than `maxAge`. A result that arrives
 * after another read began is ignored. `load` and `first` are the api functions, which never change.
 */
export function useKept<T>(
  load: () => Promise<T | null>,
  active: boolean,
  version: number,
  options: Options<T> = {},
): Kept<T> {
  const { first, madeAt, maxAge = MAX_AGE_SECONDS } = options;
  const [state, setState] = useState<{ data: T | null; error: string | null; loading: boolean; at: number | null }>({
    data: null,
    error: null,
    loading: false,
    at: null,
  });
  const [again, setAgain] = useState(0);
  const latest = useRef(state);
  const seen = useRef({ version, again: 0 });
  const reads = useRef(0);

  useEffect(() => {
    latest.current = state;
  });

  useEffect(() => {
    if (!active) return;
    const now = nowSeconds();
    const { data, error, at } = latest.current;
    const known = { hasData: data !== null, failed: error !== null, at, seenVersion: seen.current.version, seenAgain: seen.current.again };
    if (!needsLoad(known, version, again, now, maxAge)) return;
    const read = ++reads.current;
    seen.current = { version, again };
    setState((previous) => ({ ...previous, loading: true, error: null }));
    void (async () => {
      try {
        if (data === null && first) {
          const stored = await first();
          if (read !== reads.current) return;
          if (stored !== null) {
            const madeThen = madeAt ? madeAt(stored) : null;
            const recent = !needsLoad({ hasData: true, failed: false, at: madeThen, seenVersion: version, seenAgain: again }, version, again, nowSeconds(), maxAge);
            setState({ data: stored, error: null, loading: !recent, at: madeThen });
            if (recent) return;
          }
        }
        const fresh = await load();
        if (read !== reads.current) return;
        setState((previous) =>
          fresh === null
            ? { ...previous, loading: false, at: nowSeconds() }
            : { data: fresh, error: null, loading: false, at: madeAt ? madeAt(fresh) : nowSeconds() },
        );
      } catch (failure) {
        if (read === reads.current) setState((previous) => ({ ...previous, loading: false, error: errorMessage(failure) }));
      }
    })();
    // `load`, `first` and `madeAt` never change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, version, again]);

  return { ...state, reload: () => setAgain((n) => n + 1) };
}
