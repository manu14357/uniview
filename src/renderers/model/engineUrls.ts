/** Where the page finds each engine; `scripts/vite-engines.ts` ships the files. */
const ENGINE_URLS: Record<string, () => URL> = {
  step: () => new URL('./step/engine/step_bg.wasm', import.meta.url),
  gltf: () => new URL('./gltf/engine/gltf_bg.wasm', import.meta.url),
  jt: () => new URL('./jt/engine/jt_bg.wasm', import.meta.url),
  iges: () => new URL('./iges/engine/iges_bg.wasm', import.meta.url),
  solidworks: () => new URL('./solidworks/engine/solidworks_bg.wasm', import.meta.url),
  solidworks_exact: () => new URL('./solidworks/engine/solidworks_exact_bg.wasm', import.meta.url),
  inventor: () => new URL('./inventor/engine/inventor_bg.wasm', import.meta.url),
  nx: () => new URL('./nx/engine/nx_bg.wasm', import.meta.url),
  creo: () => new URL('./creo/engine/creo_bg.wasm', import.meta.url),
  catia: () => new URL('./catia/engine/catia_bg.wasm', import.meta.url),
  fusion: () => new URL('./fusion/engine/fusion_bg.wasm', import.meta.url),
  freecad: () => new URL('./freecad/engine/freecad_bg.wasm', import.meta.url),
  rhino: () => new URL('./rhino/engine/rhino_bg.wasm', import.meta.url),
  rhino_exact: () => new URL('./rhino/engine/rhino_exact_bg.wasm', import.meta.url),
  solidedge: () => new URL('./solidedge/engine/solidedge_bg.wasm', import.meta.url),
  edrawings: () => new URL('./edrawings/engine/edrawings_bg.wasm', import.meta.url),
  onshape: () => new URL('./onshape/engine/onshape_bg.wasm', import.meta.url),
  usd: () => new URL('./usd/engine/usd_bg.wasm', import.meta.url),
  parasolid: () => new URL('./parasolid/engine/parasolid_bg.wasm', import.meta.url),
  acis: () => new URL('./acis/engine/acis_bg.wasm', import.meta.url),
};

let baseOverride: string | null = null;

/**
 * Serve the 3D engines (`step_bg.wasm` and so on) from your own folder instead
 * of the copies bundled with the package, for example from a CDN.
 */
export function setModelEngineBase(url: string | null): void {
  baseOverride = url && (url.endsWith('/') ? url : `${url}/`);
}

export function engineUrl(engine: string): string {
  if (baseOverride) return new URL(`${engine}_bg.wasm`, new URL(baseOverride, location.href)).href;
  return ENGINE_URLS[engine]().href;
}
