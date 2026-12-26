import type { ResolveFile } from '../../src';
import { previewModel } from '../../src/preview/readPreview';
import type { SavedImage } from '../../src/preview/picture';
import { partsOf, urlOf, type Entry } from './api';
import { kindOf } from './kinds';

/** A picture as large as a card needs it, on a screen with fine pixels. */
const WIDTH = 360;
const HEIGHT = 270;
/** Kept until the app is closed, and never on the disk. */
const MOST_KEPT = 500;
const MOST_AT_ONCE = 4;
/** So much is read to draw a model without a saved picture: enough for most, and it stays quick. */
const LARGEST_DRAWN = 40e6;

export interface Picture {
  image: ImageBitmap;
  /** The colour around the model. */
  background?: string;
}

const kept = new Map<string, Promise<Picture | null>>();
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
  }
}

async function small({ image, content: { x, y, width, height }, background }: SavedImage): Promise<Picture> {
  const shrink = Math.min(1, WIDTH / width, HEIGHT / height);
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
  const drawn = await drawPicture(url, model, { fileName: entry.name, theme, resolveFile: partsOf(entry) as ResolveFile, most: LARGEST_DRAWN, signal });
  return drawn && small(drawn);
}

export const hasThumbnail = ({ name, isFolder }: Entry) => !isFolder && kindOf(name).group === 'model';

/** The picture of a 3D model, or `null` if it has none. `signal` ends the wait for one that is not on the screen any more. */
export function thumbnailOf(entry: Entry, theme: 'light' | 'dark', signal: AbortSignal): Promise<Picture | null> {
  const key = `${entry.path}|${entry.modified}`;
  const known = kept.get(key);
  if (known) {
    // The ones used last are kept longest.
    kept.delete(key);
    kept.set(key, known);
    return known;
  }
  const making = inTurn(async () => {
    signal.throwIfAborted();
    return make(entry, theme, signal);
  });
  kept.set(key, making);
  making.catch(() => {
    if (signal.aborted) kept.delete(key); // to be made when it is seen again
  });
  for (const old of kept.keys()) {
    if (kept.size <= MOST_KEPT) break;
    kept.delete(old);
  }
  return making;
}
