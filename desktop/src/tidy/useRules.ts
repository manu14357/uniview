import { useCallback, useMemo } from 'react';
import { useStored } from '../basket/useStored';
import { goodStore, keyOf, packedStore, setOf, withSet, type RuleSet } from './rules';

export const STORE = 'tidy';

/** The rules of a folder. They are kept in the app as they are typed, and change nothing by themselves. */
export function useRules(path: string) {
  const { value: store, change, isFull } = useStored(STORE, goodStore, packedStore);
  const set = useMemo(() => setOf(store, path), [store, path]);
  /** Those of other folders, the one used last first. */
  const others = useMemo(() => [...store.values()].filter((one) => keyOf(one.path) !== keyOf(path)).reverse(), [store, path]);
  const changeSet = useCallback((next: (now: RuleSet) => Partial<RuleSet>) => change((now) => withSet(now, { ...setOf(now, path), ...next(setOf(now, path)), path })), [change, path]);
  return { set, others, change: changeSet, isFull };
}

/** All rules, to be saved together with the settings. */
export function keptRules(): RuleSet[] {
  try {
    return packedStore(goodStore(JSON.parse(localStorage.getItem(STORE) ?? 'null')));
  } catch {
    return [];
  }
}

/** Takes the rules out of a file with settings. Those of other folders stay. Gives for how many folders there were some. */
export function takeRules(text: string): number {
  try {
    const given = goodStore((JSON.parse(text) as { tidy?: unknown }).tidy);
    if (!given.size) return 0;
    localStorage.setItem(STORE, JSON.stringify(packedStore(new Map([...goodStore(keptRules()), ...given]))));
    return given.size;
  } catch {
    return 0;
  }
}
