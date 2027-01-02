import { urlOf } from '../api';
import { isRemote } from '../remote/address';
import type { Entry } from '../entry';
import { keepPicture, pictureKey, recallPicture, WORTH_MS } from '../keptPictures';
import { extensionOf, kindOf } from '../kinds';

const MOST_AT_ONCE = 6;
/** From the disk they come fast. */
const MOST_RECALLED = 12;
/** So high, in pixels, are the pictures on the disk: for a list, and for a wall of large ones. */
const HEIGHTS = [360, 960];
/** A smaller file may have a smaller picture than is asked for, which stays as it is. */
const SMALL_FILE = 1e6;
/** All small pictures together, in pixels of four bytes each: about 100 MB. */
const MOST_KEPT = 25e6;
/** The proportions of so many pictures are remembered. They take little room. */
const MOST_SHAPES = 50_000;
/** Larger files take the page long, and are shown by their kind. */
const LARGEST = 200e6;
/** The first picture of a video is often black. */
const STILL_AT_S = 1;
/** What gives no picture in this time never will. */
const MOST_WAITED_MS = 20_000;

const keyOf = ({ path, modified, isOnline }: Entry) => `${path}|${modified}|${isOnline ?? false}`;

// ── Proportions ────────────────────────────────────────────────────────────

const shapes = new Map<string, number>();

/** Width divided by height, once the picture was loaded. */
export const shapeOf = (entry: Entry): number | undefined => shapes.get(keyOf(entry));

/** Tells whether it is new. */
function keepShape(key: string, shape: number): boolean {
  if (shapes.get(key) === shape || !(shape > 0) || !Number.isFinite(shape)) return false;
  shapes.set(key, shape);
  if (shapes.size > MOST_SHAPES) shapes.delete(shapes.keys().next().value!);
  return true;
}

// ── One after another ──────────────────────────────────────────────────────

/** Lets only so many run at once. The one asked for last is next: it is the one on the screen. */
export function inTurns(most: number) {
  let busy = 0;
  const waiting: (() => void)[] = [];
  const next = () => {
    while (busy < most && waiting.length) waiting.pop()!();
  };
  return <T>(work: () => Promise<T>, signal: AbortSignal): Promise<T> =>
    new Promise<T>((resolve, reject) => {
      const begin = () => {
        signal.removeEventListener('abort', leave);
        busy++;
        work()
          .then(resolve, reject)
          .finally(() => {
            busy--;
            next();
          });
      };
      const leave = () => {
        const at = waiting.indexOf(begin);
        if (at >= 0) waiting.splice(at, 1);
        reject(signal.reason as Error);
      };
      if (signal.aborted) return leave();
      signal.addEventListener('abort', leave, { once: true });
      waiting.push(begin);
      next();
    });
}

const inTurn = inTurns(MOST_AT_ONCE);
const inShortTurn = inTurns(MOST_RECALLED);

// ── Pictures ───────────────────────────────────────────────────────────────

/** Small pictures that were used last, the latest one last. */
const kept = new Map<string, { image: ImageBitmap; height: number }>();
let keptPixels = 0;

function drop(key: string) {
  const old = kept.get(key);
  if (!old) return;
  kept.delete(key);
  keptPixels -= old.image.width * old.image.height;
  old.image.close();
}

function keep(key: string, image: ImageBitmap, height: number) {
  drop(key);
  kept.set(key, { image, height });
  keptPixels += image.width * image.height;
  for (const old of kept.keys()) {
    if (keptPixels <= MOST_KEPT || old === key) return;
    drop(old);
  }
}

const small = (height: number): ImageBitmapOptions => ({ resizeHeight: Math.max(Math.round(height), 1), resizeQuality: 'medium' });

/** The same picture, not higher than this. The given one is released when it is not the same. */
async function lowered(image: ImageBitmap, height: number): Promise<ImageBitmap> {
  if (image.height <= height) return image;
  const made = await createImageBitmap(image, small(height));
  image.close();
  return made;
}

