import { ACCEPTED_EXTENSIONS } from '../../../src/core/formats';
import type { Entry } from '../entry';
import { GROUPS, kindOf, type Group } from '../kinds';
import type { SearchQuery } from '../types';
import { daysAround } from './days';

/** Small letters, and each accent in one piece with its letter: macOS gives names in two. */
const plain = (text: string) => text.normalize('NFC').toLowerCase();

const escaped = (text: string) => text.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/** One word. With `*` or `?` it has to fit the whole name, so that `*.stp` finds no `a.stp.txt`. */
function wordMatcher(word: string): (name: string) => boolean {
  if (!/[*?]/.test(word)) return (name) => name.includes(word);
  const pattern = new RegExp(`^${word.split(/(\*+|\?)/).map((piece) => (piece.startsWith('*') ? '.*' : piece === '?' ? '.' : escaped(piece))).join('')}$`, 'su');
  return (name) => pattern.test(name);
}

/** Whether a name has all of the words, in large or small letters. */
export function matcher(words: string): (name: string) => boolean {
  const all = plain(words).split(/\s+/).filter(Boolean).map(wordMatcher);
  if (!all.length) return () => true;
  return (name) => {
    const small = plain(name);
    return all.every((isIn) => isIn(small));
  };
}

const UNITS: Record<string, number> = { '': 1, b: 1, k: 1e3, kb: 1e3, m: 1e6, mb: 1e6, g: 1e9, gb: 1e9, t: 1e12, tb: 1e12 };

/** `>10mb`, `<1gb`, `5mb..10mb`; without a sign it is the least size. */
function sizeRange(text: string): Pick<SearchQuery, 'minSize' | 'maxSize'> | null {
  const bytesOf = (size: string) => {
    const [, value = '', unit = ''] = /^(\d+(?:[.,]\d+)?)([kmgt]?b?)$/.exec(size) ?? [];
    return !value ? null : Math.round(Number(value.replace(',', '.')) * UNITS[unit]);
  };
  const [from, to] = text.split('..');
  if (to !== undefined) {
    const [minSize, maxSize] = [bytesOf(from), bytesOf(to)];
    return minSize === null || maxSize === null ? null : { minSize, maxSize };
  }
  const size = bytesOf(text.replace(/^[<>]=?/, ''));
  if (size === null) return null;
  return text.startsWith('<') || size === 0 ? { maxSize: size } : { minSize: size };
}

/** `today`, `yesterday`, `week`, `month`, `year`, `2026`, `2026-05` or `2026-05-12`, on the calendar here. */
function dateRange(text: string): Pick<SearchQuery, 'since' | 'until'> | null {
  const { today, yesterday, week, month, year } = daysAround(Date.now());
  if (text === 'yesterday') return { since: yesterday, until: today - 1 };
  const named: Record<string, number> = { today, week, month, year };
  if (Object.hasOwn(named, text)) return { since: named[text] };
  const [, years = '', months = '', days = ''] = /^(\d{4})(?:-(\d{1,2})(?:-(\d{1,2}))?)?$/.exec(text) ?? [];
  if (!years) return null;
  const [y, m, d] = [Number(years), Number(months || 1) - 1, Number(days || 1)];
  const end = days ? new Date(y, m, d + 1) : months ? new Date(y, m + 1, 1) : new Date(y + 1, 0, 1);
  return { since: new Date(y, m, d).getTime(), until: end.getTime() - 1 };
}

const extensionsOf = (group: Group) => ACCEPTED_EXTENSIONS.filter((extension) => kindOf(`a${extension}`).group === group).map((extension) => extension.slice(1));

/** With the tags that are asked for, as they are typed. Only the window knows which files have them: see `tagged`. */
export interface TypedSearch extends SearchQuery {
  tags?: string[];
}

/** What is typed into the search: words, and conditions such as `ext:stp,step`, `size:>10mb`, `date:week`, `kind:folder`, `tag:red` and `tag:"to do"`. */
export function parseSearch(text: string): TypedSearch {
  const words: string[] = [];
  const extensions = new Set<string>();
  const query: TypedSearch = { words: '', extensions: [] };
  for (const piece of text.match(/(?<!\S)tag:"[^"]*"?|\S+/gi) ?? []) {
    const [, ending = ''] = /^\*\.([^.*?]+)$/.exec(piece) ?? [];
    const [, key = '', given = ''] = /^(ext|size|date|kind|tag):(.*)$/i.exec(piece) ?? [];
    const value = given.toLowerCase();
    if (ending) extensions.add(ending.toLowerCase());
    else if (!key) words.push(piece);
    // Still being typed: until then it is no condition.
    else if (/^[<>]?=?$/.test(value)) continue;
    else {
      const condition = key.toLowerCase();
      const group = GROUPS.find(([id]) => id === value.replace(/s$/, ''))?.[0];
      const range = condition === 'size' ? sizeRange(value) : condition === 'date' ? dateRange(value) : null;
      if (condition === 'tag') {
        const name = plain(value.replace(/"/g, '')).trim();
        if (name) query.tags = [...(query.tags ?? []), name];
      } else if (condition === 'ext') value.split(',').map((one) => one.replace(/^\*?\./, '')).filter(Boolean).forEach((one) => extensions.add(one));
      else if (range) Object.assign(query, range);
      else if (condition === 'kind' && /^folders?$/.test(value)) query.isFoldersOnly = true;
      else if (condition === 'kind' && group) extensionsOf(group).forEach((one) => extensions.add(one));
      else words.push(piece);
    }
  }
  return { ...query, words: words.join(' '), extensions: [...extensions] };
}

/** The tags that are meant by a word: by its name, by its colour, or while it is typed by the beginning of the name. */
function tagsNamed(word: string, known: readonly { id: string; name: string }[]): string[] {
  const named = known.filter(({ name }) => plain(name) === word);
  const meant = named.length ? named : known.filter(({ id }) => id === word);
  return (meant.length ? meant : known.filter(({ name }) => plain(name).startsWith(word))).map(({ id }) => id);
}

/** Those with all of the tags that `parseSearch` found. `of` gives the ids of the tags of a path. */
export function tagged(entries: Entry[], wanted: readonly string[] | undefined, of: (path: string) => readonly string[], known: readonly { id: string; name: string }[]): Entry[] {
  if (!wanted?.length) return entries;
  const each = wanted.map((word) => tagsNamed(word, known));
  return entries.filter(({ path }) => {
    const own = of(path);
    return own.length > 0 && each.every((ids) => ids.some((id) => own.includes(id)));
  });
}
