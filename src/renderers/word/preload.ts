import { prepareWordEngine, WordFile } from './wordClient';

let view: Promise<unknown> | null = null;

/**
 * Get ready to show a Word document: start the engine and load the viewer. Call
 * it when one is likely to be opened next, for example once your page is idle.
 * UniView does the same by itself when it is given a Word document.
 */
export async function preloadWord(): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  prepareWordEngine();
  view ??= import('./WordRenderer').catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
}

/** Files opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, Promise<WordFile>>();

/**
 * Open a file as soon as its bytes are there: the engine reads while the page
 * shows the viewer, which takes the file with {@link takeWordRead}.
 */
export function startWordRead(data: ArrayBuffer): void {
  if (typeof Worker === 'undefined') return;
  const opening = WordFile.open(data);
  opening.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The file that {@link startWordRead} opened for these bytes, once. */
export function takeWordRead(data: ArrayBuffer): Promise<WordFile> | undefined {
  const opening = started.get(data);
  started.delete(data);
  return opening;
}

/** Close a file that {@link startWordRead} opened and no viewer took. */
export function dropWordRead(data: ArrayBuffer): void {
  takeWordRead(data)?.then(
    (file) => file.close(),
    () => undefined,
  );
}
