import type { ViewSize } from '../pages/types';
import { openPdf, preparePdfEngine, type PdfOpening } from './pdfClient';
import { warmCanvas } from '../shared/warmCanvas';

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
  await warmCanvas();
}

/** Files opened before the viewer was shown, by their bytes. */
const started = new WeakMap<ArrayBuffer, PdfOpening>();

/**
 * Open a file as soon as its bytes are there: the engine reads while the page
 * shows the viewer, which takes the file with {@link takePdfRead}.
 */
export function startPdfRead(data: ArrayBuffer, _format?: string, firstPage = 1, view?: ViewSize): void {
  if (typeof Worker === 'undefined') return;
  const opening = openPdf(data, '', view && { index: Math.max(1, Math.round(firstPage) || 1) - 1, view });
  opening.file.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The file that {@link startPdfRead} opened for these bytes, once. */
export function takePdfRead(data: ArrayBuffer): PdfOpening | undefined {
  const opening = started.get(data);
  started.delete(data);
  return opening;
}

/** Close a file that {@link startPdfRead} opened and no viewer took. */
export function dropPdfRead(data: ArrayBuffer): void {
  takePdfRead(data)?.drop();
}
