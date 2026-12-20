import { cssFont, plainText } from '../../office/text/measure';
import type { CellLook, FontLook, TextRun } from '../protocol';
import { CENTERED, HASHES, MARKED, NUMBER, type Cell } from '../tiles';
import type { Box } from './fills';

/** Space between the text and each side of its cell, in pixels at 100 %. */
export const PADDING = 2.5;
/** Pixels of one step of indentation. */
const INDENT = 9;
/** What number formats put before a character whose width they leave free, or that fills the cell. */
const PAD = '\u0001';
const FILL = '\u0002';

const LEFT = 1;
const CENTER = 2;
const RIGHT = 3;
const REPEAT = 4;
const JUSTIFY = 5;
const DISTRIBUTED = 7;
const STACKED = 255;

interface FontMetrics {
  ascent: number;
  descent: number;
}

/** Measures and sets fonts; setting one is slow, so it is only done on a change. */
export class Pen {
  private font = '';
  private readonly metrics = new Map<string, FontMetrics>();

  constructor(readonly context: CanvasRenderingContext2D) {}

  /** The canvas forgets its font when it is resized. */
  reset(): void {
    this.font = '';
  }

  use(font: string): void {
    if (font === this.font) return;
    this.context.font = this.font = font;
    plainText(this.context);
  }

  width(text: string): number {
    return this.context.measureText(text).width;
  }

  /** Height of the font in use above and below the base line. */
  height(): FontMetrics {
    let metrics = this.metrics.get(this.font);
    if (!metrics) {
      const { fontBoundingBoxAscent: ascent, fontBoundingBoxDescent: descent } = this.context.measureText('x');
      metrics = { ascent, descent };
      if (this.metrics.size > 2000) this.metrics.clear();
      this.metrics.set(this.font, metrics);
    }
    return metrics;
  }
}

/** Text in one font on one line. */
interface Piece {
  text: string;
  font: string;
  size: number;
  look: FontLook;
  width: number;
  /** Pixels above the base line. */
  rise: number;
}

interface Line {
  pieces: Piece[];
  width: number;
  ascent: number;
  descent: number;
  /** The text goes on in the next line, so that it can be justified. */
  isBroken: boolean;
}

const PIXELS = 96 / 72;

/** Excel's letters have whole pixels, so its text can be this much narrower than the browser's. */
const NARROWEST = 0.9;

/**
 * Lines are broken and numbers are fitted as if the letters were as wide as in
 * Excel. A text that is a little too wide for its room because of that is set
 * narrower: otherwise its end, or the first digit of a number, would be cut off.
 */
export function squeezed(width: number, room: number): number {
  return width > room && room >= width * NARROWEST ? room / width : 1;
}

function fontOf(look: FontLook, scale: number): { font: string; size: number; rise: number } {
  const full = look.size * PIXELS * scale;
  const size = look.script ? (full * 2) / 3 : full;
  return { font: cssFont(look.font, !!look.bold, !!look.italic, size), size, rise: look.script ? (look.script > 0 ? full * 0.35 : -full * 0.15) : 0 };
}

function piecesOf(pen: Pen, text: string, from: number, look: FontLook, runs: TextRun[] | undefined, scale: number): Piece[] {
  const pieces: Piece[] = [];
  const add = (part: string, own: FontLook) => {
    if (!part) return;
    const { font, size, rise } = fontOf(own, scale);
    pen.use(font);
    pieces.push({ text: part, font, size, look: own, width: pen.width(part), rise });
  };
  if (!runs?.length) {
    add(text, look);
    return pieces;
  }
  const to = from + text.length;
  let at = from;
  let own: FontLook = look;
  for (const run of runs) {
    if (run.at >= to) break;
    if (run.at > at) {
      add(text.slice(at - from, run.at - from), own);
      at = run.at;
    }
    own = run.font ? (run as FontLook) : look;
  }
  add(text.slice(at - from), own);
  return pieces;
}

