import { warmCanvas } from '../shared/warmCanvas';
import { prepareSheetEngine } from './sheetClient';

let view: Promise<unknown> | null = null;

/**
 * Get ready to show a spreadsheet: start the engine in its worker, let it warm
 * up on a small built-in workbook, and load the viewer. Call it when such a
 * file is likely to be opened next, for example once your page is idle.
 * UniView does the same by itself when it is given a spreadsheet, at the same
 * time as it loads the file.
 */
export async function preloadSheet(): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  prepareSheetEngine();
  view ??= Promise.all([import('./SheetRenderer'), import('./GridView')]).catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
  await warmCanvas();
}
