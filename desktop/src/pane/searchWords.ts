import type { Entry } from '../entry';
import { extensionOf, GROUPS } from '../kinds';
import { matcher } from '../state/filter';
import type { SearchQuery } from '../types';

export type Condition = 'kind' | 'size' | 'date';

/** What the small menu beside the search offers, and the word that each writes into the field. */
export const CONDITIONS: { condition: Condition; choices: [value: string, label: string][] }[] = [
  { condition: 'kind', choices: [...GROUPS, ['folder', 'Folders'] as [string, string]] },
  {
    condition: 'size',
    choices: [
      ['<1mb', 'Smaller than 1 MB'],
      ['>10mb', 'Larger than 10 MB'],
      ['>100mb', 'Larger than 100 MB'],
      ['>1gb', 'Larger than 1 GB'],
    ],
  },
  {
    condition: 'date',
    choices: [
      ['today', 'Changed today'],
      ['week', 'Changed this week'],
      ['month', 'Changed this month'],
      ['year', 'Changed this year'],
    ],
  },
];

const wordOf = (condition: Condition) => new RegExp(`(?:^|\\s+)${condition}:(\\S*)`, 'gi');

/** What is asked for of a condition, or nothing. */
export const valueOf = (text: string, condition: Condition): string => wordOf(condition).exec(text)?.[1].toLowerCase() ?? '';

/** The text with another value for a condition. Nothing takes it out. */
export function withValue(text: string, condition: Condition, value: string): string {
  const rest = text.replace(wordOf(condition), '').trim();
  return [rest, value && `${condition}:${value}`].filter(Boolean).join(' ');
}

/** Whether all folders below are gone through for it, as useSearch decides: one letter finds nearly everything. */
export const isEnough = ({ words, extensions, isFoldersOnly, minSize, maxSize, since, until }: SearchQuery) =>
  words.replace(/[*?\s]/g, '').length >= 2 || extensions.length > 0 || isFoldersOnly === true || [minSize, maxSize, since, until].some((value) => value !== undefined);

/** The same search for entries that are here already. */
export function fits(query: SearchQuery): (entry: Entry) => boolean {
  const hasWords = matcher(query.words);
  const endings = new Set(query.extensions);
  const { isFoldersOnly, minSize = 0, maxSize = Infinity, since = -Infinity, until = Infinity } = query;
  const isOfFile = endings.size > 0 || query.minSize !== undefined || query.maxSize !== undefined;
  return (entry) => {
    if (entry.isFolder ? isOfFile : isFoldersOnly) return false;
    if (entry.modified < since || entry.modified > until) return false;
    if (!entry.isFolder && (entry.size < minSize || entry.size > maxSize)) return false;
    if (endings.size && !endings.has(extensionOf(entry.name))) return false;
    return hasWords(entry.name);
  };
}
