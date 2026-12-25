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

/** The kinds of drawings, each with a reader of its own. */
export type CadKind = 'dwg' | 'dxf' | 'slddrw' | 'idw';

/**
 * Text drawn by the browser with a system font: what the stroke font for DWG
 * files lacks (Japanese, Chinese, Korean, full-width Latin; see
 * `cad-engine/src/labels.rs`), and the text of SolidWorks and
 * Inventor drawings. Positions
 * are relative to the scene origin.
 */
export interface CadLabel {
  t: string;
  /** Anchor point. */
  x: number;
  y: number;
  /** Unit vectors of the text's x and y axes. */
  ax: [number, number];
  ay: [number, number];
  /** Text height and width factor. */
  h: number;
  w: number;
  /** Horizontal alignment: 0 left, 1 center, 2 right, 3 aligned, 4 middle, 5 fit. */
  ha: number;
  /** Vertical alignment: 0 baseline, 1 bottom, 2 middle, 3 top. */
  va: number;
  /** Oblique angle in radians. */
  ob: number;
  bk: boolean;
  ud: boolean;
  c: [number, number, number];
  /** Colour follows the background (ACI 7). */
  a7: boolean;
  op: number;
  /** Layer index. */
  l: number;
  /** Aligned and fit text: start point and length of the span it fills. */
  fx?: number;
  fy?: number;
  fl?: number;
  /** Name of the font and its size, when the drawing says them. */
  f?: string;
  em?: number;
  /** In bold letters. */
  b?: boolean;
}

/** A picture on a sheet, such as a logo. */
export interface CadPicture {
  /** [minX, minY, maxX, maxY] relative to the scene origin. */
  box: [number, number, number, number];
  /** The picture file; empty once the worker has decoded it. */
  data: ArrayBuffer;
  image: ImageBitmap | null;
}

/**
 * A compiled layout ready for the GPU. Segment instance layout (36 bytes):
 *   0  f32 x0, f32 y0, f32 x1, f32 y1   positions relative to `origin`
 *   16 f32 dash0, f32 dash1             pattern coordinate at each end
 *   24 u8 r, g, b, a
 *   28 u16 layer, u16 pattern (0 = solid, n = pattern row n - 1)
 *   32 u8 flags, u8 weight (1/100 mm)
 *   34 i16 turn of the curve this is a chord of, 32767 = 0.5 rad to the left, 0 = straight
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
  labels: CadLabel[];
  pictures: CadPicture[];
  layerNames: string[];
  /** What is missing of the layout, in sentences to show. */
  notes: string[];
  stats: { strokes: number; fills: number; skipped: number; truncated: boolean };
  compileMs: number;
}

/** A font file, or where the worker loads it from. */
export type CadFontFile = string | Blob;

export type WorkerRequest =
  /** Load an engine, and run the one for DWG on a built-in drawing while there is nothing else to do. */
  | { type: 'prepare'; kind: CadKind; wasmUrl: string }
  /**
   * Read a file. Answered with `opened`, then without another request with the
   * first layout that shows something, as a `scene` under `sceneId`. A file
   * given as a `Blob` is loaded by the worker. `fonts` has the app's shape
   * fonts by their plain names.
   */
  | {
      type: 'open';
      id: number;
      sceneId: number;
      bytes: ArrayBuffer | Blob;
      kind: CadKind;
      wasmUrl: string;
      fonts?: Record<string, CadFontFile>;
    }
  | { type: 'compile'; id: number; docId: number; layout: string }
  | { type: 'close'; docId: number };

export type WorkerResponse =
  | { type: 'opened'; id: number; docId: number; info: CadDrawingInfo; readMs: number }
  | { type: 'scene'; id: number; scene: CadScene }
  | { type: 'error'; id: number; message: string; fatal: boolean };
