import { modelKey } from '../../src/renderers/model/shared/remembered';

/**
 * Small pictures of files, kept on the disk, so that a folder that was looked
 * at before has its pictures at once. Everything here may fail, such as when
 * the disk is full: then a picture is only made once more.
 */

declare const __MODEL_ENGINES__: string | undefined;
/** Change it when pictures are made in another way. A model is also drawn again when an engine has changed. */
const LAYOUT = 1;
const ENGINES = typeof __MODEL_ENGINES__ === 'string' ? __MODEL_ENGINES__ : '';

/** All of them together. */
const MOST_BYTES = 300_000_000;
/** So much stays when room is made, so that it is not made for each new one. */
const LEFT = 0.8;
/** Room is looked for after so many new ones, and after the first. */
const LOOK_AFTER = 100;
/** When one was used is only as exact as this: to write it each time would cost more than it is worth. */
const USED_MS = 24 * 60 * 60 * 1000;
/** What is made in less time is not kept. */
export const WORTH_MS = 15;

interface Stored {
  bytes: ArrayBuffer;
  type: string;
  /** The colour around a model. */
  background?: string;
  /** For one that was drawn: the colours of the app then. */
  theme?: string;
}
interface About {
  size: number;
  used: number;
}
export type KeptPicture = Omit<Stored, 'bytes' | 'type'> & { blob: Blob };

const ABOUT = 'about';
const PICTURES = 'pictures';

let opened: Promise<IDBDatabase> | null = null;

function database(): Promise<IDBDatabase> {
  opened ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('uniview-pictures', 1);
    request.onupgradeneeded = () => [ABOUT, PICTURES].forEach((name) => request.result.createObjectStore(name));
    request.onsuccess = () => {
      const db = request.result;
      db.onclose = () => (opened = null);
      db.onversionchange = () => {
        db.close();
        opened = null;
      };
      resolve(db);
    };
    request.onerror = () => reject(request.error ?? new Error('Nothing can be kept here.'));
  });
  opened.catch(() => (opened = null));
  return opened;
}

const resultOf = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('It could not be read.'));
  });

async function write(change: (about: IDBObjectStore, pictures: IDBObjectStore) => void): Promise<void> {
  const transaction = (await database()).transaction([ABOUT, PICTURES], 'readwrite');
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onabort = transaction.onerror = () => reject(transaction.error ?? new Error('It could not be written.'));
    change(transaction.objectStore(ABOUT), transaction.objectStore(PICTURES));
  });
}

/** Tells a version of a file, and how its picture is made, from all others. Nobody can read a path out of it. */
export const pictureKey = ({ path, modified, size }: { path: string; modified: number; size: number }, how: 'model' | number): string =>
  modelKey(JSON.stringify([LAYOUT, how, path, modified, size, how === 'model' ? ENGINES : '']));

/** The picture under this key, or `null`. One that was drawn for other colours does not count. */
export async function recallPicture(key: string, theme?: string): Promise<KeptPicture | null> {
  if (typeof indexedDB === 'undefined') return null;
  try {
    const transaction = (await database()).transaction([ABOUT, PICTURES]);
    const [stored, about] = await Promise.all([resultOf<Stored | undefined>(transaction.objectStore(PICTURES).get(key)), resultOf<About | undefined>(transaction.objectStore(ABOUT).get(key))]);
    if (!stored || (stored.theme && theme && stored.theme !== theme)) return null;
    if (about && Date.now() - about.used > USED_MS) write((all) => all.put({ ...about, used: Date.now() }, key)).catch(() => undefined);
    const { bytes, type, ...rest } = stored;
    return { ...rest, blob: new Blob([bytes], { type }) };
  } catch {
    return null;
  }
}

/** The keys to remove, the ones used longest ago first, until there is room. */
export function tooMany(all: readonly (About & { key: string })[], most: number): string[] {
  let size = all.reduce((sum, one) => sum + one.size, 0);
  if (size <= most) return [];
  const gone: string[] = [];
  for (const one of [...all].sort((a, b) => a.used - b.used)) {
    if (size <= most * LEFT) break;
    gone.push(one.key);
    size -= one.size;
  }
  return gone;
}

async function makeRoom(): Promise<void> {
  const store = (await database()).transaction([ABOUT]).objectStore(ABOUT);
  const [keys, all] = await Promise.all([resultOf(store.getAllKeys()) as Promise<string[]>, resultOf<About[]>(store.getAll())]);
  const gone = tooMany(
    all.map((one, i) => ({ ...one, key: keys[i] })),
    MOST_BYTES,
  );
  if (gone.length) await write((about, pictures) => gone.forEach((key) => (about.delete(key), pictures.delete(key))));
}

let added = 0;
/** Counts how often all were removed: what is being kept then is not. */
let cleared = 0;

/** Keeps a picture. It is drawn at once, so that the given one can be released after this. `isPhoto`: nothing can be seen through it. */
export function keepPicture(key: string, image: ImageBitmap, { isPhoto = false, ...rest }: { isPhoto?: boolean; background?: string; theme?: string } = {}): void {
  if (typeof indexedDB === 'undefined') return;
  const canvas = document.createElement('canvas');
  canvas.width = image.width;
  canvas.height = image.height;
  canvas.getContext('2d')?.drawImage(image, 0, 0);
  const before = cleared;
  const done = async (blob: Blob | null) => {
    // Its pixels are given back at once.
    canvas.width = 0;
    if (!blob) return;
    const bytes = await blob.arrayBuffer();
    if (before !== cleared) return;
    await write((about, pictures) => {
      pictures.put({ ...rest, bytes, type: blob.type } satisfies Stored, key);
      about.put({ size: bytes.byteLength, used: Date.now() } satisfies About, key);
    });
    if (added++ % LOOK_AFTER === 0) await makeRoom();
  };
  // Where there is no WebP, a browser makes a PNG of it.
  canvas.toBlob((blob) => void done(blob).catch(() => undefined), isPhoto ? 'image/jpeg' : 'image/webp', 0.88);
}

/** Removes all kept pictures. */
export async function clearPictures(): Promise<void> {
  cleared++;
  if (typeof indexedDB !== 'undefined') await write((about, pictures) => (about.clear(), pictures.clear()));
}
