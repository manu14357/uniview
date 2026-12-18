import type { PackedModel } from './step/engine/step';

/** The JavaScript side of an engine, as wasm-bindgen writes it. */
export interface Engine {
  default: (input: { module_or_path: string | WebAssembly.Module }) => Promise<{ memory: WebAssembly.Memory }>;
  open: (bytes: Uint8Array) => PackedModel;
  /** The first half of `open`, after which others can help with the second. */
  begin?: (bytes: Uint8Array) => { shareOut: (helpers: number) => Uint8Array[]; finish: () => PackedModel };
  openShare?: (bytes: Uint8Array) => PackedModel;
  /** Sets who gets what there is of a model while `open` or `finish` still reads it, each time only what is new. */
  onLook: (callback?: ((part: PackedModel) => void) | null) => void;
  /** Reads a small built-in file, so that the browser compiles the engine. */
  warmUp?: () => void;
}

/** For the worker: one engine per format folder. */
export const ENGINES: Record<string, () => Promise<Engine>> = {
  step: () => import('./step/engine/step.js'),
  gltf: () => import('./gltf/engine/gltf.js'),
  jt: () => import('./jt/engine/jt.js'),
  iges: () => import('./iges/engine/iges.js'),
  solidworks: () => import('./solidworks/engine/solidworks.js'),
  inventor: () => import('./inventor/engine/inventor.js'),
  nx: () => import('./nx/engine/nx.js'),
  creo: () => import('./creo/engine/creo.js'),
  catia: () => import('./catia/engine/catia.js'),
  fusion: () => import('./fusion/engine/fusion.js'),
  freecad: () => import('./freecad/engine/freecad.js'),
  rhino: () => import('./rhino/engine/rhino.js'),
  solidedge: () => import('./solidedge/engine/solidedge.js'),
  edrawings: () => import('./edrawings/engine/edrawings.js'),
  onshape: () => import('./onshape/engine/onshape.js'),
  usd: () => import('./usd/engine/usd.js'),
  parasolid: () => import('./parasolid/engine/parasolid.js'),
  acis: () => import('./acis/engine/acis.js'),
};
