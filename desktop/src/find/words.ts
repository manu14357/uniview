import { formatMs, plural } from '../state/formats';
import type { SearchQuery } from '../types';
import type { Found, FindState } from './api';

const whole = new Intl.NumberFormat('en-US');

/** Whether there is something to look for. */
export const isAsking = ({ words, extensions, isFoldersOnly, minSize, maxSize, since, until }: SearchQuery): boolean =>
  words !== '' || extensions.length > 0 || isFoldersOnly === true || [minSize, maxSize, since, until].some((limit) => limit !== undefined);

/** A name in pieces, with those marked that are in the words. */
export function marked(name: string, words: string): { text: string; isFound: boolean }[] {
  const small = name.toLowerCase();
  const isFound = new Array<boolean>(name.length).fill(false);
  // A few letters are longer when they are small, and then the places do not fit.
  const wanted = small.length === name.length ? words.toLowerCase().split(/[\s*?]+/).filter(Boolean) : [];
  for (const word of wanted) {
    for (let at = small.indexOf(word); at >= 0; at = small.indexOf(word, at + word.length)) isFound.fill(true, at, at + word.length);
  }
  const pieces: { text: string; isFound: boolean }[] = [];
  let start = 0;
  for (let at = 1; at <= name.length; at++) {
    if (at < name.length && isFound[at] === isFound[start]) continue;
    pieces.push({ text: name.slice(start, at), isFound: isFound[start] });
    start = at;
  }
  return pieces;
}

/** The line below the results: `312 of 1,204,553 names in 4.1 ms`. */
export function sumOf(found: Found | null, state: FindState | null): string {
  if (state && !state.isOn) return '';
  const isReady = found?.isReady ?? state?.isReady ?? true;
  const more = isReady ? '' : 'Still reading the names of your files';
  const parts: string[] = [];
  if (found) {
    parts.push(`${found.isCut ? 'More than ' : ''}${whole.format(found.found)} of ${plural(found.all, 'name')} in ${formatMs(found.ms)}`);
    if (found.found > found.entries.length && found.entries.length) parts.push(`the best ${found.entries.length} are shown`);
  } else if (state) parts.push(`${plural(state.names, 'name')}${isReady ? '' : ' so far'}`);
  return [...parts, more].filter(Boolean).join(' · ');
}
