// When a result the app keeps (Storage, the Cleanup lists) is read again, without React.

/** How old a kept result may be before it is read again when its view is shown: ten minutes. */
export const MAX_AGE_SECONDS = 10 * 60;

/** What is known about a kept result. */
export interface KeptState {
  /** There is a result to show. */
  hasData: boolean;
  /** The last read failed. */
  failed: boolean;
  /** When it was made (Unix seconds); `null` when that is not known. */
  at: number | null;
  /** The `version` and the number of refreshes asked for that it answers. */
  seenVersion: number;
  seenAgain: number;
}

/**
 * Whether a kept result must be read again now: there is none, the last read failed, a change ended (`version`) or a
 * refresh was asked for (`again`) since it was read, or it is older than `maxAge` seconds. Otherwise it is shown as it
 * is, at once.
 */
export function needsLoad(state: KeptState, version: number, again: number, now: number, maxAge = MAX_AGE_SECONDS): boolean {
  if (!state.hasData || state.failed) return true;
  if (state.seenVersion !== version || state.seenAgain !== again) return true;
  return state.at === null || now - state.at > maxAge;
}