async function smallPicture(entry: Entry, height: number, signal: AbortSignal): Promise<ImageBitmap> {
  const response = await fetch(urlOf(entry, true), { signal });
  if (!response.ok) throw new Error('The picture could not be read.');
  const bytes = await response.blob();
  if (extensionOf(entry.name) !== 'svg') return bytes.size > SMALL_FILE ? createImageBitmap(bytes, small(height)) : lowered(await createImageBitmap(bytes), height);
  // A drawing has no pixels of its own, and can only be made small by an element.
  const image = new Image();
  const address = URL.createObjectURL(new Blob([bytes], { type: 'image/svg+xml' }));
  try {
    image.src = address;
    await image.decode();
    const [wide, high] = [image.naturalWidth || 400, image.naturalHeight || 300];
    return await createImageBitmap(image, { resizeWidth: Math.max(Math.round((wide / high) * height), 1), resizeHeight: Math.max(Math.round(height), 1) });
  } finally {
    URL.revokeObjectURL(address);
  }
}

/** A picture out of a video, a second behind its start. */
async function stillOf(entry: Entry, height: number, signal: AbortSignal): Promise<ImageBitmap> {
  const video = document.createElement('video');
  const until = (name: string) =>
    new Promise<void>((resolve, reject) => {
      video.addEventListener(name, () => resolve(), { once: true });
      video.addEventListener('error', () => reject(new Error('The video cannot be played here.')), { once: true });
      signal.addEventListener('abort', () => reject(signal.reason as Error), { once: true });
      setTimeout(() => reject(new Error('The video took too long.')), MOST_WAITED_MS);
    });
  try {
    video.crossOrigin = 'anonymous';
    video.muted = true;
    video.preload = 'auto';
    const isReady = until('loadeddata');
    video.src = urlOf(entry, true);
    await isReady;
    if (!video.videoWidth) throw new Error('The video has no picture that could be shown.');
    const at = Math.min(STILL_AT_S, (video.duration || 0) / 3);
    if (at > 0.05) {
      const isThere = until('seeked');
      video.currentTime = at;
      await isThere;
    }
    return await createImageBitmap(video, { resizeWidth: Math.max(Math.round((video.videoWidth / video.videoHeight) * height), 1), resizeHeight: Math.max(Math.round(height), 1) });
  } finally {
    // Otherwise it goes on loading, and holds on to the file.
    video.removeAttribute('src');
    video.load();
  }
}

/** Of files on servers and phones there is none: all of each would be fetched for it. */
export const canHavePicture = ({ name, path, size }: Entry) => !isRemote(path) && !/^tiff?$/.test(extensionOf(name)) && (kindOf(name).group === 'video' || size <= LARGEST);

/** What is done with a small picture. It is only good until this is done: after that it can be released. */
type Show = (image: ImageBitmap) => void;

/** Gives a picture that is still there to `show`, at once. Tells whether it was. */
export function showKept(entry: Entry, height: number, show: Show): boolean {
  const key = keyOf(entry);
  const old = kept.get(key);
  if (!old || old.height < height) return false;
  kept.delete(key);
  kept.set(key, old);
  show(old.image);
  return true;
}

/** One from the disk that is high enough, if there is one. */
async function recalled(entry: Entry, height: number, signal: AbortSignal): Promise<ImageBitmap | null> {
  return inShortTurn(async () => {
    for (const high of HEIGHTS) {
      if (high < height) continue;
      const found = await recallPicture(pictureKey(entry, high));
      if (found) return createImageBitmap(found.blob).then((image) => lowered(image, height)).catch(() => null);
    }
    return null;
  }, signal);
}

/** Made from the file, and kept on the disk when that took a while. */
async function made(entry: Entry, height: number, signal: AbortSignal): Promise<ImageBitmap> {
  if (entry.isOnline) throw new Error('The file is only in the cloud.');
  const started = performance.now();
  const high = HEIGHTS.find((one) => one >= height) ?? Math.ceil(height);
  const image = await (kindOf(entry.name).group === 'video' ? stillOf : smallPicture)(entry, high, signal);
  if (HEIGHTS.includes(high) && performance.now() - started >= WORTH_MS) keepPicture(pictureKey(entry, high), image, { isPhoto: /^(jpe?g|jpe|jfif)$/.test(extensionOf(entry.name)) || kindOf(entry.name).group === 'video' });
  return lowered(image, height);
}

/** Makes a small picture and gives it to `show`. Tells whether its proportions were not known before. */
export async function loadPicture(entry: Entry, height: number, show: Show, signal: AbortSignal): Promise<boolean> {
  const key = keyOf(entry);
  const image = (await recalled(entry, height, signal)) ?? (await inTurn(() => made(entry, height, signal), signal));
  if (signal.aborted) {
    image.close();
    return false;
  }
  const isNew = keepShape(key, image.width / image.height);
  keep(key, image, height);
  show(image);
  return isNew;
}
