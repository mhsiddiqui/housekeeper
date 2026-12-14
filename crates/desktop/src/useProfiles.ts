import { useCallback, useEffect, useState } from "react";
import { errorMessage, profiles } from "./api";
import type { Profiles } from "./types";
import type { Kept } from "./useKept";

/**
 * The profiles (D81): read when the Environment view opens and again when `version` changes (a change to the
 * environment ended) or on `reload`. It is one small file of Housekeeper's own, so it is read each time, not kept.
 */
export function useProfiles(version: number): Kept<Profiles> {
  const [state, setState] = useState<{ data: Profiles | null; error: string | null; loading: boolean; at: number | null }>({
    data: null,
    error: null,
    loading: false,
    at: null,
  });
  const [again, setAgain] = useState(0);

  useEffect(() => {
    let current = true;
    setState((previous) => ({ ...previous, loading: true, error: null }));
    profiles().then(
      (data) => {
        if (current) setState({ data, error: null, loading: false, at: Math.floor(Date.now() / 1000) });
      },
      (failure: unknown) => {
        if (current) setState((previous) => ({ ...previous, loading: false, error: errorMessage(failure) }));
      },
    );
    return () => {
      current = false;
    };
  }, [version, again]);

  const reload = useCallback(() => setAgain((n) => n + 1), []);
  return { ...state, reload };
}
