/** Colour tags on files and folders. They are kept in the app, by the path, and change nothing in the files. */

export interface Tag {
  id: string;
  name: string;
  color: string;
}

/** In this order everywhere. The colours can be told apart on light and dark ground, and the name is always there to read. */
export const TAGS: readonly Tag[] = [
  { id: 'red', name: 'Red', color: '#e5484d' },
  { id: 'orange', name: 'Orange', color: '#f0852d' },
  { id: 'yellow', name: 'Yellow', color: '#e2b203' },
  { id: 'green', name: 'Green', color: '#30a46c' },
  { id: 'blue', name: 'Blue', color: '#3b82f6' },
  { id: 'purple', name: 'Purple', color: '#9b5de5' },
  { id: 'grey', name: 'Grey', color: '#8b95a5' },
];

/** More would not fit into the store of the app. */
export const MOST_TAGGED = 20_000;
const LONGEST_NAME = 30;

interface Mark {
  /** As it is written, for showing it. */
  path: string;
  ids: readonly string[];
}

export interface TagStore {
  /** Only those that the user changed. */
  names: Readonly<Record<string, string>>;
  /** By the path in small letters. */
  marks: ReadonlyMap<string, Mark>;
}

const NONE: readonly string[] = [];
const keyOf = (path: string) => path.toLowerCase();
const inOrder = (ids: ReadonlySet<string>) => TAGS.filter(({ id }) => ids.has(id)).map(({ id }) => id);

/** Called for each row that is drawn, and for each file of a folder when tags are searched. */
export const idsOf = ({ marks }: TagStore, path: string): readonly string[] => (marks.size ? (marks.get(keyOf(path))?.ids ?? NONE) : NONE);

export const tagsIn = ({ names }: TagStore): Tag[] => TAGS.map((tag) => ({ ...tag, name: names[tag.id] ?? tag.name }));

/** The same store when nothing changes. */
export function withTag(store: TagStore, paths: readonly string[], id: string, isOn: boolean): TagStore {
  if (!TAGS.some((tag) => tag.id === id)) return store;
  const marks = new Map(store.marks);
  let isChanged = false;
  for (const path of paths) {
    const key = keyOf(path);
    const ids = new Set(marks.get(key)?.ids);
    if (ids.has(id) === isOn || (isOn && !ids.size && marks.size >= MOST_TAGGED)) continue;
    isChanged = true;
    if (isOn) ids.add(id);
    else ids.delete(id);
    if (ids.size) marks.set(key, { path, ids: inOrder(ids) });
    else marks.delete(key);
  }
  return isChanged ? { ...store, marks } : store;
}

/** An empty name is the usual one again. */
export function withName(store: TagStore, id: string, name: string): TagStore {
  const tag = TAGS.find((one) => one.id === id);
  if (!tag) return store;
  // A quotation mark would end the name in a search.
  const good = name.replace(/["\s]+/g, ' ').trim().slice(0, LONGEST_NAME).trim();
  const { [id]: _before, ...names } = store.names;
  return { ...store, names: good && good !== tag.name ? { ...names, [id]: good } : names };
}

/** Where a path is after `from` became `to`: the same one, or something inside of it. `null` when it has nothing to do with it. */
export function movedPath(path: string, from: string, to: string): string | null {
  const start = from.replace(/(.)[\\/]$/, '$1');
  if (!path.toLowerCase().startsWith(start.toLowerCase())) return null;
  const rest = path.slice(start.length);
  return rest === '' || /^[\\/]/.test(rest) ? to.replace(/(.)[\\/]$/, '$1') + rest : null;
}

/** Tags go along with what is renamed or moved, also those inside of a folder. */
export function withMoved(store: TagStore, from: string, to: string): TagStore {
  const rest = new Map<string, Mark>();
  const moved: Mark[] = [];
  for (const [key, mark] of store.marks) {
    const path = movedPath(mark.path, from, to);
    if (path === null) rest.set(key, mark);
    else moved.push({ ...mark, path });
  }
  if (!moved.length) return store;
  // What was at the new place is not there any more.
  for (const mark of moved) rest.set(keyOf(mark.path), mark);
  return { ...store, marks: rest };
}

/** All paths with a tag, in the order of their names. */
export function pathsWith({ marks }: TagStore, id: string): string[] {
  const nameOf = (path: string) => path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1).toLowerCase();
  const found: [name: string, path: string][] = [];
  for (const { path, ids } of marks.values()) if (ids.includes(id)) found.push([nameOf(path), path]);
  return found.sort(([a, one], [b, other]) => (a === b ? (one < other ? -1 : 1) : a < b ? -1 : 1)).map(([, path]) => path);
}

/** For the store: small, since there can be many. */
export const packedTags = ({ names, marks }: TagStore) => ({ names, paths: [...marks.values()].map(({ path, ids }) => [path, ids.join(' ')]) });

/** The tags from the store, whatever is in it. */
export function goodTags(kept: unknown): TagStore {
  const { names, paths } = (typeof kept === 'object' && kept !== null ? kept : {}) as { names?: unknown; paths?: unknown };
  let store: TagStore = { names: {}, marks: new Map() };
  for (const [id, name] of Object.entries(names ?? {})) if (typeof name === 'string') store = withName(store, id, name);
  const marks = new Map<string, Mark>();
  for (const pair of Array.isArray(paths) ? (paths as unknown[]) : []) {
    if (marks.size >= MOST_TAGGED) break;
    if (!Array.isArray(pair) || typeof pair[0] !== 'string' || typeof pair[1] !== 'string') continue;
    const ids = inOrder(new Set(pair[1].split(' ')));
    if (pair[0] && ids.length) marks.set(keyOf(pair[0]), { path: pair[0], ids });
  }
  return { ...store, marks };
}
