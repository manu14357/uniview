import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Plugin } from 'vite';

const CLIENT_URL = "new URL('./engine/cad_engine_bg.wasm', import.meta.url)";
const LOADER_DEFAULT = "new URL('cad_engine_bg.wasm', import.meta.url)";

/**
 * Ship the CAD engine as `cad_engine_bg.wasm` next to the library chunks.
 *
 * Library mode inlines every `new URL(..., import.meta.url)` asset as base64,
 * which would put the 7 MB engine into the main chunk and again into the
 * worker. The client's URL becomes an emitted file instead, and the
 * wasm-bindgen loader's own default is dropped: the worker always passes the
 * URL it was given.
 */
export function cadEngineAsset(root: string): Plugin {
  const wasm = resolve(root, 'src/renderers/cad/engine/cad_engine_bg.wasm');
  return {
    name: 'uniview:cad-engine-asset',
    enforce: 'pre',
    apply: 'build',
    transform(code, id) {
      const file = id.replace(/\\/g, '/');
      if (file.endsWith('/src/renderers/cad/cadClient.ts')) {
        if (!code.includes(CLIENT_URL)) this.error('cadClient.ts no longer builds the engine URL as expected');
        const ref = this.emitFile({ type: 'asset', fileName: 'cad_engine_bg.wasm', source: readFileSync(wasm) });
        return { code: code.replace(CLIENT_URL, `new URL(import.meta.ROLLUP_FILE_URL_${ref})`), map: null };
      }
      if (file.endsWith('/src/renderers/cad/engine/cad_engine.js') && code.includes(LOADER_DEFAULT)) {
        const fallback = "(() => { throw new Error('The CAD engine URL is required'); })()";
        return { code: code.replace(LOADER_DEFAULT, fallback), map: null };
      }
      return null;
    },
  };
}
