import type { SupportedFormat } from '../../../core/types';
import type { MeshRange, ModelBlock, ModelInfo, ModelScene } from './protocol';

/**
 * Models that took a while to open are kept in the browser as the viewer
 * uploads them. Opened again, such a file is neither downloaded nor read.
 */

/** Changes with the engines; see `modelEngineStamp` in `scripts/vite-engines.ts`. */
declare const __MODEL_ENGINES__: string | undefined;
/** Change it when a {@link ModelScene} changes, so that old ones are not used. */
const LAYOUT = 1;
/** A model is also read again when an engine has changed since. */
const STAMP = `${LAYOUT}:${typeof __MODEL_ENGINES__ === 'string' ? __MODEL_ENGINES__ : ''}`;
/** Smaller files are not looked for: they open as fast as that would take. */
export const LEAST_REMEMBERED = 2_000_000;
/** Nor is it worth the space to keep a file that was read in less time. */
const SLOW_READ_MS = 200;
/** Unless it was downloaded and is larger than this. */
const LARGE_DOWNLOAD = 5_000_000;
/** The page shows the model first. */
const SAVE_AFTER_MS = 1500;

let limit = 2_000_000_000;

/** What is known of a model without loading it. */
interface Entry {
  stamp: string;
  format: SupportedFormat;
  /** Bytes of the file. */
  fileSize: number;
  /** Bytes kept here. */
  bytes: number;
  blocks: number;
  /** When it was last opened. */
  used: number;
}

/** A scene without its blocks, which are stored one by one. */
interface StoredScene {
  /** The {@link ModelInfo} without its meshes, as JSON: browsers copy that faster than many small objects. */
  info: string;
  meshes: Float64Array<ArrayBuffer>;
  matrices: Float32Array<ArrayBuffer>;
  links: Uint32Array<ArrayBuffer>;
}

export interface Remembered {
  format: SupportedFormat;
  fileSize: number;
  scene: ModelScene;
}

const MESH_SIZE = 8;
const ENTRIES = 'entries';
const SCENES = 'scenes';
const BLOCKS = 'blocks';

let opened: Promise<IDBDatabase> | null = null;

function database(): Promise<IDBDatabase> {
  opened ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('uniview-models', 1);
    request.onupgradeneeded = () => {
      for (const store of [ENTRIES, SCENES, BLOCKS]) request.result.createObjectStore(store);
    };
    request.onsuccess = () => {
      const db = request.result;
      const forget = () => (opened = null);
      db.onclose = forget;
      db.onversionchange = () => {
        db.close();
        forget();
      };
      resolve(db);
    };
    request.onerror = () => reject(request.error ?? new Error('IndexedDB is not available.'));
  });
  opened.catch(() => (opened = null));
  return opened;
}

const resultOf = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('IndexedDB failed.'));
  });

/** Writes, and waits until it is on the disk or refused. */
async function write(stores: string[], change: (store: (name: string) => IDBObjectStore) => void): Promise<void> {
  const transaction = (await database()).transaction(stores, 'readwrite');
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    // A full disk ends up here.
    transaction.onabort = transaction.onerror = () => reject(transaction.error ?? new Error('IndexedDB failed.'));
    change((name) => transaction.objectStore(name));
  });
}

const blocksOf = (key: string) => IDBKeyRange.bound([key, 0], [key, Infinity]);

function forget(keys: string[]): Promise<void> {
  if (keys.length === 0) return Promise.resolve();
  return write([ENTRIES, SCENES, BLOCKS], (store) => {
    for (const key of keys) {
      store(ENTRIES).delete(key);
      store(SCENES).delete(key);
      store(BLOCKS).delete(blocksOf(key));
    }
  });
}

/** Whether models are kept at all. */
const isOn = () => limit > 0 && typeof indexedDB !== 'undefined';

/**
 * 128 bits that stand for a text (cyrb128). A URL can hold a secret, which
 * should not be stored; `crypto.subtle` is missing on pages without HTTPS.
 */
function digest(text: string): string {
  let [a, b, c, d] = [1779033703, 3144134277, 1013904242, 2773480762];
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    a = b ^ Math.imul(a ^ code, 597399067);
    b = c ^ Math.imul(b ^ code, 2869860233);
    c = d ^ Math.imul(c ^ code, 951274213);
    d = a ^ Math.imul(d ^ code, 2716044179);
  }
  a = Math.imul(c ^ (a >>> 18), 597399067);
  b = Math.imul(d ^ (b >>> 22), 2869860233);
  c = Math.imul(a ^ (c >>> 17), 951274213);
  d = Math.imul(b ^ (d >>> 19), 2716044179);
  return [a ^ b ^ c ^ d, b ^ a, c ^ a, d ^ a].map((part) => (part >>> 0).toString(16).padStart(8, '0')).join('');
}

/** The key of a file. `identity` tells its version; name and format decide how it is read. */
export function modelKey(identity: string, fileName?: string, format?: string): string {
  return digest(JSON.stringify([identity, fileName ?? '', format ?? '']));
}

