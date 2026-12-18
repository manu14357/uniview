/** What the engines hand to the viewer; written by `rust/src/pack.rs`. */

/** Bytes per vertex: position (3 f32), normal (4 i8), colour (4 u8). */
export const VERTEX_STRIDE = 20;
/** Numbers per placed mesh in `matrices`: a 3x4 matrix, row by row. */
export const MATRIX_SIZE = 12;
/** Numbers per placed mesh in `links`: mesh, node, colour. */
export const LINK_SIZE = 3;

/** First index, index count, first edge point, edge point count, half size. */
export type MeshRange = [number, number, number, number, number, number, number];

export interface ModelNode {
  name: string;
  /** Index of the parent, always smaller than the node's own. */
  parent?: number;
  /** The file says not to show this part. */
  hidden?: boolean;
  /** The part is in this file, which was not given. */
  missing?: string;
  /** Of a missing part: its 3x4 placement in the model, row by row. */
  placement?: number[];
  /** Of a missing part: the colour it has here, whatever its own; RGBA, red lowest. */
  color?: number;
}

export interface ModelInfo {
  version: string;
  yUp: boolean;
  /** Some colour is see-through. */
  transparent: boolean;
  /** Min x, y, z, max x, y, z in millimetres; the buffers are around its centre. */
  bounds: [number, number, number, number, number, number];
  /** Plain sentences about what could not be shown. */
  notes: string[];
  meshes: MeshRange[];
  nodes: ModelNode[];
}

/** A model as the viewer uploads it. */
export interface ModelScene {
  info: ModelInfo;
  vertices: Uint8Array<ArrayBuffer>;
  indices: Uint32Array<ArrayBuffer>;
  edges: Float32Array<ArrayBuffer>;
  matrices: Float32Array<ArrayBuffer>;
  links: Uint32Array<ArrayBuffer>;
}

/** How an engine begins the message that a file needs the format's exact reader. */
export const NEEDS_EXACT = 'NEEDS_EXACT:';

/** Compiled once by the page for all workers; `error` when that failed. */
export interface EngineMessage {
  type: 'engine';
  engine: string;
  module?: WebAssembly.Module;
  error?: string;
}

export interface WorkerRequest {
  type: 'open' | 'prepare';
  id: number;
  /** Its module comes with an {@link EngineMessage}. */
  engine: string;
  /** The engine to try when the first one asks for an exact reader. */
  exact?: { engine: string; wasmUrl: string };
  fileName: string;
  bytes?: ArrayBuffer;
}

export type WorkerResponse =
  | { type: 'model'; id: number; scene: ModelScene; readMs: number }
  | { type: 'ready'; id: number }
  | { type: 'error'; id: number; message: string; fatal: boolean };
