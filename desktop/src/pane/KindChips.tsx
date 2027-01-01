import { useMemo } from 'react';
import type { Entry } from '../entry';
import { GROUPS, kindOf, MEDIA_GROUPS, type Group } from '../kinds';

interface KindChipsProps {
  /** All that could be shown, whatever kind is chosen. */
  entries: readonly Entry[];
  group: Group | null;
  onGroup: (group: Group | null) => void;
}

const CHIPS = [...GROUPS, ...MEDIA_GROUPS];
/** Looked up once for each file: this is counted again with each letter of a search. */
const known = new WeakMap<Entry, Group>();

export function groupOf(entry: Entry): Group {
  let group = known.get(entry);
  if (!group) {
    group = kindOf(entry.name).group;
    known.set(entry, group);
  }
  return group;
}

/** The kinds of files that are here, to see only one of them. */
export function KindChips({ entries, group, onGroup }: KindChipsProps) {
  const counts = useMemo(() => {
    const sums = new Map<Group, number>();
    for (const entry of entries) {
      if (entry.isFolder) continue;
      const own = groupOf(entry);
      sums.set(own, (sums.get(own) ?? 0) + 1);
    }
    return sums;
  }, [entries]);
  return (
    <>
      <button type="button" className="chip" aria-pressed={group === null} onClick={() => onGroup(null)}>
        All
      </button>
      {CHIPS.filter(([key]) => counts.has(key) || key === group).map(([key, label]) => (
        <button key={key} type="button" className="chip" aria-pressed={group === key} onClick={() => onGroup(group === key ? null : key)}>
          {label} <span>{(counts.get(key) ?? 0).toLocaleString('en-US')}</span>
        </button>
      ))}
    </>
  );
}
