import type { Drawing } from './engine/cad_engine.js';
import { PATTERN_MAX_ELEMENTS, PATTERN_ROW, SEGMENT_STRIDE, VERTEX_STRIDE, type CadLabel, type CadScene } from './protocol';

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

/** Compile a layout and pack it into transferable buffers. */
export function compileScene(drawing: Drawing, layout: string): CadScene {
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
    const patterns = packPatterns(compiled.pattern_elements(), compiled.pattern_offsets());
    return {
      layout,
      origin: [origin[0], origin[1]],
      bounds: [bounds[0], bounds[1], bounds[2], bounds[3]],
      paper: paper.length === 4 ? [paper[0], paper[1], paper[2], paper[3]] : null,
      segments: segments.buffer as ArrayBuffer,
      segmentCount: segments.byteLength / SEGMENT_STRIDE,
      points: points.buffer as ArrayBuffer,
      pointCount: points.byteLength / VERTEX_STRIDE,
      fills: fills.buffer as ArrayBuffer,
      fillCount: fills.byteLength / VERTEX_STRIDE,
      patterns: patterns.rows,
      patternCount: patterns.count,
      labels: JSON.parse(compiled.labels()) as CadLabel[],
      layerNames: JSON.parse(compiled.layer_names()) as string[],
      stats: JSON.parse(compiled.stats()),
      compileMs,
    };
  } finally {
    compiled.free();
  }
}
