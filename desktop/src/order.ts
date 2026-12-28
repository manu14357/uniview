import type { Entry } from './entry';
import { canShow, collator, kindOf } from './kinds';

export interface BrowserSettings {
  layout: 'grid' | 'list';
  sort: 'name' | 'modified' | 'size' | 'kind';
  isReversed: boolean;
  /** Also files that UniView cannot show. */
  showsAll: boolean;
  hasDetails: boolean;
}

const COMPARE: Record<BrowserSettings['sort'], (a: Entry, b: Entry) => number> = {
  name: (a, b) => collator.compare(a.name, b.name),
  modified: (a, b) => b.modified - a.modified,
  size: (a, b) => b.size - a.size,
  kind: (a, b) => collator.compare(kindOf(a.name).label, kindOf(b.name).label),
};

/** Folders first, and then the files in the order that the user wants. */
export function inOrder(entries: Entry[], { sort, isReversed, showsAll }: BrowserSettings): Entry[] {
  const turn = isReversed ? -1 : 1;
  return entries
    .filter(({ isFolder, name }) => isFolder || showsAll || canShow(name))
    .sort((a, b) => Number(b.isFolder) - Number(a.isFolder) || turn * COMPARE[sort](a, b) || collator.compare(a.name, b.name));
}
