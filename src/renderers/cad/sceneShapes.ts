import { FLAG_ADAPTIVE, FLAG_BACKGROUND, PATTERN_ROW, SEGMENT_STRIDE, VERTEX_STRIDE, type CadScene } from './protocol';

/** A run of connected segments that share their appearance. */
export interface Polyline {
  points: number[];
  color: string;
  /** 0 to 255, opaque. */
  alpha: number;
  weight: number;
  pattern: number;
  /** Pattern coordinate at the first point, and drawing units per pattern unit. */
  dashStart: number;
  stretch: number;
}

/** A picture is at most this many times longer than wide: that of a single line has no other height. */
const FLATTEST = 100;

/**
 * The part of the drawing plane to export: left, bottom, right and top. A
 * drawing of one point or one straight line gets some room around it.
 */
export function exportArea(scene: CadScene): [number, number, number, number] {
  const [minX, minY, maxX, maxY] = scene.paper ?? scene.bounds;
  if (![minX, minY, maxX, maxY].every(Number.isFinite)) return [0, 0, 1, 1];
  const longest = Math.max(maxX - minX, maxY - minY);
  // Less than this is lost in the rounding of coordinates of this size.
  const visible = Math.max(Math.abs(minX), Math.abs(minY), Math.abs(maxX), Math.abs(maxY)) * 1e-6;
  const least = longest > visible ? longest / FLATTEST : Math.max(visible, 1);
  const side = (from: number, to: number): [number, number] => {
    const room = Math.max(0, least - (to - from)) / 2;
    return [from - room, to + room];
  };
  const [left, right] = side(minX, maxX);
  const [bottom, top] = side(minY, maxY);
  return [left, bottom, right, top];
}

function hex(r: number, g: number, b: number): string {
  return `#${((1 << 24) | (r << 16) | (g << 8) | b).toString(16).slice(1)}`;
}

/** Colour on a white page: adaptive and near-white colours become black. */
function printColor(r: number, g: number, b: number, flags: number): string {
  if (flags & FLAG_ADAPTIVE) return '#000000';
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return luminance > 0.82 ? '#000000' : hex(r, g, b);
}

/** Append the end of a segment, after points on its arc if it is the chord of a curve. */
function pushSegment(points: number[], x0: number, y0: number, x1: number, y1: number, bend: number) {
  const turn = (bend / 32767) * 0.5;
  if (Math.abs(turn) > 0.02) {
    for (const t of [0.25, 0.5, 0.75]) {
      // Height of the arc over the chord, to its right for a turn to the left.
      const rise = -0.5 * turn * t * (1 - t);
      points.push(x0 + (x1 - x0) * t - (y1 - y0) * rise, y0 + (y1 - y0) * t + (x1 - x0) * rise);
    }
  }
  points.push(x1, y1);
}

/** Join consecutive segments back into polylines, skipping hidden layers. */
export function scenePolylines(scene: CadScene, visible: (layerIndex: number) => boolean): Polyline[] {
  const f32 = new Float32Array(scene.segments);
  const u8 = new Uint8Array(scene.segments);
  const u16 = new Uint16Array(scene.segments);
  const i16 = new Int16Array(scene.segments);
  const u32 = new Uint32Array(scene.segments);
  const lines: Polyline[] = [];
  let current = null as Polyline | null;
  let rgba = 0;
  let pattern = 0;
  let look = 0;
  for (let s = 0; s < scene.segmentCount; s++) {
    const byte = s * SEGMENT_STRIDE;
    const f = byte >> 2;
    const layer = u16[(byte + 28) >> 1];
    if (!visible(layer)) {
      current = null;
      continue;
    }
    const x0 = f32[f];
    const y0 = f32[f + 1];
    const x1 = f32[f + 2];
    const y1 = f32[f + 3];
    const bend = i16[(byte + 34) >> 1];
    // Damaged files have coordinates that are no numbers.
    if (!Number.isFinite(x0 + y0 + x1 + y1)) {
      current = null;
      continue;
    }
    const points = current ? current.points : null;
    if (
      points &&
      points[points.length - 2] === x0 &&
      points[points.length - 1] === y0 &&
      rgba === u32[f + 6] &&
      pattern === u16[(byte + 30) >> 1] &&
      // Flags and weight.
      look === u16[(byte + 32) >> 1]
    ) {
      pushSegment(points, x0, y0, x1, y1, bend);
      continue;
    }
    rgba = u32[f + 6];
    pattern = u16[(byte + 30) >> 1];
    look = u16[(byte + 32) >> 1];
    const length = Math.hypot(x1 - x0, y1 - y0);
    const dashSpan = f32[f + 5] - f32[f + 4];
    current = {
      points: [x0, y0],
      color: printColor(u8[byte + 24], u8[byte + 25], u8[byte + 26], u8[byte + 32]),
      alpha: u8[byte + 27],
      weight: u8[byte + 33],
      pattern,
      dashStart: f32[f + 4],
      stretch: pattern && Math.abs(dashSpan) > 1e-12 ? length / dashSpan : 1,
    };
    pushSegment(current.points, x0, y0, x1, y1, bend);
    lines.push(current);
  }
  return lines;
}

