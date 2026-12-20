import type { CadLabel } from '../protocol';
import { labelFont } from '../labels';
import { simplifyLine } from './simplify';

/** The shape of a piece of text in thousandths of the font size, y up, from the baseline. */
export interface GlyphOutline {
  /** Distance to the next piece. */
  advance: number;
  /** Closed lines (x, y, x, y…). Holes turn the other way than outlines. */
  loops: number[][];
}

/** Gives the shape of a piece of the text of a label. */
export type GlyphReader = (text: string, label: CadLabel) => GlyphOutline;

/** Font size the shapes are read at: fine enough to look smooth at any zoom. */
const FONT_PX = 160;
/** Longest side of the canvas; a long run of joined letters is read smaller. */
const MAX_CANVAS = 8000;
/** How far, in pixels, a point may be from the line that replaces it. */
const TOLERANCE = 0.2;

/**
 * Outlines of the areas of `alpha` (one byte for each pixel) that are more
 * than half covered. Positions are those of pixel centres, between which the
 * edge is placed by how much each is covered.
 */
export function traceAlpha(alpha: Uint8Array, width: number, height: number): number[][] {
  const inside = (x: number, y: number) => x >= 0 && y >= 0 && x < width && y < height && alpha[y * width + x] > 127;
  const value = (x: number, y: number) => (x >= 0 && y >= 0 && x < width && y < height ? alpha[y * width + x] : 0);
  // The grid reaches one pixel further on each side, so that every line closes.
  const columns = width + 2;
  const across = (x: number, y: number) => ((y + 1) * columns + x + 1) * 2;
  const down = (x: number, y: number) => across(x, y) + 1;

  // Each edge of the grid that a line crosses, and the next one along the line.
  const next = new Map<number, number>();
  for (let y = -1; y < height; y++) {
    for (let x = -1; x < width; x++) {
      const corners = [inside(x, y), inside(x + 1, y), inside(x + 1, y + 1), inside(x, y + 1)];
      const edges = [across(x, y), down(x + 1, y), across(x, y + 1), down(x, y)];
      for (let enter = 0; enter < 4; enter++) {
        if (corners[enter] || !corners[(enter + 1) % 4]) continue;
        let leave = (enter + 1) % 4;
        while (!corners[leave] || corners[(leave + 1) % 4]) leave = (leave + 1) % 4;
        next.set(edges[enter], edges[leave]);
      }
    }
  }

  const point = (edge: number): [number, number] => {
    const cell = edge >> 1;
    const x = (cell % columns) - 1;
    const y = Math.floor(cell / columns) - 1;
    const first = value(x, y);
    const second = edge & 1 ? value(x, y + 1) : value(x + 1, y);
    const part = (127.5 - first) / (second - first);
    return edge & 1 ? [x, y + part] : [x + part, y];
  };

  const loops: number[][] = [];
  for (const start of next.keys()) {
    const loop: number[] = [];
    let edge: number | undefined = start;
    while (edge !== undefined) {
      const following = next.get(edge);
      if (following === undefined) break;
      next.delete(edge);
      loop.push(...point(edge));
      edge = following;
    }
    // Back to the start, which the closing of the path then does again.
    const closed = simplifyLine([...loop, loop[0], loop[1]], TOLERANCE).slice(0, -2);
    if (closed.length >= 6) loops.push(closed);
  }
  return loops;
}

/**
 * Read the shape of text out of the browser, which draws it with a font of the
 * computer but gives no access to the font itself.
 */
export function browserGlyphs(): GlyphReader {
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw new Error('This browser cannot draw the text of the drawing.');
  return (text, label) => {
    const font = (size: number) => labelFont(label, size);
    ctx.font = font(FONT_PX);
    const natural = ctx.measureText(text);
    const size = Math.min(FONT_PX, (FONT_PX * MAX_CANVAS) / Math.max(natural.width + 2 * FONT_PX, 1));
    ctx.font = font(size);
    const metrics = ctx.measureText(text);
    const left = Math.ceil(Math.max(metrics.actualBoundingBoxLeft, 0)) + 1;
    const top = Math.ceil(Math.max(metrics.actualBoundingBoxAscent, 0)) + 1;
    const width = left + Math.ceil(Math.max(metrics.actualBoundingBoxRight, 0)) + 1;
    const height = top + Math.ceil(Math.max(metrics.actualBoundingBoxDescent, 0)) + 1;
    const unit = 1000 / size;
    const advance = metrics.width * unit;
    if (width <= 2 || height <= 2) return { advance, loops: [] };
    // A new size also clears the canvas and its settings.
    canvas.width = width;
    canvas.height = height;
    ctx.font = font(size);
    ctx.fillText(text, left, top);
    const { data } = ctx.getImageData(0, 0, width, height);
    const alpha = new Uint8Array(width * height);
    for (let i = 0; i < alpha.length; i++) alpha[i] = data[i * 4 + 3];
    const loops = traceAlpha(alpha, width, height).map((loop) =>
      // Pixel centres are half a pixel in from the pixel's corner.
      loop.map((v, i) => (i % 2 ? top - v - 0.5 : v + 0.5 - left) * unit),
    );
    return { advance, loops };
  };
}
