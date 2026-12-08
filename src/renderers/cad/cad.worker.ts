/// <reference lib="webworker" />
import init, { Drawing, type CompiledScene } from './engine/cad_engine.js';
import {
  PATTERN_MAX_ELEMENTS,
  PATTERN_ROW,
  SEGMENT_STRIDE,
  VERTEX_STRIDE,
  type CadDrawingInfo,
  type CadScene,
  type WorkerRequest,
  type WorkerResponse,
} from './protocol';

declare const self: DedicatedWorkerGlobalScope;

let ready: Promise<unknown> | null = null;
const drawings = new Map<number, Drawing>();
let nextDocId = 1;

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

function packSegments(scene: CompiledScene) {
  const positions = scene.line_positions();
  const colors = scene.line_colors();
  const flags = scene.line_flags();
  const weights = scene.line_weights();
  const layers = scene.line_layers();
  const dash = scene.line_dash();
  const patterns = scene.line_patterns();
  const indices = scene.line_indices();
  const count = indices.length / 2;
  const buffer = new ArrayBuffer(count * SEGMENT_STRIDE);
  const f32 = new Float32Array(buffer);
  const u8 = new Uint8Array(buffer);
  const u16 = new Uint16Array(buffer);
  for (let s = 0; s < count; s++) {
    const a = indices[2 * s];
    const b = indices[2 * s + 1];
    const byte = s * SEGMENT_STRIDE;
    const f = byte >> 2;
    f32[f] = positions[2 * a];
    f32[f + 1] = positions[2 * a + 1];
    f32[f + 2] = positions[2 * b];
    f32[f + 3] = positions[2 * b + 1];
    f32[f + 4] = dash[a];
    f32[f + 5] = dash[b];
    u8[byte + 24] = colors[4 * a];
    u8[byte + 25] = colors[4 * a + 1];
    u8[byte + 26] = colors[4 * a + 2];
    u8[byte + 27] = colors[4 * a + 3];
    u16[(byte + 28) >> 1] = layers[a];
    u16[(byte + 30) >> 1] = patterns[a];
    u8[byte + 32] = flags[a];
    u8[byte + 33] = weights[a];
  }
  return { buffer, count };
}

function packVertices(
  positions: Float32Array,
  colors: Uint8Array,
  layers: Uint16Array,
  flags: Uint8Array,
) {
  const count = positions.length / 2;
  const buffer = new ArrayBuffer(count * VERTEX_STRIDE);
  const f32 = new Float32Array(buffer);
  const u8 = new Uint8Array(buffer);
  const u16 = new Uint16Array(buffer);
  for (let i = 0; i < count; i++) {
    const byte = i * VERTEX_STRIDE;
    f32[byte >> 2] = positions[2 * i];
    f32[(byte >> 2) + 1] = positions[2 * i + 1];
    u8[byte + 8] = colors[4 * i];
    u8[byte + 9] = colors[4 * i + 1];
    u8[byte + 10] = colors[4 * i + 2];
    u8[byte + 11] = colors[4 * i + 3];
    u16[(byte + 12) >> 1] = layers[i];
    u8[byte + 14] = flags[i];
  }
  return { buffer, count };
}

function packPatterns(elements: Float32Array, offsets: Uint32Array) {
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

function compileScene(drawing: Drawing, layout: string): CadScene {
  const started = performance.now();
  const compiled = drawing.compile(layout);
  const compileMs = performance.now() - started;
  try {
    const origin = compiled.origin();
    const bounds = compiled.bounds();
    const paper = compiled.paper();
    const segments = packSegments(compiled);
    const points = packVertices(
      compiled.point_positions(),
      compiled.point_colors(),
      compiled.point_layers(),
      compiled.point_flags(),
    );
    const fills = packVertices(
      compiled.fill_positions(),
      compiled.fill_colors(),
      compiled.fill_layers(),
      compiled.fill_flags(),
    );
    const patterns = packPatterns(compiled.pattern_elements(), compiled.pattern_offsets());
    return {
      layout,
      origin: [origin[0], origin[1]],
      bounds: [bounds[0], bounds[1], bounds[2], bounds[3]],
      paper: paper.length === 4 ? [paper[0], paper[1], paper[2], paper[3]] : null,
      segments: segments.buffer,
      segmentCount: segments.count,
      points: points.buffer,
      pointCount: points.count,
      fills: fills.buffer,
      fillCount: fills.count,
      patterns: patterns.rows,
      patternCount: patterns.count,
      layerNames: JSON.parse(compiled.layer_names()) as string[],
      stats: JSON.parse(compiled.stats()),
      compileMs,
    };
  } finally {
    compiled.free();
  }
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === 'string' ? error : 'Unknown CAD engine error';
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const message = event.data;
  if (message.type === 'close') {
    drawings.get(message.docId)?.free();
    drawings.delete(message.docId);
    return;
  }
  try {
    if (message.type === 'open') {
      ready ??= init({ module_or_path: message.wasmUrl });
      await ready;
      const started = performance.now();
      const drawing = new Drawing(new Uint8Array(message.bytes), message.isDxf);
      const readMs = performance.now() - started;
      const docId = nextDocId++;
      drawings.set(docId, drawing);
      const info = JSON.parse(drawing.info()) as CadDrawingInfo;
      post({ type: 'opened', id: message.id, docId, info, readMs });
      return;
    }
    const drawing = drawings.get(message.docId);
    if (!drawing) throw new Error('The drawing is no longer open.');
    const scene = compileScene(drawing, message.layout);
    post({ type: 'scene', id: message.id, scene }, [
      scene.segments,
      scene.points,
      scene.fills,
      scene.patterns.buffer,
    ]);
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    post({ type: 'error', id: message.id, message: describe(error), fatal });
  }
};
