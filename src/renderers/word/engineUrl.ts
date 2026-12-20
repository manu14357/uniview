import { engineAt } from '../shared/engineBase';

/** Where the page finds the Word engine; `scripts/vite-engines.ts` ships the file. */
export const wordEngineUrl = () => engineAt('word', () => new URL('./engine/word_bg.wasm', import.meta.url));
