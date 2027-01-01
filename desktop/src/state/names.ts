import type { Entry } from '../entry';
import { isoDay } from './days';

/** macOS and Windows take `A.stp` and `a.stp` for the same file. */
const plain = (name: string) => name.normalize('NFC').toLowerCase();

const LONGEST = 255;
/** Windows keeps these for devices, also with an ending. */
const RESERVED = /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³]) *(?:\.|$)/i;

const hasForbidden = (name: string) => /[<>:"/\\|?*]/.test(name) || [...name].some((letter) => letter < ' ');

/** What is wrong with a name for a file or folder, or nothing. `own` is the name it has now. */
export function problemOfName(name: string, taken: readonly string[], own?: string): string {
  if (name === own) return '';
  if (!name.trim()) return 'Type a name.';
  if (hasForbidden(name)) return 'A name cannot have any of these: \\ / : * ? " < > |';
  if (/[. ]$/.test(name)) return 'A name cannot end with a dot or a space.';
  if (RESERVED.test(name)) return `Windows keeps the name “${name.replace(/ *(?:\..*)?$/, '')}” for itself. Choose another one.`;
  if (name.length > LONGEST) return `This name is too long: ${name.length} letters, and ${LONGEST} are possible.`;
  const wanted = plain(name);
  // Only large and small letters change: that is the same file.
  if (own !== undefined && plain(own) === wanted) return '';
  return taken.some((other) => plain(other) === wanted) ? `“${name}” is already here. Choose another name.` : '';
}

/** Where the ending of a name begins, with its dot; the length of the name when it has none. */
export function endingAt(name: string, isFolder = false): number {
  if (isFolder) return name.length;
  // Creo counts versions behind the ending: `bolt.prt.3`.
  const at = name.search(/(?:\.(?:prt|asm|drw|frm)\.\d+|\.tar\.[a-z0-9]+|\.[^.\s]+)$/i);
  // `.gitignore` is a name, and no ending.
  return at > 0 ? at : name.length;
}

/** The name, or the next one that is not taken: `a (2).stp`. */
export function freeName(name: string, taken: readonly string[], isFolder = false): string {
  const all = new Set(taken.map(plain));
  if (!all.has(plain(name))) return name;
  const at = endingAt(name, isFolder);
  // A copy of `a (2)` is `a (3)`. Larger numbers belong to the name, such as a year.
  const [, stem, count = '1'] = /^(.+?)(?: \((\d{1,2})\))?$/s.exec(name.slice(0, at)) ?? ['', name.slice(0, at)];
  for (let next = Number(count) + 1; ; next++) {
    const free = `${stem} (${next})${name.slice(at)}`;
    if (!all.has(plain(free))) return free;
  }
}

/** How many names are changed at once. */
export interface RenameRule {
  find: string;
  replace: string;
  /** `find` is a regular expression, and `replace` can have `$1`. */
  isPattern: boolean;
  isCaseSensitive: boolean;
  /** The new name from `{name}`, `{number}`, `{date}` and `{ext}`. Empty: only find and replace. */
  pattern: string;
  start: number;
  step: number;
  digits: number;
  letters: 'keep' | 'lower' | 'upper' | 'words';
  /** Finds, replaces and changes letters in the ending too. */
  alsoEnding: boolean;
}

export const NO_RULE: RenameRule = { find: '', replace: '', isPattern: false, isCaseSensitive: false, pattern: '', start: 1, step: 1, digits: 2, letters: 'keep', alsoEnding: false };

const LETTERS: Record<RenameRule['letters'], (text: string) => string> = {
  keep: (text) => text,
  lower: (text) => text.toLowerCase(),
  upper: (text) => text.toUpperCase(),
  words: (text) => text.toLowerCase().replace(/[\p{L}\p{N}][\p{L}\p{N}\p{M}'’]*/gu, (word) => word.charAt(0).toUpperCase() + word.slice(1)),
};

/** Replaces what is found, or `null` when the pattern is no good (it may still be typed). */
function replacer({ find, replace, isPattern, isCaseSensitive }: RenameRule): ((text: string) => string) | null {
  if (!find) return (text) => text;
  const flags = isCaseSensitive ? 'g' : 'gi';
  if (!isPattern) {
    const literal = new RegExp(find.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&'), flags);
    return (text) => text.replace(literal, () => replace);
  }
  try {
    const pattern = new RegExp(find, flags);
    return (text) => text.replace(pattern, replace);
  } catch {
    return null;
  }
}

function numberOf(place: number, { start, step, digits }: RenameRule): string {
  const value = start + place * step;
  return `${value < 0 ? '-' : ''}${String(Math.abs(value)).padStart(digits, '0')}`;
}

/** The new names, in the same order. Something is found and replaced first, and then the pattern has the result as `{name}`. */
export function renameBy(entries: Entry[], rule: RenameRule): string[] {
  const swap = replacer(rule);
  if (!swap) return entries.map(({ name }) => name);
  const change = LETTERS[rule.letters];
  const changeEnding = rule.alsoEnding ? change : LETTERS.keep;
  return entries.map(({ name, isFolder, modified }, place) => {
    const at = endingAt(name, isFolder);
    let [stem, ending] = [swap(name.slice(0, at)), name.slice(at)];
    if (rule.alsoEnding) {
      const all = swap(name);
      const cut = endingAt(all, isFolder);
      [stem, ending] = [all.slice(0, cut), all.slice(cut)];
    }
    if (!rule.pattern) return change(stem) + changeEnding(ending);

    const values: Record<string, string> = { name: stem, number: numberOf(place, rule), date: modified ? isoDay(modified) : '' };
    // Without an ending there is no dot for it either.
    const pattern = ending ? rule.pattern : rule.pattern.replace(/\.?\{ext\}/gi, '');
    const pieces = pattern.split(/\{ext\}/i).map((piece) => change(piece.replace(/\{(name|number|date)\}/gi, (_, key: string) => values[key.toLowerCase()])));
    return pieces.length > 1 ? pieces.join(changeEnding(ending.slice(1))) : pieces[0] + changeEnding(ending);
  });
}
