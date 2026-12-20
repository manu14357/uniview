import { formatFromBytes } from '../../core/formats';
import type { SupportedFormat } from '../../core/types';
import { openPicture, type Picture } from './picture';
import { openTiff, prepareTiffEngine, type TiffFile } from './tiffClient';

/** An opened image: one the browser shows, or a TIFF file. */
export type OpenImage = { picture: Picture; tiff?: undefined } | { tiff: TiffFile; picture?: undefined };

/** The content decides, not the name: scans are often named `.jpg`, and photos `.tif`. */
async function openImage(data: ArrayBuffer, format: SupportedFormat): Promise<OpenImage> {
  const found = formatFromBytes(data);
  if (found === 'tiff' || (format === 'tiff' && !/^(png|jpg|gif|webp|bmp|avif)$/.test(found ?? ''))) {
    return { tiff: await openTiff(data.slice(0)) };
  }
  return { picture: await openPicture(data, format === 'tiff' ? found! : format) };
}

/** Images opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, Promise<OpenImage>>();

/** Open an image as soon as its bytes are there; the viewer takes it with {@link takeImageRead}. */
export function startImageRead(data: ArrayBuffer, format: SupportedFormat): void {
  if (typeof Image === 'undefined') return; // server rendering
  const opening = openImage(data, format);
  opening.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The image that {@link startImageRead} opened for these bytes, once; or one opened now. */
export function takeImageRead(data: ArrayBuffer, format: SupportedFormat): Promise<OpenImage> {
  const opening = started.get(data) ?? openImage(data, format);
  started.delete(data);
  return opening;
}

export const closeImage = ({ picture, tiff }: OpenImage) => (picture ?? tiff).close();

/** Close an image that {@link startImageRead} opened and no viewer took. */
export function dropImageRead(data: ArrayBuffer): void {
  const opening = started.get(data);
  started.delete(data);
  opening?.then(closeImage, () => undefined);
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
