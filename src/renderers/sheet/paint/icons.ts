/** The icons of conditional formats, drawn in a square from 0 to 16. */

const GREEN = '#4ea72e';
const YELLOW = '#f2b807';
const RED = '#e0433a';
const GREY = '#7f7f7f';
const BLACK = '#404040';
const BLUE = '#4472c4';
const PALE = '#c9ced6';
const WHITE = '#ffffff';

type Context = CanvasRenderingContext2D;

function shape(context: Context, points: number[][], color: string) {
  context.fillStyle = color;
  context.beginPath();
  points.forEach(([x, y], i) => (i ? context.lineTo(x, y) : context.moveTo(x, y)));
  context.closePath();
  context.fill();
}

function disc(context: Context, color: string, radius = 6.5) {
  context.fillStyle = color;
  context.beginPath();
  context.arc(8, 8, radius, 0, Math.PI * 2);
  context.fill();
}

/** `turn`: 0 down, 1 half down, 2 to the right, 3 half up, 4 up. */
function arrow(context: Context, turn: number, color: string) {
  context.save();
  context.translate(8, 8);
  context.rotate((-turn * Math.PI) / 4 + Math.PI / 2);
  shape(context, [[-7, -2.5], [0, -2.5], [0, -6.5], [7, 0], [0, 6.5], [0, 2.5], [-7, 2.5]], color);
  context.restore();
}

function strokes(context: Context, lines: number[][][], color: string, width = 2) {
  context.strokeStyle = color;
  context.lineWidth = width;
  context.lineCap = 'round';
  for (const line of lines) {
    context.beginPath();
    line.forEach(([x, y], i) => (i ? context.lineTo(x, y) : context.moveTo(x, y)));
    context.stroke();
  }
  context.lineCap = 'butt';
}

const TICK = [[[4.5, 8.5], [7, 11], [11.5, 5]]];
const CROSS = [[[5, 5], [11, 11]], [[11, 5], [5, 11]]];
const MARK = [[[8, 4], [8, 8.5]], [[8, 11.6], [8, 11.7]]];

function star(context: Context, filled: number) {
  const points = Array.from({ length: 10 }, (_, i) => {
    const radius = i % 2 ? 3 : 7;
    const angle = (i * Math.PI) / 5 - Math.PI / 2;
    return [8 + radius * Math.cos(angle), 8.5 + radius * Math.sin(angle)];
  });
  shape(context, points, PALE);
  if (!filled) return;
  context.save();
  context.beginPath();
  context.rect(0, 0, 16 * filled, 16);
  context.clip();
  shape(context, points, YELLOW);
  context.restore();
}

function bars(context: Context, count: number) {
  for (let i = 0; i < 4; i++) {
    context.fillStyle = i < count ? BLUE : PALE;
    context.fillRect(2 + i * 3.2, 11 - i * 3, 2.4, 3 + i * 3);
  }
}

function quarter(context: Context, filled: number) {
  disc(context, WHITE);
  context.strokeStyle = BLACK;
  context.lineWidth = 1;
  context.stroke();
  context.fillStyle = BLACK;
  context.beginPath();
  context.moveTo(8, 8);
  context.arc(8, 8, 6.5, -Math.PI / 2, -Math.PI / 2 + (filled * Math.PI) / 2);
  context.fill();
}

function boxes(context: Context, filled: number) {
  [[2, 9], [9, 9], [2, 2], [9, 2]].forEach(([x, y], i) => {
    context.fillStyle = i < filled ? BLUE : PALE;
    context.fillRect(x, y, 5.5, 5.5);
  });
}

