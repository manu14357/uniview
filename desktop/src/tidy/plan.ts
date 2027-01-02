import type { Entry } from '../entry';
import { folderOf } from '../paths';
import { endingAt, problemOfName, renameBy } from '../state/names';
import { fillTemplate, fitter, isGood, isMadeBy, nameOfRule, type Deed, type Rule } from './rules';

/** What the rules mean for the files of a folder, step by step. Nothing is changed here: the user looks at it first. */

/** As the app does it. */
export type Done = { does: 'move'; to: string } | { does: 'trash' } | { does: 'tag'; tag: string };

export interface TidyStep {
  entry: Entry;
  /** The folder that it is in, seen from the one that is tidied up. Empty for the folder itself. */
  from: string;
  /** The name of its rule, and the id. */
  rule: string;
  ruleId: string;
  what: 'move' | 'rename' | 'trash' | 'tag';
  deed: Done;
  /** Where it goes, its new name or the tag, to show it. */
  shown: string;
  /** It gets another name, since there is something with its own. */
  newName?: string;
  /** Why it cannot be done. */
  problem?: string;
}

export interface TidyInput {
  folder: string;
  /** What is in it, and below it if the rules go there. */
  entries: readonly Entry[];
  rules: readonly Rule[];
  now: number;
  /** What is deleted here can be taken back. */
  hasBin: boolean;
  bin: string;
  tags: readonly { id: string; name: string }[];
  /** The ids of the tags that a path has. */
  tagsOf: (path: string) => readonly string[];
  /** The names in the folders that files go to, by `folderKey`. `null`: the folder is not there. Those not asked for are missing. */
  names?: ReadonlyMap<string, readonly string[] | null>;
}

const plain = (name: string) => name.normalize('NFC').toLowerCase();
const folderOfPath = (path: string) => folderOf({ path, name: path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1), isFolder: false, size: 0, modified: 0 });
export const folderKey = (path: string) => plain(path.replace(/(.)[\\/]+$/, '$1'));
const separatorOf = (folder: string) => (folder.includes('\\') ? '\\' : '/');
const joined = (folder: string, pieces: readonly string[]) => [folder.replace(/[\\/]$/, ''), ...pieces].join(separatorOf(folder));
const isWithin = (path: string, folder: string) => path === folder || path.startsWith(folder.replace(/[\\/]?$/, separatorOf(folder)));

/** A name that is free among these, and takes it. */
function take(taken: Set<string>, name: string, isFolder: boolean, own?: string): string {
  const isFree = (one: string) => !taken.has(plain(one)) || (own !== undefined && plain(one) === plain(own));
  let free = name;
  const at = endingAt(name, isFolder);
  for (let number = 2; !isFree(free); number++) free = `${name.slice(0, at)} (${number})${name.slice(at)}`;
  taken.add(plain(free));
  return free;
}

/** The folders that files would go to, to ask which names they have. */
export const targetsOf = (steps: readonly TidyStep[]): string[] => [...new Map(steps.flatMap(({ what, deed }) => (what === 'move' && deed.does === 'move' ? [folderOfPath(deed.to)] : [])).map((path) => [folderKey(path), path])).values()];

