/** What the engines hand to the viewer; written by `rust/src/pack.rs`. */
import type { SimpleBlock } from './simplify';

/** Bytes per vertex: position (3 f32), normal (4 i8), colour (4 u8). */
export const VERTEX_STRIDE = 20;
/** Numbers per placed mesh in `matrices`: a 3x4 matrix, row by row. */
export const MATRIX_SIZE = 12;
/** Numbers per placed mesh in `links`: mesh, node, colour. */
export const LINK_SIZE = 3;

/** First index, index count, first edge point, edge point count, half size, block. */
export type MeshRange = [number, number, number, number, number, number, number, number];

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
  /** Of one share of a model: how many surfaces could not be drawn, and how many could. */
  surfaces?: [number, number];
  meshes: MeshRange[];
  nodes: ModelNode[];
  /**
   * Of a later part of a model that is still being read: it adds to the parts
   * before it, which have so many nodes. `meshes` and `nodes` are only the new
   * ones; all numbers count from the first part on, and `bounds`, `notes` and
   * `transparent` are those of everything so far. 0 after a draft: the nodes and
   * what they show come again, and the meshes stay.
   */
  after?: number;
  /** The nodes only stand in for others, which come when the whole file is read. */
  draft?: boolean;
  /** The nodes of earlier parts that are hidden or shown now, unlike before. */
  turned?: number[];
  /** Meshes of earlier parts that are drawn without edges from now on. */
  bare?: number[];
}

/** Geometry of one or more meshes. Indices count from the block's first vertex. */
export interface ModelBlock {
  vertices: Uint8Array<ArrayBuffer>;
  indices: Uint32Array<ArrayBuffer>;
  /** Edge lines: two points of three numbers each. */
  edges: Float32Array<ArrayBuffer>;
}

/** A model as the viewer uploads it. */
export interface ModelScene {
  info: ModelInfo;
  blocks: ModelBlock[];
  matrices: Float32Array<ArrayBuffer>;
  links: Uint32Array<ArrayBuffer>;
}

/** The meshes of each block, in their order. A mesh with nothing in it can name a block that is not there. */
export function meshesByBlock({ blocks, info }: Pick<ModelScene, 'blocks' | 'info'>): MeshRange[][] {
  const inBlocks = blocks.map((): MeshRange[] => []);
  for (const mesh of info.meshes) inBlocks[mesh[7]]?.push(mesh);
  return inBlocks;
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
  /**
   * `share` draws a share of a file that another worker gave away. `digest`
   * makes a piece of a large file compact for the worker that opens it.
   * `outline` finds what a small picture needs of a file. Both answer with a `digest`.
   */
  type: 'open' | 'share' | 'prepare' | 'digest' | 'outline';
  id: number;
  /** Its module comes with an {@link EngineMessage}. */
  engine: string;
  /** The engine to try when the first one asks for an exact reader. */
  exact?: { engine: string; wasmUrl: string };
  fileName: string;
  bytes?: ArrayBuffer | Blob;
  /** Of a piece to digest: whether the file begins with it. */
  isFirst?: boolean;
  /** So many bytes an outline may have. */
  most?: number;
  /** Open the file whose pieces come as {@link PieceMessage}s of this number. */
  pieces?: number;
  /** How many other workers can take a share of the work. */
  helpers?: number;
  /** Send what there is of the model while the rest is read. */
  looks?: boolean;
}

/** How an engine says that it needs the pieces of a file again, as they are. */
export const ONE_BY_ONE = 'ONE_BY_ONE:';

/** A piece of a large file that is to be opened. Nothing is answered. */
export interface PieceMessage {
  type: 'piece';
  /** Tells apart the files that are read at the same time. */
  pieces: number;
  /** Its place in the file. */
  number: number;
  /** What another worker made of it, or with `isRaw` the piece itself. */
  bytes: ArrayBuffer | Blob;
  isRaw?: boolean;
}

/** All pieces of the file were sent, or with `isDropped` the rest will not come. */
export interface LastPieceMessage {
  type: 'last';
  pieces: number;
  isDropped?: boolean;
}

/** Asks for simple versions of the meshes of a block; see `simplify.ts`. */
export interface SimplifyRequest {
  type: 'simplify';
  id: number;
  block: ModelBlock;
  meshes: MeshRange[];
}

export type WorkerResponse =
  /** A part of a model that is still being read. */
  | { type: 'look'; id: number; scene: ModelScene }
  /** The model, or what is new since the last look. `memory` is what the engine holds from now on, in bytes. */
  | { type: 'model'; id: number; scene: ModelScene; readMs: number; memory: number }
  /** Work for another worker; the rest follows as a `model`. */
  | { type: 'share'; id: number; share: ArrayBuffer }
  | { type: 'ready'; id: number }
  | { type: 'digest'; id: number; bytes: ArrayBuffer }
  | { type: 'simple'; id: number; simple: SimpleBlock }
  | { type: 'error'; id: number; message: string; fatal: boolean };
