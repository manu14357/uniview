import { openSlides, prepareSlidesEngine, type SlidesOpening } from './slidesClient';
import { warmCanvas } from '../shared/warmCanvas';

let view: Promise<unknown> | null = null;

/**
 * Get ready to show a presentation: start the engine and load the viewer. Call
 * it when one is likely to be opened next, for example once your page is idle.
 * UniView does the same by itself when it is given a presentation.
 */
export async function preloadSlides(): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  prepareSlidesEngine();
  view ??= import('./SlidesRenderer').catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
  await warmCanvas();
}

/** Files opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, SlidesOpening>();

/**
 * Open a file as soon as its bytes are there: the engine reads while the page
 * shows the viewer, which takes the file with {@link takeSlidesRead}.
 */
export function startSlidesRead(data: ArrayBuffer, _format?: string, firstPage = 1): void {
  if (typeof Worker === 'undefined') return;
  const opening = openSlides(data, undefined, Math.max(1, Math.round(firstPage) || 1) - 1);
  opening.file.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The file that {@link startSlidesRead} opened for these bytes, once. */
export function takeSlidesRead(data: ArrayBuffer): SlidesOpening | undefined {
  const opening = started.get(data);
  started.delete(data);
  return opening;
}

/** Close a file that {@link startSlidesRead} opened and no viewer took. */
export function dropSlidesRead(data: ArrayBuffer): void {
  takeSlidesRead(data)?.drop();
}
