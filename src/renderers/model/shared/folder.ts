import type { ResolveFile } from '../../../core/types';
import { baseName } from './assembly';

/** Finds the files an assembly names. */
export type PartFolder = () => Promise<ResolveFile>;

/** At most this many entries are looked at in a folder and its subfolders. */
const MAX_ENTRIES = 20_000;
/** Subfolders are searched this deep below the chosen folder. */
const MAX_DEPTH = 4;

/**
 * The key a part file is found by: its name in lower case. Creo keeps versions
 * as `bolt.prt.3`; those count as `bolt.prt`, and the newest one wins.
 */
export function partKey(name: string): { key: string; version: number } {
  const lower = baseName(name).toLowerCase();
  const versioned = /^(.+\.(?:prt|asm))\.(\d+)$/.exec(lower);
  return versioned ? { key: versioned[1], version: Number(versioned[2]) } : { key: lower, version: Infinity };
}

interface Found<T> {
  item: T;
  version: number;
  depth: number;
}

/** Keeps the file nearest to the top folder, and of those the newest version. */
function keep<T>(found: Map<string, Found<T>>, name: string, item: T, depth: number) {
  const { key, version } = partKey(name);
  const old = found.get(key);
  if (!old || depth < old.depth || (depth === old.depth && version > old.version)) found.set(key, { item, version, depth });
}

/** Files the user picked, such as a whole folder from `<input webkitdirectory>`. */
export function pickedFiles(files: Iterable<File>): PartFolder {
  const found = new Map<string, Found<File>>();
  for (const file of files) keep(found, file.name, file, (file.webkitRelativePath || file.name).split('/').length);
  const resolve: ResolveFile = (name) => found.get(partKey(name).key)?.item ?? null;
  return () => Promise.resolve(resolve);
}

interface DirectoryHandle {
  kind: 'directory';
  name: string;
  values(): AsyncIterable<DirectoryHandle | FileHandle>;
}
interface FileHandle {
  kind: 'file';
  name: string;
  getFile(): Promise<File>;
}
type DirectoryPicker = (options?: { id?: string; mode?: 'read' }) => Promise<DirectoryHandle>;

/** The browser's folder picker, where there is one (Chrome and Edge). */
export function directoryPicker(): DirectoryPicker | undefined {
  const picker = (globalThis as { showDirectoryPicker?: DirectoryPicker }).showDirectoryPicker;
  return typeof picker === 'function' ? picker.bind(globalThis) : undefined;
}

/**
 * A folder the user granted. Its files are listed only as far as needed: the
 * folder itself first, then its subfolders level by level, until the asked-for
 * name turns up. Later questions go on from there.
 */
export function grantedFolder(folder: DirectoryHandle): PartFolder {
  const found = new Map<string, Found<FileHandle>>();
  const levels: DirectoryHandle[][] = [[folder]];
  let depth = 1;
  let seen = 0;
  let walking: Promise<boolean> | null = null;

  /** Lists one more folder; false when there is nothing left to list. */
  const step = async (): Promise<boolean> => {
    while (levels[0]?.length === 0) {
      levels.shift();
      depth++;
    }
    const directory = levels[0]?.pop();
    if (!directory || depth > MAX_DEPTH || seen > MAX_ENTRIES) return false;
    const below: DirectoryHandle[] = [];
    for await (const entry of directory.values()) {
      if (++seen > MAX_ENTRIES) break;
      if (entry.kind === 'directory') below.push(entry);
      else keep(found, entry.name, entry, depth);
    }
    (levels[1] ??= []).push(...below);
    return true;
  };

  const find = async (key: string): Promise<FileHandle | undefined> => {
    // One walk at a time: the parts of an assembly are read side by side.
    while (!found.has(key)) {
      walking ??= step().finally(() => (walking = null));
      if (!(await walking)) break;
    }
    return found.get(key)?.item;
  };

  const resolve: ResolveFile = async (name) => (await find(partKey(name).key))?.getFile() ?? null;
  return () => Promise.resolve(resolve);
}

/** Folders granted in this tab, so the next assembly from them needs no new question. */
const granted: PartFolder[] = [];

export function rememberFolder(folder: PartFolder) {
  granted.unshift(folder);
  granted.length = Math.min(granted.length, 4);
}

/** The host's `resolveFile` first, then the folders granted in this tab. */
export async function partResolver(host: ResolveFile | undefined): Promise<ResolveFile | undefined> {
  const folders = await Promise.all(granted.map((folder) => folder().catch(() => undefined)));
  const resolvers = [host, ...folders].filter((r): r is ResolveFile => r !== undefined);
  if (resolvers.length === 0) return undefined;
  return async (name) => {
    for (const resolve of resolvers) {
      const source = await Promise.resolve(resolve(name)).catch(() => null);
      if (source) return source;
    }
    return null;
  };
}
