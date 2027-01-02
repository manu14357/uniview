import type { PackedModel } from './step/engine/step';

interface OpenedFile {
  shareOut: (helpers: number, give: (share: Uint8Array) => void) => void;
  finish: () => PackedModel;
}

/** The JavaScript side of an engine, as wasm-bindgen writes it. */
export interface Engine {
  default: (input: { module_or_path: string | WebAssembly.Module }) => Promise<{ memory: WebAssembly.Memory }>;
  open: (bytes: Uint8Array) => PackedModel;
  /** The first half of `open`, after which others can help with the second. */
  begin?: (bytes: Uint8Array) => OpenedFile;
  openShare?: (bytes: Uint8Array) => PackedModel;
  /** Makes a piece of a file compact, so that a file larger than the memory of an engine can be read. */
  digest?: (piece: Uint8Array, isFirst: boolean) => Uint8Array;
  /** Collects such pieces, or with `addNext` the pieces as they are. */
  Pieces?: new () => {
    add: (number: number, digest: Uint8Array) => void;
    addNext: (piece: Uint8Array) => void;
    begin: () => OpenedFile;
    free: () => void;
  };
  /** Tells which parts of a large file a small picture needs, from the start of it. Nothing if they are more than `most` bytes. */
  outline?: (start: Uint8Array, most: number) => Uint8Array;
  /** What the exact engine is to read, where that is not the whole file but a part of it. */
  exactPart?: (bytes: Uint8Array) => Uint8Array;
  /** Sets who gets what there is of a model while `open` or `finish` still reads it, each time only what is new. */
  onLook: (callback?: ((part: PackedModel) => void) | null) => void;
  /** Reads a small built-in file, so that the browser compiles the engine. */
  warmUp?: () => void;
}

/** For the worker: one engine per format folder. */
export const ENGINES: Record<string, () => Promise<Engine>> = {
  step: () => import('./step/engine/step.js'),
  gltf: () => import('./gltf/engine/gltf.js'),
  mesh: () => import('./mesh/engine/mesh.js'),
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
