import { prepareSheetEngine } from './sheetClient';

/** What the viewer draws cells with by default, so that the browser has the fonts at hand. */
const USUAL_FONTS = ['Calibri', 'Arial', 'Aptos Narrow'];

let view: Promise<void> | null = null;

async function prepareView(): Promise<void> {
  await Promise.all([import('./SheetRenderer'), import('./GridView')]);
  const context = document.createElement('canvas').getContext('2d');
  for (const family of USUAL_FONTS) {
    if (!context) break;
    context.font = `14px ${family}`;
    context.measureText('0');
  }
}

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
  view ??= prepareView().catch((error: unknown) => {
    view = null;
    throw error;
  });
  await view;
}