/** The steps, in the order of the entries. The first rule that fits a file decides, also when there is nothing left to do for it. */
export function planTidy({ folder, entries, rules, now, hasBin, bin, tags, tagsOf, names }: TidyInput): TidyStep[] {
  const used = rules.map((rule, at) => ({ rule, name: nameOfRule(rule, at), fits: fitter(rule, now), files: [] as Entry[] })).filter(({ rule }) => rule.isOn && isGood(rule));
  const start = folder.replace(/[\\/]$/, '').length + 1;
  const templates = used.flatMap(({ rule: { deed } }) => (deed.does === 'sort' ? [deed.template] : []));
  const fixed = used.flatMap(({ rule: { deed } }) => (deed.does === 'move' ? [folderKey(deed.path)] : [])).filter((place) => place !== folderKey(folder) && isWithin(place, folderKey(folder)));

  /** What is where the rules put it stays there. */
  const isInPlace = (entry: Entry): boolean => {
    const key = folderKey(entry.path);
    if (fixed.some((place) => (entry.isFolder ? isWithin(place, key) || isWithin(key, place) : isWithin(folderKey(folderOf(entry)), place)))) return true;
    const pieces = entry.path.slice(start).split(/[\\/]/);
    if (entry.isFolder) return templates.some((template) => isMadeBy(template, pieces));
    return templates.some((template) => isMadeBy(template, pieces.slice(0, -1), entry));
  };

  // First which rule each has: numbers in new names count all files of their rule.
  const chosen: { entry: Entry; by: (typeof used)[number] }[] = [];
  /** Folders that go away as a whole, with all in them. */
  const leaving: string[] = [];
  const isLeaving = (path: string) => leaving.some((one) => isWithin(path, one));
  for (const entry of [...entries].sort((a, b) => Number(b.isFolder) - Number(a.isFolder) || (a.isFolder ? a.path.length - b.path.length : 0))) {
    if (isInPlace(entry)) continue;
    const by = used.find(({ fits }) => fits(entry));
    if (!by || (leaving.length && isLeaving(folderKey(folderOf(entry))))) continue;
    if (entry.isFolder && by.rule.deed.does !== 'tag') leaving.push(folderKey(entry.path));
    chosen.push({ entry, by });
    by.files.push(entry);
  }

  const newNames = new Map<string, string>();
  for (const { rule, files } of used) {
    if (rule.deed.does !== 'rename') continue;
    renameBy(files, rule.deed.rule).forEach((name, at) => newNames.set(files[at].path, name));
  }

  const taken = new Map<string, Set<string>>();
  const takenIn = (path: string) => {
    const key = folderKey(path);
    let all = taken.get(key);
    if (!all) taken.set(key, (all = new Set((names?.get(key) ?? []).map(plain))));
    return all;
  };
  // The names that files have now stay taken: undo needs them again.
  for (const entry of entries) takenIn(folderOf(entry)).add(plain(entry.name));
  const files = new Set(entries.filter(({ isFolder }) => !isFolder).map(({ path }) => folderKey(path)));

  const step = (entry: Entry, { rule, name }: (typeof used)[number]): TidyStep | null => {
    const about = { entry, from: entry.path.slice(start, -entry.name.length).replace(/[\\/]$/, ''), rule: name, ruleId: rule.id };
    const deed: Deed = rule.deed;
    if (deed.does === 'trash') return { ...about, what: 'trash', deed: { does: 'trash' }, shown: bin, problem: hasBin ? undefined : `There is no ${bin} on this drive.` };
    if (deed.does === 'tag') {
      if (tagsOf(entry.path).includes(deed.tag)) return null;
      return { ...about, what: 'tag', deed: { does: 'tag', tag: deed.tag }, shown: tags.find(({ id }) => id === deed.tag)?.name ?? deed.tag };
    }
    if (deed.does === 'rename') {
      const wanted = newNames.get(entry.path) ?? entry.name;
      if (wanted === entry.name) return null;
      const place = folderOf(entry);
      const problem = problemOfName(wanted, []);
      if (problem) return { ...about, what: 'rename', deed: { does: 'move', to: entry.path }, shown: wanted || '(empty)', problem };
      const free = take(takenIn(place), wanted, entry.isFolder, entry.name);
      if (free === entry.name) return null;
      return { ...about, what: 'rename', deed: { does: 'move', to: joined(place, [free]) }, shown: free, newName: free === wanted ? undefined : free };
    }
    const pieces = deed.does === 'sort' ? fillTemplate(deed.template, entry) : [];
    const place = deed.does === 'sort' ? joined(folder, pieces) : deed.path;
    if (folderKey(place) === folderKey(folderOf(entry))) return null;
    const shown = deed.does === 'sort' ? pieces.join(separatorOf(folder)) : isWithin(folderKey(place), folderKey(folder)) ? place.slice(start) : place;
    const wrong = (problem: string): TidyStep => ({ ...about, what: 'move', deed: { does: 'move', to: joined(place, [entry.name]) }, shown, problem });
    if (deed.does === 'move' && names?.get(folderKey(place)) === null) return wrong('The folder is not there. Choose another one, or connect its drive.');
    const blocked = pieces.findIndex((_, at) => files.has(folderKey(joined(folder, pieces.slice(0, at + 1)))));
    if (blocked >= 0) return wrong(`There is a file named “${pieces[blocked]}”, so there can be no folder of this name.`);
    if (isLeaving(folderKey(place))) return wrong('This folder is moved by another rule.');
    const free = take(takenIn(place), entry.name, entry.isFolder);
    return { ...about, what: 'move', deed: { does: 'move', to: joined(place, [free]) }, shown, newName: free === entry.name ? undefined : free };
  };
  const steps = new Map<Entry, TidyStep>();
  for (const { entry, by } of chosen) {
    const made = step(entry, by);
    if (made) steps.set(entry, made);
  }
  return entries.flatMap((entry) => steps.get(entry) ?? []);
}

export interface AskedStep {
  path: string;
  size: number;
  modified: number;
  isFolder: boolean;
  deed: Done;
}

/** For the app, which looks at each file once more before it does anything with it. */
export const asked = (steps: readonly TidyStep[]): AskedStep[] => steps.filter(({ problem }) => !problem).map(({ entry: { path, size, modified, isFolder }, deed }) => ({ path, size, modified, isFolder, deed }));
