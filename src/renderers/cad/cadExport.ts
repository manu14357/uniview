import { FLAG_ADAPTIVE, FLAG_BACKGROUND, PATTERN_ROW, SEGMENT_STRIDE, VERTEX_STRIDE, type CadScene } from './protocol';
import type { CadView } from './CadView';
import { labelsImage, labelsToSvg } from './labels';
import { EXPORT_PALETTE } from './palette';
import type { CadExportFormat } from '../../core/types';

/** A run of connected segments that share their appearance. */
export interface Polyline {
  points: number[];
  color: string;
  weight: number;
  pattern: number;
  /** Pattern coordinate at the first point, and drawing units per pattern unit. */
  dashStart: number;
  stretch: number;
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
  const lines: Polyline[] = [];
  let current = null as Polyline | null;
  let key = '';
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
    const color = printColor(u8[byte + 24], u8[byte + 25], u8[byte + 26], u8[byte + 32]);
    const pattern = u16[(byte + 30) >> 1];
    const weight = u8[byte + 33];
    const bend = i16[(byte + 34) >> 1];
    const segmentKey = `${color}|${pattern}|${weight}`;
    const points = current ? current.points : null;
    if (points && segmentKey === key && points[points.length - 2] === x0 && points[points.length - 1] === y0) {
      pushSegment(points, x0, y0, x1, y1, bend);
      continue;
    }
    const length = Math.hypot(x1 - x0, y1 - y0);
    const dashSpan = f32[f + 5] - f32[f + 4];
    current = {
      points: [x0, y0],
      color,
      weight,
      pattern,
      dashStart: f32[f + 4],
      stretch: pattern && Math.abs(dashSpan) > 1e-12 ? length / dashSpan : 1,
    };
    pushSegment(current.points, x0, y0, x1, y1, bend);
    key = segmentKey;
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

const fmt = (value: number) => (Math.abs(value) < 1e-9 ? '0' : Number(value.toPrecision(7)).toString());

interface FillTriangle {
  points: number[];
  color: string;
}

function sceneFills(scene: CadScene, visible: (layerIndex: number) => boolean): FillTriangle[] {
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
    out.push({ points, color });
  }
  return out;
}

/** Vector SVG of the visible drawing, y flipped to SVG's downward axis. */
export function sceneToSvg(scene: CadScene, visible: (layerIndex: number) => boolean): string {
  const [minX, minY, maxX, maxY] = scene.paper ?? scene.bounds;
  const width = Math.max(maxX - minX, 1e-6);
  const height = Math.max(maxY - minY, 1e-6);
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${fmt(minX)} ${fmt(-maxY)} ${fmt(width)} ${fmt(height)}" width="${fmt(width)}" height="${fmt(height)}">`,
    `<rect x="${fmt(minX)}" y="${fmt(-maxY)}" width="${fmt(width)}" height="${fmt(height)}" fill="#ffffff"/>`,
    '<g transform="scale(1,-1)" fill="none" stroke-linecap="round" stroke-linejoin="round">',
  ];
  const byColor = new Map<string, string[]>();
  for (const tri of sceneFills(scene, visible)) {
    const p = tri.points;
    const d = `M${fmt(p[0])} ${fmt(p[1])}L${fmt(p[2])} ${fmt(p[3])}L${fmt(p[4])} ${fmt(p[5])}Z`;
    const list = byColor.get(tri.color) ?? [];
    list.push(d);
    byColor.set(tri.color, list);
  }
  for (const [color, paths] of byColor) parts.push(`<path fill="${color}" stroke="none" d="${paths.join('')}"/>`);
  for (const line of scenePolylines(scene, visible)) {
    const p = line.points;
    let d = `M${fmt(p[0])} ${fmt(p[1])}`;
    for (let i = 2; i < p.length; i += 2) d += `L${fmt(p[i])} ${fmt(p[i + 1])}`;
    const widthPx = line.weight > 0 ? Math.max(1, line.weight * 0.04) : 1;
    const dash = dashArray(scene, line);
    const dashAttr = dash
      ? ` stroke-dasharray="${dash.array.map(fmt).join(' ')}" stroke-dashoffset="${fmt(dash.offset)}"`
      : '';
    parts.push(
      `<path d="${d}" stroke="${line.color}" stroke-width="${fmt(widthPx)}" vector-effect="non-scaling-stroke"${dashAttr}/>`,
    );
  }
  const labels = labelsToSvg(scene.labels, visible);
  if (labels) parts.push(labels);
  parts.push('</g></svg>');
  return parts.join('\n');
}

const MAX_VECTOR_PDF_SEGMENTS = 400_000;