function linesOf(pen: Pen, cell: Cell, look: CellLook, scale: number): Line[] {
  const lines: Line[] = [];
  let from = 0;
  const texts = cell.text.split('\n');
  for (const text of texts) {
    const pieces = piecesOf(pen, text, from, look, cell.extra?.runs, scale);
    let [ascent, descent, width] = [0, 0, 0];
    if (!pieces.length) {
      pen.use(fontOf(look, scale).font);
      ({ ascent, descent } = pen.height());
    }
    for (const piece of pieces) {
      pen.use(piece.font);
      const own = pen.height();
      ascent = Math.max(ascent, own.ascent + piece.rise);
      descent = Math.max(descent, own.descent - piece.rise);
      width += piece.width;
    }
    from += text.length + 1;
    lines.push({ pieces, width, ascent, descent, isBroken: lines.length < texts.length - 1 });
  }
  return lines;
}

/** Underlines and strikes of a piece. */
function paintDecoration(context: CanvasRenderingContext2D, piece: Piece, x: number, y: number, width: number) {
  const thickness = Math.max(1, Math.round(piece.size / 15));
  const { underline, strike } = piece.look;
  if (strike) context.fillRect(x, Math.round(y - piece.size * 0.28), width, thickness);
  if (!underline) return;
  const top = Math.round(y + Math.max(1, piece.size * 0.1));
  context.fillRect(x, top, width, thickness);
  if (underline === 2 || underline === 4) context.fillRect(x, top + thickness * 2, width, thickness);
}

function paintLine(pen: Pen, line: Line, x: number, y: number, colorOf: (color: string | undefined) => string, spread = 0, narrow = 1) {
  const { context } = pen;
  for (const piece of line.pieces) {
    pen.use(piece.font);
    context.fillStyle = colorOf(piece.look.color);
    if (spread) context.wordSpacing = `${spread}px`;
    const width = spread ? piece.width + spread * (piece.text.split(' ').length - 1) : piece.width * narrow;
    if (narrow < 1) context.fillText(piece.text, x, y - piece.rise, width);
    else context.fillText(piece.text, x, y - piece.rise);
    paintDecoration(context, piece, x, y - piece.rise, width);
    x += width;
  }
  if (spread) context.wordSpacing = '0px';
}

/** How the text of a cell is aligned when the file does not say it. */
export function alignmentOf(look: CellLook, flags: number, isMirrored: boolean, text: string): number {
  if (look.h && look.h !== JUSTIFY) return look.h;
  if (look.h === JUSTIFY) return LEFT;
  if (flags & NUMBER) return isMirrored ? LEFT : RIGHT;
  if (flags & CENTERED) return CENTER;
  if (look.reading === 2 || (isMirrored && look.reading !== 1)) return RIGHT;
  return !look.reading && startsRightToLeft(text) ? RIGHT : LEFT;
}

/** Whether the first letter belongs to Hebrew or Arabic. */
export function startsRightToLeft(text: string): boolean {
  const letter = /\p{L}/u.exec(text)?.[0];
  return !!letter && /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/.test(letter);
}

export interface TextSpot {
  /** The cell, or the merged area. */
  box: Box;
  /** Where the text may be seen: more than the box when it runs over empty neighbours. */
  clip: Box;
  scale: number;
  /** The colour to use for one of the file, or for text without one. */
  colorOf: (color: string | undefined) => string;
  isMirrored: boolean;
}

/** Pixels that the text needs in its cell. */
export function neededWidth(cell: Cell, look: CellLook, scale: number): number {
  return (cell.width + 2 * PADDING + (look.indent ?? 0) * INDENT) * scale;
}

export function paintText(pen: Pen, cell: Cell, look: CellLook, spot: TextSpot): void {
  const { context } = pen;
  const { clip, box, scale } = spot;
  // `left` still means that x is the left end.
  const isRtl = look.reading === 2 || (!look.reading && startsRightToLeft(cell.text));
  if (isRtl) context.direction = 'rtl';
  // Clipping costs more than the text itself, and most texts fit.
  const fits =
    !look.rotation &&
    !!cell.width &&
    neededWidth(cell, look, scale) <= clip[2] &&
    look.size * PIXELS * 1.4 * scale <= clip[3] &&
    !cell.extra?.runs;
  if (!fits) {
    context.save();
    context.beginPath();
    context.rect(...clip);
    context.clip();
  }
  if (cell.flags & (MARKED | HASHES)) paintMarked(pen, cell, look, spot);
  else if (look.rotation === STACKED) paintStacked(pen, cell, look, spot);
  else if (look.rotation) paintRotated(pen, cell, look, spot);
  else paintLevel(pen, cell, look, { ...spot, box });
  if (!fits) {
    context.restore();
    pen.reset(); // restoring brought the font from before back
  }
  if (isRtl) context.direction = 'ltr';
}

