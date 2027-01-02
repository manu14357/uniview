import type { KeepSet, Twin, Twins } from './api';

/** Which one of several files with the same content stays, unless the user chooses another one. */
export type Rule = 'oldest' | 'newest' | 'shortest' | 'folder';

export interface Choice {
  rule: Rule;
  /** For the rule `folder`: one in here stays. Where there is none, it is the oldest. */
  folder: string;
  /** What the user chose to stay, by the key of the group. */
  kept: ReadonlyMap<string, string>;
  /** Copies that stay as well. */
  spared: ReadonlySet<string>;
}

export const FIRST_CHOICE: Choice = { rule: 'oldest', folder: '', kept: new Map(), spared: new Set() };

/** The same as long as one of its files is there. */
export const keyOf = ({ files }: Twins) => files[0].path;

const isIn = (path: string, folder: string) => {
  const [inner, outer] = [path, folder].map((one) => one.replace(/\//g, '\\').toLowerCase());
  return inner.startsWith(outer.endsWith('\\') ? outer : `${outer}\\`);
};

/** A copy keeps the time of its content, but was made later. What is still the same is decided by the shorter path. */
const byAge = (a: Twin, b: Twin) => a.modified - b.modified || a.created - b.created;
const byPath = (a: Twin, b: Twin) => a.path.length - b.path.length || (a.path < b.path ? -1 : 1);

const ORDERS: Record<Rule, (folder: string) => (a: Twin, b: Twin) => number> = {
  oldest: () => (a, b) => byAge(a, b) || byPath(a, b),
  newest: () => (a, b) => byAge(b, a) || byPath(a, b),
  shortest: () => byPath,
  folder: (folder) => (a, b) => Number(isIn(b.path, folder)) - Number(isIn(a.path, folder)) || byAge(a, b) || byPath(a, b),
};

/** The path of the one that stays. There is always one. */
export function keptOf(group: Twins, { rule, folder, kept }: Choice): string {
  const own = kept.get(keyOf(group));
  if (own !== undefined && group.files.some(({ path }) => path === own)) return own;
  const compare = ORDERS[rule](folder);
  return group.files.reduce((best, file) => (compare(file, best) < 0 ? file : best)).path;
}

/** The other one stays now, and the one before is a copy like the others. */
export function keep(choice: Choice, group: Twins, path: string): Choice {
  const spared = new Set(choice.spared);
  spared.delete(path);
  return { ...choice, kept: new Map(choice.kept).set(keyOf(group), path), spared };
}

/** Takes the tick from a copy, or gives it back. */
export function toggle(choice: Choice, path: string): Choice {
  const spared = new Set(choice.spared);
  if (!spared.delete(path)) spared.add(path);
  return { ...choice, spared };
}

/** Another rule is for all groups, also for those where the user chose before. */
export const withRule = (choice: Choice, rule: Rule, folder = ''): Choice => ({ ...choice, rule, folder, kept: new Map() });

/** What is to go, and how much room there is then. */
export function copiesOf(groups: readonly Twins[], choice: Choice): { sets: KeepSet[]; count: number; bytes: number } {
  const sets: KeepSet[] = [];
  let count = 0;
  let bytes = 0;
  for (const group of groups) {
    const stays = keptOf(group, choice);
    const copies = group.files.filter(({ path }) => path !== stays && !choice.spared.has(path));
    if (!copies.length) continue;
    sets.push({ keep: stays, copies: copies.map(({ path }) => path) });
    count += copies.length;
    bytes += group.size * copies.filter(({ hasOtherNames }) => !hasOtherNames).length;
  }
  return { sets, count, bytes };
}

/** The room that a group takes for nothing. */
export const freedBy = ({ size, files }: Twins) => size * (files.length - 1);

/** Without files that are gone. One alone is no duplicate any more. */
export function without(groups: readonly Twins[], gone: ReadonlySet<string>): Twins[] {
  return groups.flatMap((group) => {
    if (!group.files.some(({ path }) => gone.has(path))) return [group];
    const files = group.files.filter(({ path }) => !gone.has(path));
    return files.length > 1 ? [{ ...group, files }] : [];
  });
}
