import type { ResolveFile } from '../../src';
import { previewModel } from '../../src/preview/readPreview';
import type { SavedImage } from '../../src/preview/picture';
import { partsOf, urlOf, type Entry } from './api';
import { extensionOf, kindOf } from './kinds';
import { isRemote } from './remote/address';

/** A picture as large as a card needs it, on a screen with fine pixels. */
const WIDTH = 360;
const HEIGHT = 270;
/** Kept until the app is closed, and never on the disk. */
const MOST_KEPT = 500;
const MOST_AT_ONCE = 4;
/** So much is read at once to draw a model without a saved picture: enough for most, and it stays quick. */
export const LARGEST_QUICK = 40e6;
/** Larger ones take seconds, and memory of about four times their size. */
export const LARGEST_DRAWN = 1e9;
/** Programs save no picture in these: all of the file is read for one. */
const NEVER_SAVED = /^(step|stp|stpz|p21|iges|igs|x_t|x_b|sat|sab|gltf|glb|stl|obj|3mf|usd[acz]?)$/;

export interface Picture {
  image: ImageBitmap;
  /** The colour around the model. */
  background?: string;
}

/** A picture that is there, or is being made for those who wait for it. */
interface Making {
  picture: Promise<Picture | null>;
  waiting: number;
  stop: AbortController;
  /** Starts one that waits for its turn. */
  start?: () => void;
}

const kept = new Map<string, Making>();
let busy = 0;
const waiting: (() => void)[] = [];

async function inTurn<T>(work: () => Promise<T>): Promise<T> {
  if (busy >= MOST_AT_ONCE) await new Promise<void>((resolve) => waiting.push(resolve));
  else busy++;
  try {
    return await work();
  } finally {
    // The last one that asked is the one on the screen.
    const next = waiting.pop();
    if (next) next();
    else busy--;
    nextSlow();
  }
}

/** Large files are read one after another, once the quick ones are done, so that a network drive stays usable. */
const slow: Making[] = [];
let isSlowBusy = false;
let isPaused = false;

function nextSlow() {
  if (!isSlowBusy && !isPaused && busy === 0) slow.at(-1)?.start?.();
}

/** While an open file is looked at, no further large one is read for the folder behind it. */
export function pauseSlow(on: boolean) {
  isPaused = on;
  nextSlow();
}

function inSlowTurn<T>(making: Making, work: () => Promise<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const leave = () => {
      const at = slow.indexOf(making);
      if (at >= 0) slow.splice(at, 1);
      making.start = undefined;
    };
    making.start = () => {
      leave();
      // One that is started before its turn does not hold up the others.
      const isTurn = !isSlowBusy;
      isSlowBusy = true;
      work()
        .then(resolve, reject)
        .finally(() => {
          if (isTurn) isSlowBusy = false;
          nextSlow();
        });
    };
    making.stop.signal.addEventListener('abort', () => {
      if (making.start) leave();
      reject(making.stop.signal.reason as Error);
    });
    slow.push(making);
    nextSlow();
  });
}

async function small({ image, content: { x, y, width, height }, background }: SavedImage, most = 1): Promise<Picture> {
  const shrink = Math.min(1, (most * WIDTH) / width, (most * HEIGHT) / height);
  const size = { resizeWidth: Math.max(1, Math.round(width * shrink)), resizeHeight: Math.max(1, Math.round(height * shrink)), resizeQuality: 'high' as const };
  const picture = await createImageBitmap(image, x, y, width, height, size);
  image.close();
  return { image: picture, background };
}

async function make(entry: Entry, theme: 'light' | 'dark', signal: AbortSignal): Promise<Picture | null> {
  const url = urlOf(entry);
  const model = await previewModel(url, { fileName: entry.name, signal });
  if (!model) return null;
  if (model.picture) return small(model.picture);
  const { drawPicture } = await import('../../src/preview/drawnPicture');
  const drawn = await drawPicture(url, model, { fileName: entry.name, theme, resolveFile: partsOf(entry) as ResolveFile, most: isSlow(entry) ? LARGEST_DRAWN : LARGEST_QUICK, signal });
  // That of a large file is also the one beside the list.
  return drawn && small(drawn, isSlow(entry) ? 2 : 1);
}

/** What is on a server or phone is never fetched by itself. */
export const hasThumbnail = ({ name, path, isFolder }: Entry) => !isFolder && !isRemote(path) && kindOf(name).group === 'model';

/** Its picture takes a while, as all of a large file has to be read for it. */
export const isSlow = ({ name, size }: Entry) => size > LARGEST_QUICK && size <= LARGEST_DRAWN && NEVER_SAVED.test(extensionOf(name));

/**
 * The picture of a 3D model, or `null` if it has none. `signal` ends the wait: one that nobody waits for is not
 * made to its end. With `isNext`, a large file does not wait for its turn.
 */
export function thumbnailOf(entry: Entry, theme: 'light' | 'dark', signal: AbortSignal, isNext = false): Promise<Picture | null> {
  const key = `${entry.path}|${entry.modified}`;
  let making = kept.get(key);
  // The ones used last are kept longest.
  kept.delete(key);
  if (!making) {
    const stop = new AbortController();
    const work = async () => {
      stop.signal.throwIfAborted();
      return make(entry, theme, stop.signal);
    };
    const own: Making = { picture: Promise.resolve(null), waiting: 0, stop };
    own.picture = isSlow(entry) ? inSlowTurn(own, work) : inTurn(work);
    own.picture.catch(() => undefined);
    making = own;
  }
  kept.set(key, making);
  const { picture, stop } = making;
  let isDone = false;
  const done = () => (isDone = true);
  picture.then(done, done);
  making.waiting++;
  const current = making;
  signal.addEventListener('abort', () => {
    if (--current.waiting > 0 || isDone) return;
    if (kept.get(key) === current) kept.delete(key); // to be made when it is seen again
    stop.abort();
  });
  if (isNext) making.start?.();
  for (const [old, { waiting: count }] of kept) {
    if (kept.size <= MOST_KEPT) break;
    if (count === 0) kept.delete(old);
  }
  return picture;
}