/** How to draw each set; `step` counts from the lowest value. */
const SETS: Record<string, (context: Context, step: number) => void> = {
  '3Arrows': (c, s) => arrow(c, s * 2, [RED, YELLOW, GREEN][s]),
  '3ArrowsGray': (c, s) => arrow(c, s * 2, GREY),
  '4Arrows': (c, s) => arrow(c, [0, 1, 3, 4][s], [RED, YELLOW, YELLOW, GREEN][s]),
  '4ArrowsGray': (c, s) => arrow(c, [0, 1, 3, 4][s], GREY),
  '5Arrows': (c, s) => arrow(c, s, [RED, YELLOW, YELLOW, YELLOW, GREEN][s]),
  '5ArrowsGray': (c, s) => arrow(c, s, GREY),
  '3Flags': (c, s) => {
    strokes(c, [[[4, 2], [4, 14.5]]], BLACK, 1.4);
    shape(c, [[4.5, 2], [13, 5], [4.5, 8.5]], [RED, YELLOW, GREEN][s]);
  },
  '3TrafficLights1': (c, s) => disc(c, [RED, YELLOW, GREEN][s]),
  '3TrafficLights2': (c, s) => {
    shape(c, [[1, 1], [15, 1], [15, 15], [1, 15]], BLACK);
    disc(c, [RED, YELLOW, GREEN][s], 5.5);
  },
  '4TrafficLights': (c, s) => disc(c, [BLACK, RED, YELLOW, GREEN][s]),
  '4RedToBlack': (c, s) => disc(c, [BLACK, GREY, '#f4a6a0', RED][s]),
  '3Signs': (c, s) => {
    if (s === 0) shape(c, [[8, 1], [15, 8], [8, 15], [1, 8]], RED);
    else if (s === 1) shape(c, [[8, 1.5], [15, 14], [1, 14]], YELLOW);
    else disc(c, GREEN);
  },
  '3Symbols': (c, s) => {
    disc(c, [RED, YELLOW, GREEN][s], 7);
    strokes(c, [CROSS, MARK, TICK][s], WHITE);
  },
  '3Symbols2': (c, s) => strokes(c, [CROSS, MARK, TICK][s], [RED, YELLOW, GREEN][s], 2.6),
  '3Stars': (c, s) => star(c, s / 2),
  '3Triangles': (c, s) => {
    if (s === 0) shape(c, [[2, 5], [14, 5], [8, 12]], RED);
    else if (s === 1) shape(c, [[2, 6.5], [14, 6.5], [14, 9.5], [2, 9.5]], YELLOW);
    else shape(c, [[2, 11], [14, 11], [8, 4]], GREEN);
  },
  '4Rating': (c, s) => bars(c, s + 1),
  '5Rating': (c, s) => bars(c, s),
  '5Quarters': (c, s) => quarter(c, s),
  '5Boxes': (c, s) => boxes(c, s),
};

/** Paint an icon with its top left corner at `x`, `y`. False when the set is not known. */
export function paintIcon(context: Context, set: string, step: number, x: number, y: number, size: number): boolean {
  const paint = SETS[set];
  if (!paint) return false;
  context.save();
  context.translate(x, y);
  context.scale(size / 16, size / 16);
  paint(context, step);
  context.restore();
  return true;
}

/** A red corner on cells with a comment. */
export function paintNoteMark(context: Context, right: number, top: number, scale: number, isMirrored: boolean): void {
  const size = Math.round(6 * scale);
  const inwards = isMirrored ? size : -size;
  shape(context, [[right, top], [right + inwards, top], [right, top + size]], RED);
}

/** The button of a filter. */
export function paintFilter(context: Context, x: number, y: number, size: number, isActive: boolean): void {
  context.save();
  context.translate(x, y);
  context.scale(size / 16, size / 16);
  context.fillStyle = '#fbfbfb';
  context.fillRect(0, 0, 16, 16);
  context.strokeStyle = '#a6abb5';
  context.lineWidth = 1;
  context.strokeRect(0.5, 0.5, 15, 15);
  if (isActive) shape(context, [[3, 4], [13, 4], [9, 8.5], [9, 13], [7, 11.5], [7, 8.5]], BLUE);
  else shape(context, [[4.5, 6.5], [11.5, 6.5], [8, 10.5]], BLACK);
  context.restore();
}
