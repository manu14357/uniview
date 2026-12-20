import { engineAt } from '../shared/engineBase';

/** Where the page finds the spreadsheet engine. */
export const sheetEngineUrl = () => engineAt('sheet', () => new URL('./engine/sheet_bg.wasm', import.meta.url));