function top(look: CellLook, box: Box, height: number, scale: number): number {
  const [, y, , full] = box;
  const gap = scale;
  if (look.v === 0 || look.v === 3 || look.v === 4) return y + gap;
  // What does not fit is cut off at the bottom.
  if (height > full) return y + (look.v === undefined && height < full * 1.5 ? full - height - gap : gap);
  return look.v === 1 ? y + (full - 1 - height) / 2 : y + full - 1 - gap - height;
}

function paintLevel(pen: Pen, cell: Cell, look: CellLook, { box, clip, scale, colorOf, isMirrored }: TextSpot) {
  const [x, , width] = box;
  const h = alignmentOf(look, cell.flags, isMirrored, cell.text);
  const pad = PADDING * scale;
  const indent = (look.indent ?? 0) * INDENT * scale;
  let size = scale;
  let lines = linesOf(pen, cell, look, size);
  const widest = Math.max(...lines.map((line) => line.width));
  if (look.shrink && !look.wrap && widest > width - 2 * pad) {
    size = Math.max(scale * 0.1, (scale * (width - 2 * pad)) / widest);
    lines = linesOf(pen, cell, look, size);
  }
  if (h === REPEAT && lines.length === 1 && lines[0].width > 0) {
    const count = Math.max(1, Math.floor((width - 2 * pad) / lines[0].width));
    lines = linesOf(pen, { ...cell, text: cell.text.repeat(Math.min(count, 1000)), extra: undefined }, look, size);
  }
  const leading = lines.length > 1 ? 1.5 * scale : 0;
  const height = lines.reduce((sum, line) => sum + line.ascent + line.descent + leading, 0);
  let y = top(look, box, height, scale);
  // A text that runs over its neighbours has all the room it needs.
  const room = clip[2] > width ? Infinity : width - indent - (cell.flags & NUMBER ? pad + scale : 2 * pad);
  for (const line of lines) {
    const narrow = squeezed(line.width, room);
    const long = line.width * narrow;
    let at = x + pad + (h === LEFT || h === JUSTIFY ? indent : 0);
    let spread = 0;
    if (h === RIGHT) at = x + width - 1 - pad - indent - long;
    else if (h === CENTER || h === 6 || h === DISTRIBUTED) at = x + (width - long) / 2;
    if ((look.h === JUSTIFY && line.isBroken) || (look.h === DISTRIBUTED && lines.length > 1)) {
      const gaps = line.pieces.reduce((n, piece) => n + piece.text.split(' ').length - 1, 0);
      const free = width - 2 * pad - line.width;
      if (gaps && free > 0) {
        spread = free / gaps;
        at = x + pad;
      }
    }
    if (look.underline === 3 || look.underline === 4) {
      // Accounting lines are as wide as the cell.
      const { font, size: own } = fontOf(look, size);
      const full = { text: '', font, size: own, look, width: 0, rise: 0 };
      pen.context.fillStyle = colorOf(look.color);
      paintDecoration(pen.context, full, x + pad, y + line.ascent, width - 2 * pad);
    }
    paintLine(pen, line, Math.round(at), Math.round(y + line.ascent), colorOf, spread, narrow);
    y += line.ascent + line.descent + leading;
  }
}

