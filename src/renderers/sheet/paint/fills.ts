import type { CellLook, DataBar } from '../protocol';
import { mix } from './palette';

export type Box = [x: number, y: number, width: number, height: number];

/**
 * Patterns of 8 × 8 dots by their number in the file, a byte for each row:
 * medium, dark and light grey, then the dark and light lines and grids.
 */
const DOTS: Record<number, number[]> = {
  2: [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
  3: [0x77, 0xdd, 0x77, 0xdd, 0x77, 0xdd, 0x77, 0xdd],
  4: [0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22],
  5: [0xff, 0xff, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00],
  6: [0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc],
  7: [0x99, 0xcc, 0x66, 0x33, 0x99, 0xcc, 0x66, 0x33],
  8: [0x99, 0x33, 0x66, 0xcc, 0x99, 0x33, 0x66, 0xcc],
  9: [0x99, 0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66],
  10: [0xff, 0x99, 0xff, 0x66, 0xff, 0x99, 0xff, 0x66],
  11: [0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00],
  12: [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88],
  13: [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
  14: [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88],
  15: [0xff, 0x88, 0x88, 0x88, 0xff, 0x88, 0x88, 0x88],
  16: [0x88, 0x55, 0x22, 0x55, 0x88, 0x55, 0x22, 0x55],
  17: [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00],
  18: [0x80, 0x00, 0x08, 0x00, 0x80, 0x00, 0x08, 0x00],
};

const patterns = new Map<string, HTMLCanvasElement>();

function patternTile(kind: number, color: string, background: string, scale: number): HTMLCanvasElement {
  const dot = Math.max(1, Math.round(scale));
  const key = `${kind}${color}${background}${dot}`;
  let tile = patterns.get(key);
  if (!tile) {
    tile = document.createElement('canvas');
    tile.width = tile.height = 8 * dot;
    const context = tile.getContext('2d')!;
    context.fillStyle = background;
    context.fillRect(0, 0, 8 * dot, 8 * dot);
    context.fillStyle = color;
    DOTS[kind].forEach((bits, y) => {
      for (let x = 0; x < 8; x++) if (bits & (0x80 >> x)) context.fillRect(x * dot, y * dot, dot, dot);
    });
    if (patterns.size > 200) patterns.clear();
    patterns.set(key, tile);
  }
  return tile;
}

function gradient(context: CanvasRenderingContext2D, look: NonNullable<CellLook['gradient']>, [x, y, width, height]: Box) {
  const { path, degree, inner, stops } = look;
  if (path) {
    // From the edges to a point inside: near enough with rings around it.
    const [left, , top] = inner;
    const [cx, cy] = [x + width * left, y + height * top];
    const far = Math.hypot(Math.max(cx - x, x + width - cx), Math.max(cy - y, y + height - cy));
    const result = context.createRadialGradient(cx, cy, 0, cx, cy, Math.max(1, far));
    for (const [at, color] of stops) result.addColorStop(at, color);
    return result;
  }
  const angle = (degree * Math.PI) / 180;
  const [dx, dy] = [Math.cos(angle), Math.sin(angle)];
  const half = (Math.abs(dx) * width + Math.abs(dy) * height) / 2;
  const [cx, cy] = [x + width / 2, y + height / 2];
  const result = context.createLinearGradient(cx - dx * half, cy - dy * half, cx + dx * half, cy + dy * half);
  for (const [at, color] of stops) result.addColorStop(at, color);
  return result;
}

/** Whether a cell hides the surface behind it. */
export function isFilled(look: CellLook, conditional?: string): boolean {
  return !!(conditional ?? look.fill ?? look.pattern ?? look.gradient);
}

/** Paint the background of a cell. `conditional` is the colour of a colour scale. */
export function paintFill(context: CanvasRenderingContext2D, look: CellLook, conditional: string | undefined, box: Box, scale: number): void {
  if (conditional ?? look.fill) {
    context.fillStyle = (conditional ?? look.fill)!;
  } else if (look.pattern) {
    const [kind, color, background] = look.pattern;
    const tile = patternTile(kind, color ?? '#000000', background ?? '#ffffff', scale);
    context.fillStyle = context.createPattern(tile, 'repeat')!;
  } else if (look.gradient) {
    context.fillStyle = gradient(context, look.gradient, box);
  } else return;
  context.fillRect(...box);
}

/** Paint the bar of a conditional format; `isMirrored` for sheets from right to left. */
export function paintBar(context: CanvasRenderingContext2D, bar: DataBar, [x, y, width, height]: Box, scale: number, isMirrored: boolean): void {
  const gap = Math.max(1, Math.round(scale));
  const inner = width - 2 * gap - 1;
  const place = (part: number) => x + gap + Math.round(inner * (isMirrored ? 1 - part : part));
  const [a, b] = [place(bar.from), place(bar.to)];
  const [left, right] = [Math.min(a, b), Math.max(a, b)];
  const box: Box = [left, y + gap, right - left, height - 2 * gap - 1];
  if (box[2] > 0 && box[3] > 0) {
    if (bar.gradient) {
      const isLeftwards = bar.leftwards !== isMirrored;
      const colors = context.createLinearGradient(isLeftwards ? right : left, 0, isLeftwards ? left : right, 0);
      colors.addColorStop(0, bar.color);
      colors.addColorStop(1, mix(bar.color, '#ffffff', 0.85));
      context.fillStyle = colors;
    } else {
      context.fillStyle = bar.color;
    }
    context.fillRect(...box);
    if (bar.border) {
      context.strokeStyle = bar.border;
      context.lineWidth = 1;
      context.strokeRect(box[0] + 0.5, box[1] + 0.5, box[2] - 1, box[3] - 1);
    }
  }
  if (bar.axis !== undefined && bar.axis > 0 && bar.axis < 1) {
    context.strokeStyle = '#000000';
    context.lineWidth = 1;
    context.setLineDash([2, 2]);
    context.beginPath();
    context.moveTo(place(bar.axis) + 0.5, y);
    context.lineTo(place(bar.axis) + 0.5, y + height);
    context.stroke();
    context.setLineDash([]);
  }
}
