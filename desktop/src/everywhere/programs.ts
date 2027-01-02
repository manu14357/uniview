import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { parseSearch } from '../state/filter';
import { usedFor, type Used } from './often';

const MOST_PROGRAMS = 6;
const MOST_USED = 3;
/** Before anything is typed. */
const MOST_AT_START = 8;

const APP = /.\.app$/i;

/** What is started and not looked at, besides the entries of the start menu. */
export const isProgramFile = ({ name }: Pick<Entry, 'name'>) => /.\.(app|exe|appref-ms|msc)$/i.test(name);

/** The name of a program as people know it. */
export const programName = (entry: Entry) => plainName(entry).replace(APP, (ending) => ending.slice(0, 1));

/** The smaller the better; `null` if the words are not in the name. */
function rankOf(name: string, words: readonly string[]): number | null {
  const small = name.toLowerCase();
  const typed = words.join(' ');
  if (small.startsWith(typed)) return 0;
  const pieces = small.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (words.every((word) => pieces.some((piece) => piece.startsWith(word)))) return 1;
  // `vsc` for a name of three words.
  if (words.length === 1 && typed.length > 1 && pieces.map((piece) => piece[0]).join('').startsWith(typed)) return 2;
  return words.every((word) => small.includes(word)) ? 3 : null;
}

/** The programs that are meant by these words, the best first. */
export function findPrograms(programs: readonly Entry[], text: string, most = MOST_PROGRAMS): Entry[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  return programs
    .map((entry) => ({ entry, name: programName(entry) }))
    .map(({ entry, name }) => ({ entry, name, rank: rankOf(name, words) }))
    .filter((one): one is typeof one & { rank: number } => one.rank !== null)
    .sort((a, b) => a.rank - b.rank || a.name.length - b.name.length || a.name.localeCompare(b.name))
    .slice(0, most)
    .map(({ entry }) => entry);
}

/** All that fits to what is typed: first what was opened often for it, then programs, then the files that were found. */
export function arrangeFound(text: string, found: readonly Entry[], programs: readonly Entry[], used: readonly Used[]): Entry[] {
  const { words, extensions, ...conditions } = parseSearch(text);
  // Only files have a size or a kind.
  if (extensions.length || Object.values(conditions).some((condition) => condition !== undefined)) return [...found];
  const known = new Map([...found, ...programs].map((entry) => [entry.path, entry]));
  const often = usedFor(used, words, words ? MOST_USED : MOST_AT_START)
    // A program that was removed since then is not in the menu any more.
    .filter(({ path, isProgram }) => !isProgram || !programs.length || known.has(path))
    .map(({ path, name, isFolder }): Entry => known.get(path) ?? { path, name, isFolder, size: 0, modified: 0 });
  // Each once, where it comes first.
  return [...new Map([...often, ...findPrograms(programs, words), ...found].map((entry) => [entry.path, entry])).values()];
}
