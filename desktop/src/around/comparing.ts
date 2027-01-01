import type { Entry } from '../entry';
import { collator } from '../kinds';

/** `other`: of the same time but not of the same size, or a folder on one side and a file on the other. */
export type Difference = 'only-left' | 'only-right' | 'newer-left' | 'newer-right' | 'other' | 'same';

export interface Pair {
  name: string;
  isFolder: boolean;
  left: Entry | null;
  right: Entry | null;
  difference: Difference;
}

/** Some drives only keep every second second. */
const TOLERANCE_MS = 2000;

function differenceOf(left: Entry, right: Entry): Difference {
  if (left.isFolder !== right.isFolder) return 'other';
  // The time of a folder says nothing about what is in it.
  if (left.isFolder) return 'same';
  const later = left.modified - right.modified;
  if (Math.abs(later) > TOLERANCE_MS) return later > 0 ? 'newer-left' : 'newer-right';
  return left.size === right.size ? 'same' : 'other';
}

/** What is in two folders, by name without regard to case: folders first, in the order of their names. */
export function compareFolders(left: readonly Entry[], right: readonly Entry[]): Pair[] {
  const waiting = new Map<string, Entry[]>();
  for (const entry of right) {
    const key = entry.name.toLowerCase();
    const same = waiting.get(key);
    if (same) same.push(entry);
    else waiting.set(key, [entry]);
  }
  /** Takes the partner of an entry out of those that wait. */
  const partnerOf = ({ name }: Entry, isExact: boolean): Entry | null => {
    const same = waiting.get(name.toLowerCase());
    const at = same ? (isExact ? same.findIndex((other) => other.name === name) : 0) : -1;
    return same && at >= 0 ? (same.splice(at, 1)[0] ?? null) : null;
  };
  // Where the case of letters counts, `a` and `A` can both be there: first those that are the same.
  const exact = left.map((entry) => partnerOf(entry, true));
  const pairs: Pair[] = left.map((entry, at) => {
    const partner = exact[at] ?? partnerOf(entry, false);
    return { name: entry.name, isFolder: entry.isFolder, left: entry, right: partner, difference: partner ? differenceOf(entry, partner) : 'only-left' };
  });
  for (const rest of waiting.values()) {
    for (const entry of rest) pairs.push({ name: entry.name, isFolder: entry.isFolder, left: null, right: entry, difference: 'only-right' });
  }
  return pairs.sort((a, b) => Number(b.isFolder) - Number(a.isFolder) || collator.compare(a.name, b.name));
}