/** Dash lengths in drawing units for a polyline, or null when solid. */
export function dashArray(scene: CadScene, line: Polyline): { array: number[]; offset: number } | null {
  if (!line.pattern) return null;
  const row = (line.pattern - 1) * PATTERN_ROW;
  const count = scene.patterns[row];
  const period = scene.patterns[row + 1];
  if (!count || !(period > 0)) return null;
  const array: number[] = [];
  for (let i = 0; i < count; i++) {
    const element = scene.patterns[row + 2 + i];
    array.push(Math.max(Math.abs(element) * line.stretch, element === 0 ? period * line.stretch * 0.002 : 0));
  }
  // SVG and PDF dash arrays alternate on/off and must start with a dash.
  if (scene.patterns[row + 2] < 0) array.unshift(0);
  if (array.length % 2 === 1) array.push(0);
  return { array, offset: (line.dashStart * line.stretch) % (period * line.stretch) };
}

export interface FillTriangle {
  points: number[];
  color: string;
  /** 0 to 255, opaque. */
  alpha: number;
}

/** Filled areas as triangles, skipping hidden layers. */
export function sceneFills(scene: CadScene, visible: (layerIndex: number) => boolean): FillTriangle[] {
  const f32 = new Float32Array(scene.fills);
  const u8 = new Uint8Array(scene.fills);
  const u16 = new Uint16Array(scene.fills);
  const out: FillTriangle[] = [];
  for (let v = 0; v + 2 < scene.fillCount; v += 3) {
    const byte = v * VERTEX_STRIDE;
    if (!visible(u16[(byte + 12) >> 1])) continue;
    const flags = u8[byte + 14];
    const color = flags & FLAG_BACKGROUND ? '#ffffff' : printColor(u8[byte + 8], u8[byte + 9], u8[byte + 10], flags);
    const points: number[] = [];
    for (let k = 0; k < 3; k++) {
      const f = ((v + k) * VERTEX_STRIDE) >> 2;
      points.push(f32[f], f32[f + 1]);
    }
    if (points.every(Number.isFinite)) out.push({ points, color, alpha: u8[byte + 11] });
  }
  return out;
}

export interface ScenePoint {
  x: number;
  y: number;
  color: string;
  /** 0 to 255, opaque. */
  alpha: number;
}

/** Point objects, skipping hidden layers. */
export function scenePoints(scene: CadScene, visible: (layerIndex: number) => boolean): ScenePoint[] {
  const f32 = new Float32Array(scene.points);
  const u8 = new Uint8Array(scene.points);
  const u16 = new Uint16Array(scene.points);
  const out: ScenePoint[] = [];
  for (let p = 0; p < scene.pointCount; p++) {
    const byte = p * VERTEX_STRIDE;
    if (!visible(u16[(byte + 12) >> 1])) continue;
    const color = printColor(u8[byte + 8], u8[byte + 9], u8[byte + 10], u8[byte + 14]);
    const [x, y] = [f32[byte >> 2], f32[(byte >> 2) + 1]];
    if (Number.isFinite(x + y)) out.push({ x, y, color, alpha: u8[byte + 11] });
  }
  return out;
}
