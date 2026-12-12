/** Messages between the CAD worker and the main thread. */

export interface CadLayerInfo {
  name: string;
  color: string;
  off: boolean;
  frozen: boolean;
}

export interface CadDrawingInfo {
  version: string;
  units: number;
  entityCount: number;
  /** "Model" first, then layout tabs in tab order. */
  layouts: string[];
  layers: CadLayerInfo[];
}

/** Bytes per segment instance in {@link CadScene.segments}. */
export const SEGMENT_STRIDE = 36;
/** Bytes per vertex in {@link CadScene.points} and {@link CadScene.fills}. */
export const VERTEX_STRIDE = 16;
/** Pattern texture row: [element count, period, ...elements]. */
export const PATTERN_ROW = 32;
export const PATTERN_MAX_ELEMENTS = PATTERN_ROW - 2;
/** Patterns side by side in one texture row, to stay under the texture height limit. */
export const PATTERNS_PER_ROW = 64;

export const FLAG_ADAPTIVE = 1;
export const FLAG_BACKGROUND = 2;

/**
 * A compiled layout ready for the GPU. Segment instance layout (36 bytes):
 *   0  f32 x0, f32 y0, f32 x1, f32 y1   positions relative to `origin`
 *   16 f32 dash0, f32 dash1             pattern coordinate at each end
 *   24 u8 r, g, b, a
 *   28 u16 layer, u16 pattern (0 = solid, n = pattern row n - 1)
 *   32 u8 flags, u8 weight (1/100 mm), 2 bytes padding
 * Point and fill vertex layout (16 bytes):
 *   0  f32 x, f32 y; 8 u8 r, g, b, a; 12 u16 layer; 14 u8 flags; 15 padding
 */
export interface CadScene {
  layout: string;
  origin: [number, number];
  /** [minX, minY, maxX, maxY] relative to origin. */
  bounds: [number, number, number, number];
  /** Paper rectangle for layout tabs, relative to origin. */
  paper: [number, number, number, number] | null;
  segments: ArrayBuffer;
  segmentCount: number;
  points: ArrayBuffer;
  pointCount: number;
  fills: ArrayBuffer;
  fillCount: number;
  /** PATTERN_ROW floats per pattern. */
  patterns: Float32Array;
  patternCount: number;
  layerNames: string[];
  stats: { strokes: number; fills: number; pictures: number; skipped: number; truncated: boolean };
  compileMs: number;
}

export type WorkerRequest =
  | { type: 'open'; id: number; bytes: ArrayBuffer; isDxf: boolean; wasmUrl: string }
  | { type: 'compile'; id: number; docId: number; layout: string }
  | { type: 'close'; docId: number };

export type WorkerResponse =
  | { type: 'opened'; id: number; docId: number; info: CadDrawingInfo; readMs: number }
  | { type: 'scene'; id: number; scene: CadScene }
  | { type: 'error'; id: number; message: string; fatal: boolean };