/** Numbers with room for a character, or with a character that fills the cell. */
function paintMarked(pen: Pen, cell: Cell, look: CellLook, { box, scale, colorOf, isMirrored }: TextSpot) {
  const { context } = pen;
  const [x, , width] = box;
  const { font, size } = fontOf(look, scale);
  pen.use(font);
  const { ascent, descent } = pen.height();
  const y = Math.round(top(look, box, ascent + descent, scale) + ascent);
  const pad = PADDING * scale;
  const inner = width - 1 - 2 * pad;
  context.fillStyle = colorOf(look.color);
  if (cell.flags & HASHES) {
    const count = Math.max(1, Math.floor((inner + pad) / pen.width('#')));
    const text = '#'.repeat(Math.min(count, 500));
    context.fillText(text, Math.round(x + width - 1 - pad - pen.width(text)), y);
    return;
  }
  // Text before and after a filling character goes to the two sides.
  const parts: { text: string; x: number }[][] = [[]];
  const widths = [0];
  let filler = '';
  let text = '';
  const flush = () => {
    if (!text) return;
    parts[parts.length - 1].push({ text, x: widths[widths.length - 1] });
    widths[widths.length - 1] += pen.width(text);
    text = '';
  };
  const characters = Array.from(cell.text);
  for (let i = 0; i < characters.length; i++) {
    const c = characters[i];
    if (c === PAD) {
      flush();
      widths[widths.length - 1] += pen.width(characters[++i] ?? '');
    } else if (c === FILL) {
      flush();
      filler = characters[++i] ?? '';
      parts.push([]);
      widths.push(0);
    } else text += c;
  }
  flush();
  const h = alignmentOf(look, cell.flags, isMirrored, '');
  const indent = (look.indent ?? 0) * INDENT * scale;
  const wanted = widths.reduce((sum, w) => sum + w, 0);
  const narrow = squeezed(wanted, inner + pad - indent);
  const total = wanted * narrow;
  let at = x + pad + (h === LEFT ? indent : 0);
  if (parts.length === 1) {
    if (h === RIGHT) at = x + width - 1 - pad - indent - total;
    else if (h === CENTER || h === 6) at = x + (width - total) / 2;
  }
  parts.forEach((list, i) => {
    if (i === 1) {
      const free = inner - total;
      if (filler.trim() && free > 0) {
        const count = Math.floor(free / Math.max(0.5, pen.width(filler)));
        context.fillText(filler.repeat(Math.min(count, 2000)), Math.round(at), y);
      }
      at += Math.max(0, free);
    }
    for (const part of list) {
      if (narrow < 1) context.fillText(part.text, Math.round(at + part.x * narrow), y, pen.width(part.text) * narrow);
      else context.fillText(part.text, Math.round(at + part.x), y);
    }
    at += widths[i] * narrow;
  });
  if (look.underline || look.strike) {
    const left = parts.length > 1 || look.underline! > 2 ? x + pad : at - total;
    paintDecoration(context, { text: '', font, size, look, width: 0, rise: 0 }, left, y, parts.length > 1 || look.underline! > 2 ? inner : total);
  }
}

function paintRotated(pen: Pen, cell: Cell, look: CellLook, { box, scale, colorOf, isMirrored }: TextSpot) {
  const { context } = pen;
  const [x, y, width, height] = box;
  const angle = ((look.rotation ?? 0) * Math.PI) / 180;
  const lines = linesOf(pen, cell, look, scale);
  const long = Math.max(...lines.map((line) => line.width));
  const high = lines.reduce((sum, line) => sum + line.ascent + line.descent, 0);
  const [sin, cos] = [Math.abs(Math.sin(angle)), Math.abs(Math.cos(angle))];
  const [across, down] = [long * cos + high * sin, long * sin + high * cos];
  const pad = PADDING * scale;
  let h = alignmentOf(look, cell.flags, isMirrored, cell.text);
  if (!look.h) h = cos < 0.01 ? CENTER : (look.rotation ?? 0) > 0 ? LEFT : RIGHT;
  const left = h === RIGHT ? x + width - pad - across : h === LEFT ? x + pad : x + (width - across) / 2;
  const isTop = look.v === 0;
  // A long text shows its beginning: that is below when it goes up.
  const middle = look.v === 1 && down < height;
  const upper = isTop ? y + scale : middle ? y + (height - down) / 2 : y + height - scale - down;
  context.translate(left + across / 2, upper + down / 2);
  context.rotate(-angle);
  let at = -high / 2;
  for (const line of lines) {
    const start = h === CENTER && lines.length > 1 ? -line.width / 2 : -long / 2;
    paintLine(pen, line, start, at + line.ascent, colorOf);
    at += line.ascent + line.descent;
  }
}

/** Letters below each other. */
function paintStacked(pen: Pen, cell: Cell, look: CellLook, { box, scale, colorOf }: TextSpot) {
  const { context } = pen;
  const [x, , width] = box;
  pen.use(fontOf(look, scale).font);
  const { ascent, descent } = pen.height();
  const letters = Array.from(cell.text).filter((c) => c !== '\n');
  let y = top(look, box, letters.length * (ascent + descent), scale) + ascent;
  context.fillStyle = colorOf(look.color);
  for (const letter of letters) {
    context.fillText(letter, x + (width - pen.width(letter)) / 2, y);
    y += ascent + descent;
  }
}
