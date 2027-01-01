import type { Entry } from '../entry';
import { folderOf } from '../paths';
import { problemOfName, renameBy, type RenameRule } from '../state/names';

/** Names that are the same to the system. */
const plain = (name: string) => name.normalize('NFC').toLowerCase();

export interface Renaming {
  /** The new name of each entry, in their order. */
  names: string[];
  /** What is wrong with a new name, by the number of its entry. */
  problems: Map<number, string>;
  /** How many get another name. */
  changed: number;
}

/** Why a search pattern cannot be used, or empty. */
export function problemOfPattern({ isPattern, find }: Pick<RenameRule, 'isPattern' | 'find'>): string {
  if (!isPattern) return '';
  try {
    new RegExp(find);
    return '';
  } catch {
    return 'This expression is not complete.';
  }
}

/** What many files would be called, and which of these names cannot be. */
export function planRenaming(entries: Entry[], taken: readonly string[], rule: RenameRule): Renaming {
  const names = problemOfPattern(rule) ? entries.map(({ name }) => name) : renameBy(entries, rule);
  // All are renamed at once, so the names that they have now become free.
  const own = new Set(entries.map(({ name }) => plain(name)));
  const others = new Set(taken.map(plain).filter((name) => !own.has(name)));
  // What was found by a search can come from several folders.
  const keys = entries.map((entry, at) => `${plain(folderOf(entry))}\n${plain(names[at])}`);
  const times = new Map<string, number>();
  for (const key of keys) times.set(key, (times.get(key) ?? 0) + 1);
  const problems = new Map<number, string>();
  let changed = 0;
  entries.forEach(({ name }, at) => {
    const next = names[at];
    if (next !== name) changed++;
    // A name that stays is no problem, however odd it is, unless another one becomes the same.
    const problem = (next !== name && (problemOfName(next, []) || (others.has(plain(next)) && 'This name is taken.'))) || (times.get(keys[at])! > 1 && 'This name is there twice.');
    if (problem) problems.set(at, problem);
  });
  return { names, problems, changed };
}
