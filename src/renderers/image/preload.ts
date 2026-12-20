import { formatFamily, formatFromBytes } from '../../core/formats';
import type { SupportedFormat } from '../../core/types';
import { openPicture, type Picture } from './picture';
import { openTiff, prepareTiffEngine, type TiffFile } from './tiffClient';

/** An opened image: one the browser shows, or a TIFF file. */
export type OpenImage = { picture: Picture; tiff?: undefined } | { tiff: TiffFile; picture?: undefined };

/** The content decides, not the name: scans are often named `.jpg`, and drawings `.png`. */
async function openImage(data: ArrayBuffer, format: SupportedFormat, signal: AbortSignal): Promise<OpenImage> {
  const found = formatFromBytes(data);
  const kind = found && formatFamily(found) === 'image' ? found : format;
  return kind === 'tiff' ? { tiff: await openTiff(data, signal) } : { picture: await openPicture(data, kind) };
}

/** An image on its way to be open. */
export interface ImageOpening {
  image: Promise<OpenImage>;
  /** Not wanted any more: closes the image, also when it is open already. */
  drop: () => void;
}

function beginImage(data: ArrayBuffer, format: SupportedFormat): ImageOpening {
  const controller = new AbortController();
  const image = openImage(data, format, controller.signal);
  const drop = () => {
    controller.abort();
    image.then(
      ({ picture, tiff }) => (picture ?? tiff).close(),
      () => undefined,
    );
  };
  return { image, drop };
}

/** Images opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, ImageOpening>();

/** Open an image as soon as its bytes are there; the viewer takes it with {@link takeImageRead}. */
export function startImageRead(data: ArrayBuffer, format: SupportedFormat): void {
  if (typeof Image === 'undefined') return; // server rendering
  const opening = beginImage(data, format);
  opening.image.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The image that {@link startImageRead} opened for these bytes, once; or one opened now. */
export function takeImageRead(data: ArrayBuffer, format: SupportedFormat): ImageOpening {
  const opening = started.get(data) ?? beginImage(data, format);
  started.delete(data);
  return opening;
}

/** Close an image that {@link startImageRead} opened and no viewer took. */
export function dropImageRead(data: ArrayBuffer): void {
  const opening = started.get(data);
  started.delete(data);
  opening?.drop();
}

let view: Promise<unknown> | null = null;

/**
 * Get ready to show an image: load the viewer, and for TIFF files their engine.
 * Call it when one is likely to be opened next, for example once your page is
 * idle. UniView does the same by itself when it is given an image.
 */
export async function preloadImage(format: SupportedFormat = 'png'): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  if (format === 'tiff') prepareTiffEngine();
  view ??= import('./ImageRenderer').catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
}
