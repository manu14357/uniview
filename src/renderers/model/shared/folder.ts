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

type Permission = 'granted' | 'denied' | 'prompt';
interface DirectoryHandle {
  kind: 'directory';
  name: string;
  values(): AsyncIterable<DirectoryHandle | FileHandle>;
  getDirectoryHandle(name: string): Promise<DirectoryHandle>;
  resolve?(entry: FileHandle): Promise<string[] | null>;
  isSameEntry(other: DirectoryHandle): Promise<boolean>;
  queryPermission?(options: { mode: 'read' }): Promise<Permission>;
  requestPermission?(options: { mode: 'read' }): Promise<Permission>;
}
/** A file the browser can tell the place of, such as one from `showOpenFilePicker`. */
export interface FileHandle {
  kind: 'file';
  name: string;
  getFile(): Promise<File>;
}
export type DirectoryPicker = (options?: { id?: string; mode?: 'read' }) => Promise<DirectoryHandle>;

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

/** Folders granted in this tab or on an earlier visit, newest first. */
const granted: { handle?: DirectoryHandle; folder: PartFolder }[] = [];
/** Folders granted on an earlier visit that the browser wants to ask about again. */
const asking: DirectoryHandle[] = [];
const KEPT = 8;

// The browser keeps folder handles in IndexedDB; the permission it may ask again.
const STORE = 'folders';
function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('uniview', 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('IndexedDB is not available.'));
  });
}
async function stored(write?: DirectoryHandle[]): Promise<DirectoryHandle[]> {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const store = db.transaction(STORE, write ? 'readwrite' : 'readonly').objectStore(STORE);
      const request = write ? store.put(write, 'granted') : store.get('granted');
      request.onsuccess = () => resolve(write ?? (request.result as DirectoryHandle[] | undefined) ?? []);
      request.onerror = () => reject(request.error ?? new Error('IndexedDB failed.'));
    });
  } finally {
    db.close();
  }
}

let restoring: Promise<void> | null = null;
/** Takes up the folders of earlier visits, once. */
function restore(): Promise<void> {
  restoring ??= (async () => {
    if (typeof indexedDB === 'undefined') return;
    for (const handle of await stored().catch(() => [])) {
      const permission = await handle.queryPermission?.({ mode: 'read' }).catch(() => 'denied' as const);
      if (permission === 'granted') granted.push({ handle, folder: grantedFolder(handle) });
      else if (permission === 'prompt') asking.push(handle);
    }
  })();
  return restoring;
}

/** Remembers a folder the user gave, in this tab and, where it can, for later visits. */
export function rememberFolder(folder: PartFolder, handle?: DirectoryHandle) {
  granted.unshift({ handle, folder });
  granted.length = Math.min(granted.length, KEPT);
  if (!handle || typeof indexedDB === 'undefined') return;
  void (async () => {
    const kept = [handle];
    for (const old of await stored().catch(() => [])) {
      if (kept.length < KEPT && !(await old.isSameEntry(handle).catch(() => false))) kept.push(old);
    }
    await stored(kept);
  })().catch(() => undefined);
}

/** The names of folders from earlier visits that need the user's OK again. */
export async function foldersToAllow(): Promise<string[]> {
  await restore();
  return asking.map((handle) => handle.name);
}

/** Asks the browser again for those folders; call it from a click. True if one was allowed. */
export async function allowFolders(): Promise<boolean> {
  const handles = asking.splice(0);
  // All requests start within the click, which the browser asks for.
  const answers = await Promise.all(handles.map((handle) => handle.requestPermission?.({ mode: 'read' }).catch(() => 'denied' as const)));
  handles.forEach((handle, i) => {
    if (answers[i] === 'granted') granted.unshift({ handle, folder: grantedFolder(handle) });
    else if (answers[i] === 'prompt') asking.push(handle);
  });
  return answers.includes('granted');
}

/** Where opened files are, by name, as far as the page that opened them knows. */
const places = new Map<string, FileHandle>();

/**
 * Tells UniView where a file the user opened is, as `showOpenFilePicker` or a
 * drop (`DataTransferItem.getAsFileSystemHandle`) gives it. When the file is in
 * a folder the user granted, an assembly's parts are looked for beside it first.
 */
export function setFileHandle(handle: FileHandle) {
  places.set(handle.name.toLowerCase(), handle);
}

/** The folder of the opened file, if it is inside a granted folder. */
async function folderOf(fileName: string): Promise<PartFolder | undefined> {
  const file = places.get(baseName(fileName).toLowerCase());
  if (!file) return undefined;
  for (const { handle } of granted) {
    const path = handle && (await handle.resolve?.(file).catch(() => null));
    if (!handle || !path) continue;
    let folder = handle;
    for (const name of path.slice(0, -1)) folder = await folder.getDirectoryHandle(name);
    return grantedFolder(folder);
  }
  return undefined;
}

/**
 * The host's `resolveFile` first, then the opened file's own folder, then the
 * folders the user granted in this tab or on an earlier visit.
 */
export async function partResolver(host: ResolveFile | undefined, fileName: string): Promise<ResolveFile | undefined> {
  await restore().catch(() => undefined);
  const own = await folderOf(fileName).catch(() => undefined);
  const folders = await Promise.all(
    [own, ...granted.map(({ folder }) => folder)].map((folder) => folder?.().catch(() => undefined)),
  );
  const resolvers = [host, ...folders].filter((r): r is ResolveFile => r !== undefined);
  if (resolvers.length === 0) return undefined;
  return async (name, part) => {
    for (const resolve of resolvers) {
      const source = await Promise.resolve(resolve(name, part)).catch(() => null);
      if (source) return source;
    }
    return null;
  };
}
