import { EngineHost } from '../shared/engineHost';
import { sheetEngineUrl } from './engineUrl';
import type { OpenedWorkbook, SheetApi } from './protocol';

/** The spreadsheet engine in its worker, which stays for the next file. */
export const sheetEngine = new EngineHost<SheetApi>(
  () => new Worker(new URL('./sheet.worker.ts', import.meta.url), { type: 'module', name: 'uniview-sheet' }),
  sheetEngineUrl,
);

/** Reads started before the viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, Promise<OpenedWorkbook>>();

function open(data: ArrayBuffer, kind: string, page: number): Promise<OpenedWorkbook> {
  const copy = data.slice(0); // the page keeps the file, for the download button
  // The size of the viewer is not known yet; the window is never smaller.
  const view = { width: window.innerWidth, height: window.innerHeight };
  return sheetEngine.call('open', [copy, kind, Math.max(1, page) - 1, view], { transfer: [copy] });
}

/**
 * Start reading a spreadsheet as soon as its bytes are there: the worker reads
 * while the page shows the viewer, which takes the result with {@link takeSheetRead}.
 */
export function startSheetRead(data: ArrayBuffer, kind: string, page: number): void {
  if (typeof Worker === 'undefined') return;
  const reading = open(data, kind, page);
  reading.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, reading);
}

/** Give up a read that no viewer takes. */
export function dropSheetRead(data: ArrayBuffer): void {
  const reading = started.get(data);
  started.delete(data);
  reading?.then(({ doc }) => closeSheet(doc)).catch(() => undefined);
}

/** The read that was started for these bytes, or a new one. */
export function takeSheetRead(data: ArrayBuffer, kind: string, page: number): Promise<OpenedWorkbook> {
  const reading = started.get(data) ?? open(data, kind, page);
  started.delete(data);
  return reading;
}

export function closeSheet(doc: number): void {
  // A worker that was replaced has forgotten the document anyway.
  sheetEngine.call('close', [doc]).catch(() => undefined);
}
