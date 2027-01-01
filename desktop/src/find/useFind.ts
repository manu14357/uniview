import { useEffect, useMemo, useState } from 'react';
import { parseSearch } from '../state/filter';
import { nextNumber } from '../state/numbers';
import { useHeard } from '../state/useHeard';
import { findApi, type FindState, type Found } from './api';
import { isAsking } from './words';

/** After the last key. */
const WAIT_MS = 30;
const MOST = 200;

/** What the index of all names has and does. `null` until that is known. */
export function useFindState(): FindState | null {
  const [state, setState] = useState<FindState | null>(null);
  useHeard<FindState>('find-state', setState);
  useEffect(() => {
    let isCurrent = true;
    findApi.state().then(
      // What was heard in the meantime is newer.
      (given) => isCurrent && setState((now) => now ?? given),
      () => undefined,
    );
    return () => {
      isCurrent = false;
    };
  }, []);
  return state;
}

/** Looks for what is typed while it is typed. What was found before stays until there is something new. */
export function useFind(text: string): { found: Found | null; isSearching: boolean; problem: string; state: FindState | null } {
  const state = useFindState();
  const [answer, setAnswer] = useState<{ key: string; found: Found | null; problem: string } | null>(null);
  const wanted = useMemo(() => {
    const query = parseSearch(text);
    return isAsking(query) ? JSON.stringify(query) : '';
  }, [text]);
  const isOff = state?.isOn === false;
  // Files that came in the meantime are found, too.
  const names = state?.names ?? 0;

  useEffect(() => {
    if (!wanted || isOff) {
      setAnswer(null);
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(() => {
      findApi.find(nextNumber(), JSON.parse(wanted) as Parameters<typeof findApi.find>[1], MOST).then(
        (found) => isCurrent && !found.isStopped && setAnswer({ key: wanted, found, problem: '' }),
        (cause) => isCurrent && setAnswer({ key: wanted, found: null, problem: String(cause) }),
      );
    }, WAIT_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [wanted, isOff, names]);

  if (!wanted || isOff) return { found: null, isSearching: false, problem: '', state };
  return { found: answer?.found ?? null, isSearching: answer?.key !== wanted, problem: answer?.key === wanted ? answer.problem : '', state };
}
