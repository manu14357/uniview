import { engineAt } from '../shared/engineBase';

/** Where the page finds the presentation engine; `scripts/vite-engines.ts` ships the file. */
export const slidesEngineUrl = () =>
  engineAt('slides', () => new URL('./engine/slides_bg.wasm', import.meta.url));
