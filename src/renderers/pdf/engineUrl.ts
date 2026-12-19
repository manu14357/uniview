import { engineAt } from '../shared/engineBase';

/** Where the page finds the PDF engine; `scripts/vite-engines.ts` ships the file. */
export const pdfEngineUrl = () => engineAt('pdf', () => new URL('./engine/pdf_bg.wasm', import.meta.url));
