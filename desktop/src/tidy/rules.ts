import type { Entry } from '../entry';
import { extensionOf, GROUPS, isArchive, kindOf, MEDIA_GROUPS, type Group } from '../kinds';
import { matcher } from '../state/filter';
import { NO_RULE, problemOfName, type RenameRule } from '../state/names';
import { TAGS } from '../tags/tags';

/** The rules that tidy up a folder: what they say, whether they are good, and which files they fit. Nothing in here changes a file. */

/** Rules work on the drives of this computer and of its network, where all of it can be undone. */
export const canTidy = (path: string) => !/^(?:s?ftp|ftps|phone):[\\/]/i.test(path);

// ── What a rule says ───────────────────────────────────────────────────────

/** As the filter of a folder knows them, with two more that are often in the way. */
export type TidyKind = Exclude<Group, 'other'> | 'archive' | 'program' | 'other';
export const TIDY_KINDS: readonly (readonly [kind: TidyKind, label: string])[] = [...(GROUPS as [Exclude<Group, 'other'>, string][]), ...(MEDIA_GROUPS as [Exclude<Group, 'other'>, string][]), ['archive', 'Archives'], ['program', 'Programs'], ['other', 'Other files']];
const LABELS = new Map<TidyKind, string>(TIDY_KINDS);

export const SIZE_UNITS = { KB: 1e3, MB: 1e6, GB: 1e9 } as const;
export type SizeUnit = keyof typeof SIZE_UNITS;

/** One condition. */
export type Test =
  | { about: 'name'; how: 'contains' | 'begins' | 'ends' | 'pattern'; text: string }
  /** As they are typed: `pdf, docx`. */
  | { about: 'ending'; text: string }
  | { about: 'kind'; kinds: TidyKind[] }
  | { about: 'size'; how: 'larger' | 'smaller'; amount: number; unit: SizeUnit }
  | { about: 'changed' | 'created'; how: 'before' | 'within'; days: number }
  /** Only with this one a rule is about folders. */
  | { about: 'folder' };
export type About = Test['about'];

export type Deed =
  /** To a folder that is there already. */
  | { does: 'move'; path: string }
  /** To a folder below the one that is tidied up, such as `Documents/{year}`. It is made when it is needed. */
  | { does: 'sort'; template: string }
  | { does: 'rename'; rule: RenameRule }
  | { does: 'tag'; tag: string }
  | { does: 'trash' };

export interface Rule {
  id: string;
  name: string;
  isOn: boolean;
  match: 'all' | 'any';
  /** None: it fits every file. */
  tests: Test[];
  deed: Deed;
}

/** What belongs to one folder. */
export interface RuleSet {
  path: string;
  rules: Rule[];
  /** Also what is in the folders below. */
  goesBelow: boolean;
}

export const newTest = (about: About): Test => {
  switch (about) {
    case 'name':
      return { about, how: 'contains', text: '' };
    case 'ending':
      return { about, text: '' };
    case 'kind':
      return { about, kinds: [] };
    case 'size':
      return { about, how: 'larger', amount: 100, unit: 'MB' };
    case 'changed':
    case 'created':
      return { about, how: 'before', days: 30 };
    case 'folder':
      return { about };
  }
};
export const newDeed = (does: Deed['does']): Deed => {
  switch (does) {
    case 'move':
      return { does, path: '' };
    case 'sort':
      return { does, template: '{kind}' };
    case 'rename':
      return { does, rule: NO_RULE };
    case 'tag':
      return { does, tag: TAGS[0].id };
    case 'trash':
      return { does };
  }
};

