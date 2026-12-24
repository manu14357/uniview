import type { FontUser } from './cadFonts';
import { labelCorners } from './labels';
import { PATTERN_MAX_ELEMENTS, PATTERN_ROW, SEGMENT_STRIDE, VERTEX_STRIDE, type CadLabel, type CadPicture, type CadScene } from './protocol';

/** A compiled layout as the engines hand it over; each buffer can be taken once. */
interface CompiledLayout {
  origin(): Float64Array;
  bounds(): Float32Array;
  paper(): Float32Array;
  segments(): Uint8Array;
  points(): Uint8Array;
  fills(): Uint8Array;
  pattern_elements(): Float32Array;
  pattern_offsets(): Uint32Array;
  layer_names(): string;
  labels(): string;
  stats(): string;
  /** Four numbers for each picture, and the file of one; only in some kinds of drawings. */
  picture_boxes?(): Float32Array;
  picture?(index: number): Uint8Array;
  /** Sentences about what is missing, as a JSON array; only in some kinds of drawings. */
  notes?(): string;
  free(): void;
}

/** An open drawing of any kind. */
export interface DrawingReader extends FontUser {
  info(): string;
  compile(layout: string): CompiledLayout;
  free(): void;
}

// The engine fills the segment, point and fill buffers in the layouts
// protocol.ts documents; the rest of a scene is put together here.

export function packPatterns(elements: Float32Array, offsets: Uint32Array) {
  const count = offsets.length / 2;
  const rows = new Float32Array(Math.max(count, 1) * PATTERN_ROW);
  for (let p = 0; p < count; p++) {
    const start = offsets[2 * p];
    const length = offsets[2 * p + 1];
    const row = p * PATTERN_ROW;
    let period = 0;
    for (let i = 0; i < length; i++) period += Math.abs(elements[start + i]);
    // Patterns too long for a texture row, or without length, draw solid.
    if (length === 0 || length > PATTERN_MAX_ELEMENTS || !(period > 0)) continue;
    rows[row] = length;
    rows[row + 1] = period;
    for (let i = 0; i < length; i++) rows[row + 2 + i] = elements[start + i];
  }
  return { rows, count };
}

type Bounds = CadScene['bounds'];

/**
 * The bounds of a scene with the whole of its labels: the engine counts only
 * the point each is anchored at, as it does not know how the browser writes it.
 */
function withLabels(bounds: Bounds, labels: readonly CadLabel[], onlyLabels: boolean): Bounds {
  // Around nothing but labels the engine's bounds reach to the zero point of the drawing.
  let [minX, minY, maxX, maxY] = onlyLabels ? [Infinity, Infinity, -Infinity, -Infinity] : bounds;
  for (const label of labels) {
    for (const [x, y] of labelCorners(label)) {
      if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
      minX = Math.min(minX, x);
      minY = Math.min(minY, y);
      maxX = Math.max(maxX, x);
      maxY = Math.max(maxY, y);
    }
  }
  return minX <= maxX ? [minX, minY, maxX, maxY] : bounds;
}

function pictures(compiled: CompiledLayout): CadPicture[] {
  const boxes = compiled.picture_boxes?.() ?? [];
  return Array.from({ length: boxes.length / 4 }, (_, i) => ({
    box: [boxes[4 * i], boxes[4 * i + 1], boxes[4 * i + 2], boxes[4 * i + 3]],
    data: compiled.picture!(i).buffer as ArrayBuffer,
    image: null,
  }));
}

/** Compile a layout and pack it into transferable buffers. */
export function compileScene(drawing: DrawingReader, layout: string): CadScene {
  const started = performance.now();
  const compiled = drawing.compile(layout);
  const compileMs = performance.now() - started;
  try {
    const origin = compiled.origin();
    const bounds = compiled.bounds();
    const paper = compiled.paper();
    const segments = compiled.segments();
    const points = compiled.points();
    const fills = compiled.fills();
    const labels = JSON.parse(compiled.labels()) as CadLabel[];
    const drawn = segments.byteLength + points.byteLength + fills.byteLength > 0;
    const patterns = packPatterns(compiled.pattern_elements(), compiled.pattern_offsets());
    return {
      layout,
      origin: [origin[0], origin[1]],
      bounds: withLabels([bounds[0], bounds[1], bounds[2], bounds[3]], labels, !drawn && paper.length !== 4),
      paper: paper.length === 4 ? [paper[0], paper[1], paper[2], paper[3]] : null,
      segments: segments.buffer as ArrayBuffer,
      segmentCount: segments.byteLength / SEGMENT_STRIDE,
      points: points.buffer as ArrayBuffer,
      pointCount: points.byteLength / VERTEX_STRIDE,
      fills: fills.buffer as ArrayBuffer,
      fillCount: fills.byteLength / VERTEX_STRIDE,
      patterns: patterns.rows,
      patternCount: patterns.count,
      labels,
      pictures: pictures(compiled),
      layerNames: JSON.parse(compiled.layer_names()) as string[],
      notes: JSON.parse(compiled.notes?.() ?? '[]') as string[],
      stats: JSON.parse(compiled.stats()),
      compileMs,
    };
  } finally {
    compiled.free();
  }
}

/**
 * Model space, or the first layout that shows something: the model space of
 * Inventor and Revit sheets only holds view references.
 */
export function compileFirst(drawing: DrawingReader, layouts: string[]): CadScene {
  let scene = compileScene(drawing, layouts[0]);
  for (const layout of layouts.slice(1)) {
    if (scene.segmentCount + scene.fillCount + scene.pointCount + scene.labels.length + scene.pictures.length > 0) break;
    scene = compileScene(drawing, layout);
  }
  return scene;
}
