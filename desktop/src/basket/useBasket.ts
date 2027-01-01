import { useCallback, useMemo } from 'react';
import type { Entry } from '../entry';
import { addTo, goodBasket, movedIn, takeFrom } from './basket';
import { useStored } from './useStored';

const asIs = (entries: readonly Entry[]) => entries;

/** Files collected from several folders. They stay where they are: the basket only knows their places. */
export function useBasket() {
  const { value: entries, latest, change } = useStored('basket', goodBasket, asIs);
  /** Gives how many are new in it: none of those that are there already, or that it has no room for. */
  const add = useCallback(
    (more: readonly Entry[]): number => {
      const before = latest.current.length;
      change((now) => addTo(now, more));
      return latest.current.length - before;
    },
    [change, latest],
  );
  const take = useCallback((paths: readonly string[]) => change((now) => takeFrom(now, paths)), [change]);
  const clear = useCallback(() => change(() => []), [change]);
  /** To be told after a file or folder got another name or place. */
  const moved = useCallback((from: string, to: string) => change((now) => movedIn(now, from, to)), [change]);
  return useMemo(() => ({ entries: entries as Entry[], add, take, clear, moved }), [entries, add, take, clear, moved]);
}
