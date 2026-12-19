import { PdfFile, preparePdfEngine } from './pdfClient';

let view: Promise<unknown> | null = null;

/**
 * Get ready to show a PDF file: start the engine and load the viewer. Call it
 * when a PDF is likely to be opened next, for example once your page is idle.
 * UniView does the same by itself when it is given a PDF file.
 */
export async function preloadPdf(): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  preparePdfEngine();
  view ??= import('./PdfRenderer').catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
}

/** Files opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, Promise<PdfFile>>();

/**
 * Open a file as soon as its bytes are there: the engine reads while the page
 * shows the viewer, which takes the file with {@link takePdfRead}.
 */
export function startPdfRead(data: ArrayBuffer): void {
  if (typeof Worker === 'undefined') return;
  const opening = PdfFile.open(data);
  opening.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The file that {@link startPdfRead} opened for these bytes, once. */
export function takePdfRead(data: ArrayBuffer): Promise<PdfFile> | undefined {
  const opening = started.get(data);
  started.delete(data);
  return opening;
}

/** Close a file that {@link startPdfRead} opened and no viewer took. */
export function dropPdfRead(data: ArrayBuffer): void {
  takePdfRead(data)?.then(
    (file) => file.close(),
    () => undefined,
  );
}