async function sceneToPdf(view: CadView, scene: CadScene, visible: (layerIndex: number) => boolean): Promise<Blob> {
  const { jsPDF } = await import('jspdf');
  const [minX, minY, maxX, maxY] = scene.paper ?? scene.bounds;
  const width = Math.max(maxX - minX, 1e-6);
  const height = Math.max(maxY - minY, 1e-6);
  // Fit the drawing on an A3 page (297 x 420 mm) in the matching orientation.
  const landscape = width >= height;
  const pageW = landscape ? 420 : 297;
  const pageH = landscape ? 297 : 420;
  const margin = 8;
  const scale = Math.min((pageW - 2 * margin) / width, (pageH - 2 * margin) / height);
  const offsetX = (pageW - width * scale) / 2;
  const offsetY = (pageH - height * scale) / 2;
  const pdf = new jsPDF({ orientation: landscape ? 'landscape' : 'portrait', unit: 'mm', format: 'a3' });
  const toPage = (x: number, y: number): [number, number] => [
    offsetX + (x - minX) * scale,
    offsetY + (maxY - y) * scale,
  ];

  if (scene.segmentCount > MAX_VECTOR_PDF_SEGMENTS) {
    // Very large drawings: embed a high-resolution image instead.
    const longEdge = 7000;
    const pxW = Math.round(landscape ? longEdge : (longEdge * width) / height);
    const pxH = Math.round(landscape ? (longEdge * height) / width : longEdge);
    const canvas = view.renderImage(pxW, pxH, EXPORT_PALETTE);
    pdf.addImage(canvas, 'PNG', offsetX, offsetY, width * scale, height * scale, undefined, 'FAST');
    return pdf.output('blob');
  }

  for (const tri of sceneFills(scene, visible)) {
    const [ax, ay] = toPage(tri.points[0], tri.points[1]);
    const [bx, by] = toPage(tri.points[2], tri.points[3]);
    const [cx, cy] = toPage(tri.points[4], tri.points[5]);
    pdf.setFillColor(tri.color);
    pdf.triangle(ax, ay, bx, by, cx, cy, 'F');
  }
  for (const line of scenePolylines(scene, visible)) {
    pdf.setDrawColor(line.color);
    pdf.setLineWidth(line.weight > 0 ? Math.max(0.1, line.weight * 0.01) : 0.1);
    const dash = dashArray(scene, line);
    pdf.setLineDashPattern(dash ? dash.array.map((v) => v * scale) : [], dash ? dash.offset * scale : 0);
    const [sx, sy] = toPage(line.points[0], line.points[1]);
    const deltas: [number, number][] = [];
    let px = sx;
    let py = sy;
    for (let i = 2; i < line.points.length; i += 2) {
      const [x, y] = toPage(line.points[i], line.points[i + 1]);
      deltas.push([x - px, y - py]);
      px = x;
      py = y;
    }
    pdf.lines(deltas, sx, sy, [1, 1], 'S', false);
  }
  // About 300 dpi; the canvas size limit caps it for huge sheets.
  const pxPerMm = Math.min(12, 8000 / Math.max(width * scale, height * scale));
  const labels = labelsImage(scene.labels, visible, [minX, minY, maxX, maxY], width * scale * pxPerMm, height * scale * pxPerMm);
  if (labels) pdf.addImage(labels, 'PNG', offsetX, offsetY, width * scale, height * scale, undefined, 'FAST');
  return pdf.output('blob');
}

function canvasBlob(canvas: HTMLCanvasElement): Promise<Blob> {
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('Could not encode the image.'))), 'image/png'),
  );
}

/** Export the active layout of a view. Hidden layers are left out. */
export async function exportDrawing(view: CadView, format: CadExportFormat): Promise<Blob> {
  const scene = view.getScene();
  if (!scene) throw new Error('Nothing to export.');
  const visible = (index: number) => view.isLayerIndexVisible(index);
  if (format === 'svg') {
    return new Blob([sceneToSvg(scene, visible)], { type: 'image/svg+xml' });
  }
  if (format === 'pdf') return sceneToPdf(view, scene, visible);
  const [minX, minY, maxX, maxY] = scene.paper ?? scene.bounds;
  const aspect = Math.max(maxX - minX, 1e-6) / Math.max(maxY - minY, 1e-6);
  const longEdge = 4096;
  const canvas = view.renderImage(
    Math.round(aspect >= 1 ? longEdge : longEdge * aspect),
    Math.round(aspect >= 1 ? longEdge / aspect : longEdge),
    EXPORT_PALETTE,
  );
  return canvasBlob(canvas);
}