let lastId = 0;
/** Unlike any other, also among those that were made in another window or on another day. */
export const newId = () => `${Date.now().toString(36)}-${(++lastId).toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
export const newRule = (): Rule => ({ id: newId(), name: '', isOn: true, match: 'all', tests: [newTest('ending')], deed: newDeed('sort') });

// ── Files and their kinds ──────────────────────────────────────────────────

const PROGRAMS = new Set(['exe', 'msi', 'msix', 'msixbundle', 'appx', 'appxbundle', 'dmg', 'pkg', 'deb', 'rpm', 'appimage', 'apk']);

export function tidyKindOf(name: string): TidyKind {
  const extension = extensionOf(name);
  if (PROGRAMS.has(extension)) return 'program';
  const { group, label } = kindOf(name);
  return group === 'other' && (isArchive(name) || label === 'Archive') ? 'archive' : group;
}

/** `pdf, .docx *.stp` as endings without their dots. */
export const endingsIn = (text: string): string[] => [...new Set(text.toLowerCase().split(/[\s,;]+/).map((one) => one.replace(/^\*?\./, '')).filter(Boolean))];

/** What the browser still works on. It would lose its file. */
const UNFINISHED = /\.(crdownload|part|partial|opdownload|download|!ut|uniview-part)$/i;
const DAY = 86_400_000;

// ── Whether a rule fits ────────────────────────────────────────────────────

const plain = (text: string) => text.normalize('NFC').toLowerCase();

/** A condition, made ready to look at many files. */
function check(test: Test, now: number): (entry: Entry) => boolean {
  switch (test.about) {
    case 'name': {
      const text = plain(test.text);
      if (!text.trim()) return () => false;
      if (test.how === 'begins') return ({ name }) => plain(name).startsWith(text);
      if (test.how === 'contains') return ({ name }) => plain(name).includes(text);
      // The end of a name is what comes before its ending, unless the ending is typed too.
      if (test.how === 'ends') return ({ name, isFolder }) => plain(name).endsWith(text) || (!isFolder && plain(name).replace(/(?<=.)\.[^.\s]+$/, '').endsWith(text));
      return shape(text);
    }
    case 'ending': {
      const endings = new Set(endingsIn(test.text));
      // `tar.gz` is one ending, and `bolt.prt.3` a part.
      const long = [...endings].filter((one) => one.includes('.')).map((one) => `.${one}`);
      return ({ name, isFolder }) => !isFolder && (endings.has(extensionOf(name)) || endings.has(/\.([^.]+)$/.exec(name)?.[1].toLowerCase() ?? '') || long.some((one) => name.toLowerCase().endsWith(one)));
    }
    case 'kind': {
      const kinds = new Set(test.kinds);
      return ({ name, isFolder }) => !isFolder && kinds.has(tidyKindOf(name));
    }
    case 'size': {
      const limit = test.amount * SIZE_UNITS[test.unit];
      return ({ size, isFolder }) => !isFolder && (test.how === 'larger' ? size > limit : size < limit);
    }
    case 'changed':
    case 'created': {
      const limit = now - test.days * DAY;
      const timeOf = (entry: Entry) => (test.about === 'changed' ? entry.modified : (entry.created ?? 0));
      // Not every drive knows it. Then nothing is guessed.
      return (entry) => timeOf(entry) > 0 && (test.how === 'before' ? timeOf(entry) < limit : timeOf(entry) >= limit);
    }
    case 'folder':
      return ({ isFolder }) => isFolder;
  }
}

/** The whole name, with `*` and `?` for any letters. A space belongs to it. */
function shape(text: string): (entry: Entry) => boolean {
  if (!/[*?]/.test(text)) return ({ name }) => plain(name) === text;
  // The search takes each word for itself: a letter that no name has stands for the space here.
  const spaced = (name: string) => name.replace(/\s/g, '\u0001');
  const fits = matcher(spaced(text));
  return ({ name }) => fits(spaced(name));
}

/** Whether a rule fits a file, for many files. A rule that says nothing of folders leaves them alone. */
export function fitter({ tests, match }: Pick<Rule, 'tests' | 'match'>, now: number): (entry: Entry) => boolean {
  const takesFolders = tests.some(({ about }) => about === 'folder');
  const checks = tests.map((test) => check(test, now));
  return (entry) => {
    if (entry.isFolder && !takesFolders) return false;
    if (UNFINISHED.test(entry.name) && entry.modified > now - DAY) return false;
    if (!checks.length) return true;
    return match === 'all' ? checks.every((fits) => fits(entry)) : checks.some((fits) => fits(entry));
  };
}

// ── Folders from a template ────────────────────────────────────────────────

export const TEMPLATE_PIECES: readonly (readonly [piece: string, title: string])[] = [
  ['{kind}', 'The kind, such as Documents or 3D models'],
  ['{year}', 'The year of the last change'],
  ['{month}', 'The month of the last change, from 01 to 12'],
  ['{day}', 'The day of the last change, from 01 to 31'],
  ['{ext}', 'The ending, such as pdf'],
  ['{first letter}', 'The first letter of the name'],
];
const PIECE = /\{([^{}]*)\}/g;
const KNOWN = new Set(TEMPLATE_PIECES.map(([piece]) => piece));
const normal = (piece: string) => piece.toLowerCase().replace(/\s+/g, ' ').replace(/^\{ | \}$/g, (edge) => edge.trim());

/** What is wrong with a template, or nothing. */
export function problemOfTemplate(template: string): string {
  if (!template.trim()) return 'Type a folder, such as Documents/{year}.';
  if (/^\s*([a-z]:|[\\/])/i.test(template)) return 'This is a folder below the one that is tidied up. For another place choose “move to the folder”.';
  const unknown = [...template.matchAll(PIECE)].find(([piece]) => !KNOWN.has(normal(piece)));
  if (unknown) return `“${unknown[0]}” is not known. Use the pieces below.`;
  if (/[{}]/.test(template.replace(PIECE, ''))) return 'A bracket is missing: a piece looks like {year}.';
  const folders = template.trim().split(/[\\/]/);
  // One at the end does no harm.
  if (folders[folders.length - 1] === '') folders.pop();
  for (const folder of folders) {
    if (!folder.trim()) return 'There is a folder without a name between two slashes.';
    const problem = problemOfName(folder.trim().replace(PIECE, 'x'), []);
    if (problem) return problem.replace('A name', 'The name of a folder');
  }
  return '';
}

const two = (value: number) => String(value).padStart(2, '0');

/** A name that every system takes: an ending such as `con`, or a colon from a Mac, makes no good folder. */
function goodFolder(name: string): string {
  const clean = [...name].map((letter) => (letter < ' ' || '<>:"/\\|?*'.includes(letter) ? '_' : letter)).join('').replace(/[. ]+$/, '').trim().slice(0, 120) || '_';
  return problemOfName(clean, []) ? clean.replace(/^([^.]*)/, '$1_') : clean;
}

function letterOf(name: string): string {
  const [first = ''] = name.normalize('NFC').replace(/^[\s._-]+/, '');
  return /\p{N}/u.test(first) ? '0-9' : /\p{L}/u.test(first) ? first.toUpperCase() : '#';
}

const NO_DATE = 'No date';

function valueOf(piece: string, { name, isFolder, modified, created }: Entry): string {
  const date = new Date(modified || created || 0);
  const hasDate = (modified || created || 0) > 0 && !Number.isNaN(date.getTime());
  switch (piece) {
    case '{kind}':
      return isFolder ? 'Folders' : LABELS.get(tidyKindOf(name))!;
    case '{year}':
      return hasDate ? String(date.getFullYear()) : NO_DATE;
    case '{month}':
      return hasDate ? two(date.getMonth() + 1) : NO_DATE;
    case '{day}':
      return hasDate ? two(date.getDate()) : NO_DATE;
    case '{ext}':
      return isFolder ? 'Folders' : extensionOf(name) || 'No ending';
    case '{first letter}':
      return letterOf(name);
    default:
      return '';
  }
}

const foldersIn = (template: string) => template.trim().split(/[\\/]/).map((folder) => folder.trim()).filter(Boolean);

/** The folders that a template means for a file, the outer one first. The template has to be a good one. */
export const fillTemplate = (template: string, entry: Entry): string[] => foldersIn(template).map((folder) => goodFolder(folder.replace(PIECE, (piece) => valueOf(normal(piece), entry))));

const escaped = (text: string) => text.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/**
 * Whether a folder is one that a template makes. `folders` is its path from the folder that is tidied up. What is in
 * there is where it belongs, also when its date is another one by now. With the file it is only so for its own kind.
 */
export function isMadeBy(template: string, folders: readonly string[], file?: Entry): boolean {
  const made = foldersIn(template);
  if (!made.length || !folders.length || (file && folders.length < made.length)) return false;
  const anyOf = (piece: string): string => {
    if (piece === '{year}') return `(?:\\d{4}|${NO_DATE})`;
    if (piece === '{month}' || piece === '{day}') return `(?:\\d\\d|${NO_DATE})`;
    if (file) return escaped(goodFolder(valueOf(piece, file)));
    if (piece === '{kind}') return `(?:${[...LABELS.values(), 'Folders'].map(escaped).join('|')})`;
    if (piece === '{first letter}') return '(?:\\p{L}|0-9|#)';
    return '[\\p{L}\\p{N}_]{1,10}';
  };
  return made.slice(0, folders.length).every((folder, at) => {
    const pattern = folder.split(/(\{[^{}]*\})/).map((piece) => (piece.startsWith('{') ? anyOf(normal(piece)) : escaped(piece))).join('');
    return new RegExp(`^${pattern}$`, 'iu').test(folders[at]);
  });
}

// ── What is wrong with a rule ──────────────────────────────────────────────

/** `isMissing`: there is nothing yet. That is only told when it matters. */
export interface Problem {
  text: string;
  isMissing?: boolean;
}
export interface RuleProblems {
  /** By the number of the condition. */
  tests: Map<number, Problem>;
  deed: Problem | null;
}

const missing = (text: string): Problem => ({ text, isMissing: true });

function problemOfTest(test: Test): Problem | null {
  switch (test.about) {
    case 'name':
      return test.text.trim() ? null : missing('Type a part of the name.');
    case 'ending':
      if (!endingsIn(test.text).length) return missing('Type one or more endings, such as pdf, docx.');
      return /[\\/:*?"<>|]/.test(endingsIn(test.text).join('')) ? { text: 'An ending has only letters and numbers, such as pdf.' } : null;
    case 'kind':
      return test.kinds.length ? null : missing('Choose at least one kind.');
    case 'size':
      return test.amount > 0 && Number.isFinite(test.amount) ? null : { text: 'Type a size above 0.' };
    case 'changed':
    case 'created':
      return Number.isInteger(test.days) && test.days > 0 && test.days <= 36_500 ? null : { text: 'Type a number of days, from 1 on.' };
    case 'folder':
      return null;
  }
}

function problemOfDeed(deed: Deed): Problem | null {
  switch (deed.does) {
    case 'move':
      return deed.path ? null : missing('Choose a folder.');
    case 'sort': {
      const text = problemOfTemplate(deed.template);
      return text ? { text, isMissing: !deed.template.trim() } : null;
    }
    case 'rename': {
      const { find, pattern, letters, isPattern } = deed.rule;
      if (isPattern) {
        try {
          new RegExp(find);
        } catch {
          return { text: 'This expression is not complete.' };
        }
      }
      const unknown = [...pattern.matchAll(PIECE)].find(([piece]) => !/^\{(name|number|date|ext)\}$/i.test(piece));
      if (unknown) return { text: `“${unknown[0]}” is not known. Use the pieces below.` };
      return find || pattern.trim() || letters !== 'keep' ? null : missing('Say what the new name is.');
    }
    case 'tag':
      return TAGS.some(({ id }) => id === deed.tag) ? null : missing('Choose a tag.');
    case 'trash':
      return null;
  }
}

export function problemsOf({ tests, deed }: Pick<Rule, 'tests' | 'deed'>): RuleProblems {
  const wrong = tests.flatMap((test, at) => {
    const problem = problemOfTest(test);
    return problem ? [[at, problem] as const] : [];
  });
  return { tests: new Map(wrong), deed: problemOfDeed(deed) };
}
export const isGood = (rule: Rule) => {
  const { tests, deed } = problemsOf(rule);
  return !tests.size && !deed;
};

// ── A rule in words ────────────────────────────────────────────────────────

const quoted = (text: string) => `“${text}”`;
const list = (all: readonly string[], word: string) => (all.length < 2 ? (all[0] ?? '…') : `${all.slice(0, -1).join(', ')} ${word} ${all[all.length - 1]}`);
const lastOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
const days = (count: number) => (count === 1 ? 'a day' : `${count} days`);

function wordsOfTest(test: Test): string {
  switch (test.about) {
    case 'name': {
      const how = { contains: 'has', begins: 'begins with', ends: 'ends with', pattern: 'looks like' }[test.how];
      return `its name ${how} ${quoted(test.text || '…')}`;
    }
    case 'ending':
      return `it ends in ${list(endingsIn(test.text).map((one) => `.${one}`), 'or')}`;
    case 'kind':
      return `its kind is ${list(test.kinds.map((kind) => LABELS.get(kind)!), 'or')}`;
    case 'size':
      return `it is ${test.how} than ${test.amount.toLocaleString('en-US')} ${test.unit}`;
    case 'changed':
    case 'created':
      return test.how === 'before' ? `it was ${test.about} more than ${days(test.days)} ago` : `it was ${test.about} within ${days(test.days)}`;
    case 'folder':
      return 'it is a folder';
  }
}

export function wordsOfDeed(deed: Deed, tags: readonly { id: string; name: string }[] = TAGS, bin = 'Recycle Bin'): string {
  switch (deed.does) {
    case 'move':
      return `move it to ${deed.path ? quoted(lastOf(deed.path)) : '…'}`;
    case 'sort':
      return `move it to ${deed.template.trim() || '…'}`;
    case 'rename':
      return deed.rule.pattern.trim() ? `name it ${deed.rule.pattern}` : deed.rule.find ? `replace ${quoted(deed.rule.find)} in its name with ${deed.rule.replace ? quoted(deed.rule.replace) : 'nothing'}` : 'change its name';
    case 'tag':
      return `give it the tag ${tags.find(({ id }) => id === deed.tag)?.name ?? '…'}`;
    case 'trash':
      return `move it to the ${bin}`;
  }
}

/** Such as `If it ends in .pdf or .docx, move it to Documents/{year}`. */
export function wordsOf({ tests, match, deed }: Rule, tags?: readonly { id: string; name: string }[], bin?: string): string {
  const fits = tests.length ? `If ${tests.map(wordsOfTest).join(match === 'all' ? ' and ' : ' or ')}, ` : 'Every file: ';
  return fits + wordsOfDeed(deed, tags, bin);
}

export const nameOfRule = (rule: Rule, place: number) => rule.name.trim() || `Rule ${place + 1}`;

/** The rule above that fits every file, so that nothing is left for the one at this place. */
export function coveredBy(rules: readonly Rule[], place: number): number | null {
  if (!rules[place].isOn || rules[place].tests.some(({ about }) => about === 'folder')) return null;
  const above = rules.findIndex((rule, at) => at < place && rule.isOn && !rule.tests.length);
  return above < 0 ? null : above;
}

// ── To begin with ──────────────────────────────────────────────────────────

export interface Proposal {
  id: string;
  label: string;
  text: string;
  rules: () => Rule[];
}

const made = (name: string, tests: Test[], deed: Deed): Rule => ({ id: newId(), name, isOn: true, match: 'all', tests, deed });

export const PROPOSALS: readonly Proposal[] = [
  {
    id: 'kinds',
    label: 'Downloads by kind',
    text: 'Every file goes into a folder such as Documents, Images or Archives.',
    rules: () => [made('Downloads by kind', [], { does: 'sort', template: '{kind}' })],
  },
  {
    id: 'pictures',
    label: 'Pictures by month',
    text: 'Pictures go into folders such as Pictures/2026-05.',
    rules: () => [made('Pictures by month', [{ about: 'kind', kinds: ['image'] }], { does: 'sort', template: 'Pictures/{year}-{month}' })],
  },
  {
    id: 'cad',
    label: 'CAD files into folders by kind',
    text: '3D models and drawings get a folder each. For loose files: an assembly may not find parts that were moved away from it.',
    rules: () => [made('CAD files by kind', [{ about: 'kind', kinds: ['model', 'drawing'] }], { does: 'sort', template: '{kind}' })],
  },
  {
    id: 'installers',
    label: 'Old installers to the Recycle Bin (after 60 days)',
    text: 'Files that install programs, such as setup.exe, when they are older than 60 days.',
    rules: () => [
      made(
        'Old installers',
        [
          { about: 'ending', text: 'exe, msi, msix, appx, dmg, pkg' },
          // One that was only copied here yesterday is old, too, but still new to the user.
          { about: 'created', how: 'before', days: 60 },
          { about: 'changed', how: 'before', days: 60 },
        ],
        { does: 'trash' },
      ),
    ],
  },
];

/** Puts rules to others. Above one that fits every file they still have something to do. */
export function withRules(rules: readonly Rule[], more: readonly Rule[]): Rule[] {
  const all = rules.findIndex(({ tests }) => !tests.length);
  const at = all < 0 || more.some(({ tests }) => !tests.length) ? rules.length : all;
  return [...rules.slice(0, at), ...more, ...rules.slice(at)];
}

/** The same rules for another folder. */
export const copiesOf = (rules: readonly Rule[]): Rule[] => rules.map((rule) => ({ ...rule, id: newId() }));

// ── The store ──────────────────────────────────────────────────────────────

export type RuleStore = ReadonlyMap<string, RuleSet>;
const MOST_RULES = 200;
const MOST_SETS = 500;

export const keyOf = (path: string) => path.replace(/(.)[\\/]+$/, '$1').toLowerCase();

const isText = (value: unknown, most = 4_000): value is string => typeof value === 'string' && value.length <= most;
const isNumber = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value) && value >= 0;
const isOne = <T extends string>(value: unknown, all: readonly T[]): value is T => all.includes(value as T);
const asRecord = (value: unknown) => (typeof value === 'object' && value !== null ? value : {}) as Record<string, unknown>;

function goodTest(given: unknown): Test | null {
  const { about, how, text, kinds, amount, unit, days: count } = asRecord(given);
  switch (about) {
    case 'name':
      return isText(text) && isOne(how, ['contains', 'begins', 'ends', 'pattern']) ? { about, how, text } : null;
    case 'ending':
      return isText(text) ? { about, text } : null;
    case 'kind':
      return Array.isArray(kinds) ? { about, kinds: TIDY_KINDS.map(([kind]) => kind).filter((kind) => kinds.includes(kind)) } : null;
    case 'size':
      return isNumber(amount) && isOne(how, ['larger', 'smaller']) && isOne(unit, ['KB', 'MB', 'GB']) ? { about, how, amount, unit } : null;
    case 'changed':
    case 'created':
      return isNumber(count) && isOne(how, ['before', 'within']) ? { about, how, days: count } : null;
    case 'folder':
      return { about };
    default:
      return null;
  }
}

function goodDeed(given: unknown): Deed | null {
  const { does, path, template, rule, tag } = asRecord(given);
  switch (does) {
    case 'move':
      return isText(path) ? { does, path } : null;
    case 'sort':
      return isText(template) ? { does, template } : null;
    case 'tag':
      return isText(tag) ? { does, tag } : null;
    case 'trash':
      return { does };
    case 'rename': {
      const own = asRecord(rule);
      const good = { ...NO_RULE } as unknown as Record<string, unknown>;
      for (const [key, usual] of Object.entries(NO_RULE)) if (typeof own[key] === typeof usual && (typeof usual !== 'number' || isNumber(own[key]))) good[key] = own[key];
      if (!isOne(good.letters, ['keep', 'lower', 'upper', 'words'])) good.letters = 'keep';
      good.digits = Math.min(Math.max(good.digits as number, 1), 12);
      return { does, rule: good as unknown as RenameRule };
    }
    default:
      return null;
  }
}

/** A rule from the store or from a file. With a condition that is not known it would fit more than it should: then it is none. */
function goodRule(given: unknown): Rule | null {
  const { id, name, isOn, match, tests, deed } = asRecord(given);
  const good = Array.isArray(tests) ? tests.slice(0, 50).map(goodTest) : null;
  const does = goodDeed(deed);
  if (!good || !does || (tests as unknown[]).length > 50 || good.includes(null)) return null;
  return { id: isText(id, 100) && id ? id : newId(), name: isText(name) ? name.slice(0, 80) : '', isOn: isOn !== false, match: match === 'any' ? 'any' : 'all', tests: good as Test[], deed: does };
}

/** The rules from the store, whatever is in it. */
export function goodStore(kept: unknown): RuleStore {
  const store = new Map<string, RuleSet>();
  for (const given of Array.isArray(kept) ? (kept as unknown[]) : []) {
    const { path, rules, goesBelow } = asRecord(given);
    if (!isText(path) || !path || !Array.isArray(rules) || store.size >= MOST_SETS) continue;
    const ids = new Set<string>();
    const good = rules.slice(0, MOST_RULES).map(goodRule).filter((rule) => rule !== null);
    for (const rule of good) {
      if (ids.has(rule.id)) rule.id = newId();
      ids.add(rule.id);
    }
    if (good.length) store.set(keyOf(path), { path, rules: good, goesBelow: goesBelow === true });
  }
  return store;
}

export const packedStore = (store: RuleStore) => [...store.values()];

/** A folder without rules is not kept. */
export function withSet(store: RuleStore, set: RuleSet): RuleStore {
  const next = new Map(store);
  next.delete(keyOf(set.path));
  // The one used last comes last.
  if (set.rules.length) next.set(keyOf(set.path), { ...set, rules: set.rules.slice(0, MOST_RULES) });
  return next;
}

export const setOf = (store: RuleStore, path: string): RuleSet => store.get(keyOf(path)) ?? { path, rules: [], goesBelow: false };