/** The model that was kept under this key, or null. Never fails. */
export async function recallModel(key: string): Promise<Remembered | null> {
  if (!isOn()) return null;
  try {
    const db = await database();
    const transaction = db.transaction([ENTRIES, SCENES, BLOCKS]);
    const entry = (await resultOf(transaction.objectStore(ENTRIES).get(key))) as Entry | undefined;
    if (!entry || entry.stamp !== STAMP) return null;
    const [stored, ...blocks] = (await Promise.all([
      resultOf(transaction.objectStore(SCENES).get(key)),
      ...Array.from({ length: entry.blocks }, (_, i) => resultOf(transaction.objectStore(BLOCKS).get([key, i]))),
    ])) as [StoredScene | undefined, ...(ModelBlock | undefined)[]];
    // Another tab may have made room in the meantime.
    if (!stored || blocks.some((block) => !block)) return null;
    write([ENTRIES], (store) => store(ENTRIES).put({ ...entry, used: Date.now() } satisfies Entry, key)).catch(() => undefined);
    const meshes: MeshRange[] = [];
    for (let i = 0; i < stored.meshes.length; i += MESH_SIZE) {
      meshes.push(Array.from(stored.meshes.subarray(i, i + MESH_SIZE)) as MeshRange);
    }
    const info = { ...(JSON.parse(stored.info) as Omit<ModelInfo, 'meshes'>), meshes };
    const scene: ModelScene = { info, blocks: blocks as ModelBlock[], matrices: stored.matrices, links: stored.links };
    return { format: entry.format, fileSize: entry.fileSize, scene };
  } catch {
    return null; // such as in a private window
  }
}

const sizeOf = ({ blocks, matrices, links, info }: ModelScene) =>
  blocks.reduce((sum, { vertices, indices, edges }) => sum + vertices.byteLength + indices.byteLength + edges.byteLength, 0) +
  matrices.byteLength +
  links.byteLength +
  info.meshes.length * MESH_SIZE * 8;

/** Makes room for `bytes` more, and removes what cannot be used any more. */
async function makeRoom(bytes: number, saving: ReadonlySet<string>): Promise<void> {
  const db = await database();
  const transaction = db.transaction([ENTRIES, BLOCKS]);
  const [keys, entries, blockKeys] = await Promise.all([
    resultOf(transaction.objectStore(ENTRIES).getAllKeys()) as Promise<string[]>,
    resultOf(transaction.objectStore(ENTRIES).getAll()) as Promise<Entry[]>,
    resultOf(transaction.objectStore(BLOCKS).getAllKeys()) as unknown as Promise<[string, number][]>,
  ]);
  const known = new Set(keys);
  // Blocks of a model that was not stored to the end, as the page was closed.
  const gone = new Set(blockKeys.map(([key]) => key).filter((key) => !known.has(key) && !saving.has(key)));
  let total = bytes;
  const byAge = keys.map((key, i) => ({ key, entry: entries[i] })).sort((a, b) => b.entry.used - a.entry.used);
  for (const { key, entry } of byAge) {
    if (entry.stamp === STAMP && total + entry.bytes <= limit) total += entry.bytes;
    else gone.add(key);
  }
  await forget([...gone]);
}

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const saving = new Set<string>();
/** Counts how often everything was forgotten: what is being stored then stops. */
let cleared = 0;

async function save(key: string, { format, fileSize, scene }: Remembered): Promise<void> {
  const bytes = sizeOf(scene);
  // One model may not push out all others.
  if (bytes > limit / 2) return;
  const before = cleared;
  await pause(SAVE_AFTER_MS);
  if (before !== cleared) return;
  await makeRoom(bytes, saving);
  const { blocks, matrices, links } = scene;
  // One by one: the browser copies each at once, which the user must not feel.
  for (const [i, block] of blocks.entries()) {
    if (before !== cleared) return;
    await write([BLOCKS], (store) => store(BLOCKS).put(block, [key, i]));
    await pause(0);
  }
  if (before !== cleared) return;
  const { meshes, ...info } = scene.info;
  const stored: StoredScene = {
    info: JSON.stringify(info),
    meshes: Float64Array.from(meshes.flat()),
    matrices,
    links,
  };
  const entry: Entry = { stamp: STAMP, format, fileSize, bytes, blocks: blocks.length, used: Date.now() };
  // Last, so that a model is only found when all of it is there.
  await write([SCENES, ENTRIES], (store) => {
    store(SCENES).put(stored, key);
    store(ENTRIES).put(entry, key);
  });
}

/**
 * Keeps a model that was slow to get. `readMs` is what the engine took,
 * `isDownload` tells that the file came over the network. Never fails.
 */
export function rememberModel(key: string, model: Remembered, readMs: number, isDownload: boolean): void {
  if (!isOn() || saving.has(key) || model.fileSize < LEAST_REMEMBERED) return;
  if (readMs < SLOW_READ_MS && !(isDownload && model.fileSize >= LARGE_DOWNLOAD)) return;
  saving.add(key);
  save(key, model)
    .catch(() => forget([key]).catch(() => undefined)) // such as when the disk is full
    .finally(() => saving.delete(key));
}

/**
 * How many bytes of opened 3D models UniView may keep in the browser, so that
 * they open at once the next time; 2 GB unless you change it. `0` keeps none
 * and removes those that are there. Call it before models are opened.
 */
export function setModelCacheLimit(bytes: number): void {
  limit = Number.isFinite(bytes) ? Math.max(0, bytes) : bytes === Infinity ? Infinity : 0;
  if (limit === 0) clearModelCache().catch(() => undefined);
}

/** Removes all 3D models that UniView keeps in the browser, for example when a user signs out. */
export async function clearModelCache(): Promise<void> {
  cleared++;
  if (typeof indexedDB === 'undefined') return;
  await write([ENTRIES, SCENES, BLOCKS], (store) => {
    for (const name of [ENTRIES, SCENES, BLOCKS]) store(name).clear();
  });
}
