import { engineAt } from '../shared/engineBase';

export const tiffEngineUrl = () => engineAt('tiff', () => new URL('./engine/tiff_bg.wasm', import.meta.url));
