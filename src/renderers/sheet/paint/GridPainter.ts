import type { Ink } from '../../office/painter';
import type { Axes } from '../axis';
import { cellKey, contains, type Merges } from '../merges';
import { columnName, MAX_COLS, MAX_ROWS, type CellLook, type CellNote, type CellRange, type SheetHead } from '../protocol';
import type { Selection } from '../selection';
import { NUMBER, type Cell, type TileStore } from '../tiles';
import { Borders, diagonal } from './borders';
import { paintDrawings, type DrawingSource } from './drawings';
import { isFilled, paintBar, paintFill, type Box } from './fills';
import { paintFilter, paintIcon, paintNoteMark } from './icons';
import { onDark, type Palette } from './palette';
import { paintSparkline } from './sparkline';
import { alignmentOf, neededWidth, paintText, PADDING, Pen } from './text';

/** Everything that decides what the grid looks like. Sizes and places are in screen pixels. */
export interface Scene {
  width: number;
  height: number;
  /** Screen pixels for a pixel of the file at 100 %. */
  scale: number;
  /** Space for the names of rows and columns; 0 when they are not shown. */
  heads: { width: number; height: number };
  /** How far the part that is not frozen is scrolled. */
  scroll: { x: number; y: number };
  /** Rows and columns that stay in place. */
  frozen: { rows: number; cols: number };
  axes: Axes;
  head: SheetHead;
  merges: Merges;
  tiles: TileStore;
  looks: CellLook[];
  palette: Palette;
  selection: Selection | null;
  drawings: DrawingSource;
}

/** One of up to four parts of the grid: the frozen ones and the one that scrolls. */
interface Pane {
  area: CellRange;
  /** Where it is, before mirroring. */
  box: Box;
  /** What to add to a place on an axis. */
  dx: number;
  dy: number;
}

interface Placed {
  cell: Cell;
  look: CellLook;
  box: Box;
  clip: Box;
}

const PLAIN: CellLook = { font: 'sans-serif', size: 11 };

/** The parts of the grid that are in view, the one that scrolls first. */
export function panesOf({ axes, scroll, frozen, width, height, heads }: Scene): Pane[] {
  const { rows, cols } = axes;
  const part = (axis: typeof rows, count: number, from: number, room: number, offset: number) => {
    const fixed = count ? axis.start(count) : 0;
    const spans = [];
    if (room > fixed && count < axis.count) {
      const first = axis.at(fixed + from);
      spans.push({ first: Math.max(count, first), last: axis.at(from + room - 1), start: offset + fixed, size: room - fixed, shift: offset - from });
    }
    if (count && fixed > 0) {
      spans.push({ first: 0, last: Math.min(count - 1, axis.at(Math.min(fixed, room) - 1)), start: offset, size: Math.min(fixed, room), shift: offset });
    }
    return spans;
  };
  const panes: Pane[] = [];
  for (const r of part(rows, frozen.rows, scroll.y, height - heads.height, heads.height)) {
    for (const c of part(cols, frozen.cols, scroll.x, width - heads.width, heads.width)) {
      panes.push({
        area: { r0: r.first, c0: c.first, r1: r.last, c1: c.last },
        box: [c.start, r.start, c.size, r.size],
        dx: c.shift,
        dy: r.shift,
      });
    }
  }
  return panes;
}

/** Draws the grid on a canvas. */
export class GridPainter {
  private readonly pen: Pen;
  private readonly borders = new Borders();
  private scene!: Scene;

  constructor(private readonly context: CanvasRenderingContext2D) {
    this.pen = new Pen(context);
  }

  /** The canvas was resized, which resets it. */
  reset(): void {
    this.pen.reset();
  }

  paint(scene: Scene): void {
    this.scene = scene;
    const { context } = this;
    const { palette, width, height } = scene;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.fillStyle = palette.surface;
    context.fillRect(0, 0, width, height);
    const panes = panesOf(scene);
    for (const pane of panes) this.paintPane(pane);
    this.paintHeads(panes);
    this.paintFrozenEdges();
  }

  /** Sheets from right to left are the mirror image of others, but their texts are not. */
  private mirrored([x, y, width, height]: Box): Box {
    return this.scene.head.rightToLeft ? [this.scene.width - x - width, y, width, height] : [x, y, width, height];
  }

  private boxOf(pane: Pane, { r0, c0, r1, c1 }: CellRange): Box {
    const { rows, cols } = this.scene.axes;
    const [x, y] = [cols.start(c0), rows.start(r0)];
    return this.mirrored([x + pane.dx, y + pane.dy, cols.start(c1 + 1) - x, rows.start(r1 + 1) - y]);
  }

  private clipTo(box: Box): void {
    const { context } = this;
    context.save();
    context.beginPath();
    context.rect(...box);
    context.clip();
    this.pen.reset();
  }

  private unclip(): void {
    this.context.restore();
    this.pen.reset();
  }

  private paintPane(pane: Pane): void {
    const { scene, context } = this;
    const { area } = pane;
    this.clipTo(this.mirrored(pane.box));
    if (scene.head.gridlines) this.paintGridlines(pane);
    const merges = scene.merges.within(area);
    const placed = this.place(pane, merges);
    for (const { cell, look, box } of placed) {
      const [x, y, width, height] = box;
      // The lines to the left and above belong to the neighbours but go as well.
      paintFill(context, look, cell.extra?.fill, [x - 1, y - 1, width + 1, height + 1], scene.scale);
    }
    this.hideLines(placed, pane, merges);
    this.paintBorders(placed, pane, merges);
    for (const item of placed) this.paintContent(item);
    this.paintMarks(pane, merges);
    const ink = scene.palette.dark ? this.inkOver(pane, merges) : undefined;
    paintDrawings(context, scene.drawings, scene.axes, scene.scale, pane.dx, pane.dy, (box) => this.mirrored(box), ink);
    this.paintSelection(pane);
    this.unclip();
  }

  /** Dark text and lines of a drawing without a background are made lighter, but not over a cell that has one. */
  private inkOver({ dx, dy }: Pane, merges: Map<number, CellRange>): Ink {
    const { axes, tiles, looks, palette, head, width } = this.scene;
    return (color, x, y) => {
      const row = axes.rows.at(y - dy);
      const col = axes.cols.at((head.rightToLeft ? width - x : x) - dx);
      const merge = merges.get(cellKey(row, col));
      const [r, c] = merge ? [merge.r0, merge.c0] : [row, col];
      const cell = tiles.at(r, c)?.rows.get(r)?.find((one) => one.col === c);
      if (cell && isFilled(looks[cell.look] ?? PLAIN, cell.extra?.fill)) return color;
      return onDark(color.slice(0, 7), palette.surface) + color.slice(7);
    };
  }

  private paintGridlines({ area, dx, dy, box }: Pane): void {
    const { context } = this;
    const { axes, palette } = this.scene;
    context.fillStyle = palette.line;
    const line = (b: Box) => context.fillRect(...this.mirrored(b));
    for (let r = area.r0; r <= area.r1; r++) {
      if (axes.rows.size(r)) line([box[0], axes.rows.start(r + 1) + dy - 1, box[2], 1]);
    }
    for (let c = area.c0; c <= area.c1; c++) {
      if (axes.cols.size(c)) line([axes.cols.start(c + 1) + dx - 1, box[1], 1, box[3]]);
    }
  }

  /** The cells to draw, with the room that each has. */
  private place(pane: Pane, merges: Map<number, CellRange>): Placed[] {
    const { tiles, looks, axes } = this.scene;
    const { area } = pane;
    const placed: Placed[] = [];
    const done = new Set<CellRange>();
    for (let r = area.r0; r <= area.r1; r++) {
      if (!axes.rows.size(r)) continue;
      const cells = tiles.row(r, area.c0, area.c1);
      for (let i = 0; i < cells.length; i++) {
        const cell = cells[i];
        const merge = merges.get(cellKey(r, cell.col));
        const look = looks[cell.look] ?? PLAIN;
        if (merge && (merge.r0 !== r || merge.c0 !== cell.col)) continue;
        if (!merge && (!axes.cols.size(cell.col) || (!cell.text && (cell.col < area.c0 || cell.col > area.c1)))) continue;
        if (merge) done.add(merge);
        const box = this.boxOf(pane, merge ?? { r0: r, c0: cell.col, r1: r, c1: cell.col });
        placed.push({ cell, look, box, clip: merge ? box : this.roomFor(pane, cells, i, look, box, merges) });
      }
    }
    // Areas that begin outside of the view, in rows that were skipped above.
    for (const merge of new Set(merges.values())) {
      if (done.has(merge)) continue;
      const { r0, c0 } = merge;
      const anchor =
        tiles.at(Math.max(r0, area.r0), Math.max(c0, area.c0))?.rows.get(r0)?.find((cell) => cell.col === c0) ??
        tiles.at(r0, c0)?.rows.get(r0)?.find((cell) => cell.col === c0);
      if (!anchor) continue;
      const box = this.boxOf(pane, merge);
      placed.push({ cell: anchor, look: looks[anchor.look] ?? PLAIN, box, clip: box });
    }
    return placed;
  }

  /** A text that is wider than its cell runs on over the empty cells beside it. */
  private roomFor(pane: Pane, cells: Cell[], i: number, look: CellLook, box: Box, merges: Map<number, CellRange>): Box {
    const cell = cells[i];
    const { scale, axes, head, looks } = this.scene;
    const isCenterAcross = look.h === 6;
    if (!cell.text || cell.flags & NUMBER || look.wrap || look.shrink || look.rotation || cell.flags & 2) return box;
    if (look.h === 4 || look.h === 5 || look.h === 7) return box;
    const missing = neededWidth(cell, look, scale) - box[2];
    if (missing <= 0 && !isCenterAcross) return box;
    const h = alignmentOf(look, cell.flags, head.rightToLeft, cell.text);
    const isEmpty = (col: number, at: number) => {
      if (merges.has(cellKey(cell.row, col))) return false;
      const other = cells[at];
      if (!other || other.col !== col) return true;
      return !other.text && (!isCenterAcross || looks[other.look]?.h === 6);
    };
    // Columns that the text takes on either side, in the order of the file.
    const reach = (step: 1 | -1, wanted: number) => {
      let [col, at, width] = [cell.col + step, i + step, 0];
      while (width < wanted && col >= 0 && col < MAX_COLS && isEmpty(col, at)) {
        if (isCenterAcross && cells[at]?.col !== col) break;
        width += axes.cols.size(col);
        if (cells[at]?.col === col) at += step;
        col += step;
        if ((step > 0 && col > pane.area.c1 + 1) || (step < 0 && col < pane.area.c0 - 1)) break;
      }
      return width;
    };
    const isStart = (h === 1) !== head.rightToLeft;
    const [x, y, width, height] = box;
    if (isCenterAcross) {
      const right = reach(1, Infinity);
      return head.rightToLeft ? [x - right, y, width + right, height] : [x, y, width + right, height];
    }
    const after = h === 2 || isStart ? reach(1, h === 2 ? missing / 2 : missing) : 0;
    const before = h === 2 || !isStart ? reach(-1, h === 2 ? missing / 2 : missing) : 0;
    return head.rightToLeft ? [x - after, y, width + before + after, height] : [x - before, y, width + before + after, height];
  }

  /** No line runs through a text that goes on over other cells, or through a merged area. */
  private hideLines(placed: Placed[], pane: Pane, merges: Map<number, CellRange>): void {
    const { context } = this;
    const { palette, scale, axes, head } = this.scene;
    if (!head.gridlines) return;
    context.fillStyle = palette.surface;
    for (const { cell, look, box, clip } of placed) {
      if (merges.has(cellKey(cell.row, cell.col))) {
        if (!isFilled(look, cell.extra?.fill)) context.fillRect(box[0], box[1], box[2] - 1, box[3] - 1);
      } else if (clip[2] > box[2]) {
        const full = Math.min(neededWidth(cell, look, scale), clip[2]);
        const h = look.h === 6 ? 2 : alignmentOf(look, cell.flags, head.rightToLeft, cell.text);
        const start = h === 2 ? Math.max(clip[0], box[0] + (box[2] - full) / 2) : h === 3 ? box[0] + box[2] - full : box[0];
        // Only the lines between the cells: they may be filled themselves.
        for (let col = Math.max(pane.area.c0 - 1, 0); col <= pane.area.c1; col++) {
          if (!axes.cols.size(col)) continue;
          const [x, , width] = this.boxOf(pane, { r0: cell.row, c0: col, r1: cell.row, c1: col });
          const line = head.rightToLeft ? x - 1 : x + width - 1;
          if (line > start && line < start + full - 1 && line >= clip[0] && line < clip[0] + clip[2] - 1) {
            context.fillRect(line, box[1], 1, box[3] - 1);
          }
        }
      }
    }
  }

  private colorOf(look: CellLook, extra: Cell['extra']): (color: string | undefined | null) => string {
    const { palette } = this.scene;
    if (isFilled(look, extra?.fill)) return (color) => color ?? '#000000';
    if (!palette.dark) return (color) => color ?? palette.text;
    return (color) => (color ? onDark(color, palette.surface) : palette.text);
  }

  private paintBorders(placed: Placed[], pane: Pane, merges: Map<number, CellRange>): void {
    const { borders, context } = this;
    const { scale, head, looks, axes, tiles } = this.scene;
    borders.clear();
    const add = (cell: Cell, look: CellLook, [x, y, width, height]: Box, sides: { left: boolean; right: boolean; top: boolean; bottom: boolean }) => {
      const { left, right, top, bottom } = look;
      if (!left && !right && !top && !bottom) return;
      const colorOf = this.colorOf(look, cell.extra);
      const color = (c: string | null) => (c ? colorOf(c) : colorOf(undefined));
      const [start, end] = head.rightToLeft ? [right, left] : [left, right];
      if (start && sides.left) borders.add(false, x - 1, y, y + height, start[0], color(start[1]));
      if (end && sides.right) borders.add(false, x + width - 1, y, y + height, end[0], color(end[1]));
      if (top && sides.top) borders.add(true, y - 1, x, x + width, top[0], color(top[1]));
      if (bottom && sides.bottom) borders.add(true, y + height - 1, x, x + width, bottom[0], color(bottom[1]));
    };
    const all = { left: true, right: true, top: true, bottom: true };
    for (const { cell, look, box } of placed) {
      if (!merges.has(cellKey(cell.row, cell.col))) add(cell, look, box, all);
      if (look.diagonal) {
        const color = this.colorOf(look, cell.extra)(look.diagonal[1]);
        if (look.up) diagonal(context, box, !head.rightToLeft, look.diagonal[0], color, scale);
        if (look.down) diagonal(context, box, head.rightToLeft, look.diagonal[0], color, scale);
      }
    }
    // Each cell of a merged area has the part of the outline that it touches.
    for (const [key, merge] of merges) {
      const [row, col] = [Math.floor(key / MAX_COLS), key % MAX_COLS];
      if (!axes.rows.size(row) || !axes.cols.size(col)) continue;
      const cell = tiles.at(row, col)?.rows.get(row)?.find((c) => c.col === col);
      if (!cell) continue;
      const isFirst = col === merge.c0;
      const isLast = col === merge.c1;
      const sides = {
        left: head.rightToLeft ? isLast : isFirst,
        right: head.rightToLeft ? isFirst : isLast,
        top: row === merge.r0,
        bottom: row === merge.r1,
      };
      add(cell, looks[cell.look] ?? PLAIN, this.boxOf(pane, { r0: row, c0: col, r1: row, c1: col }), sides);
    }
    borders.paint(context, scale);
  }

  private paintContent({ cell, look, box, clip }: Placed): void {
    const { context, pen } = this;
    const { scale, head } = this.scene;
    const { extra } = cell;
    if (extra?.bar) paintBar(context, extra.bar, box, scale, head.rightToLeft);
    if (extra?.icon) {
      const size = Math.min(16 * scale, box[3] - 2);
      const gap = PADDING * scale;
      const x = cell.text || look.h !== 2 ? (look.h === 3 && !cell.text ? box[0] + box[2] - gap - size : box[0] + gap) : box[0] + (box[2] - size) / 2;
      paintIcon(context, extra.icon, extra.step ?? 0, x, box[1] + box[3] - 1 - size - Math.min(scale, (box[3] - size) / 2), size);
    }
    if (extra?.spark) paintSparkline(context, extra.spark, box, scale, this.colorOf(look, extra));
    if (!cell.text && !(cell.flags & 8)) return;
    paintText(pen, cell, look, { box: look.h === 6 ? clip : box, clip, scale, colorOf: this.colorOf(look, extra), isMirrored: head.rightToLeft });
  }

  /** Marks of comments, and the buttons of filters. */
  private paintMarks(pane: Pane, merges: Map<number, CellRange>): void {
    const { context } = this;
    const { head, scale } = this.scene;
    const boxAt = (r0: number, c0: number) => this.boxOf(pane, merges.get(cellKey(r0, c0)) ?? { r0, c0, r1: r0, c1: c0 });
    for (const note of this.notes(pane.area)) {
      const [x, y, width, height] = boxAt(note.row, note.col);
      if (width && height) paintNoteMark(context, head.rightToLeft ? x : x + width - 1, y, scale, head.rightToLeft);
    }
    for (const [row, col, active] of head.filters) {
      if (!contains(pane.area, row, col)) continue;
      const [x, y, width, height] = boxAt(row, col);
      const size = Math.min(16 * scale, width - 2, height - 2);
      if (size > 3) paintFilter(context, head.rightToLeft ? x + 1 : x + width - size - 2, y + height - size - 2, size, active === 1);
    }
  }

  private notes({ r0, c0, r1, c1 }: CellRange): CellNote[] {
    const tiles = new Set<ReturnType<TileStore['at']>>();
    for (let r = r0; r <= r1 + 63; r += 64) for (let c = c0; c <= c1 + 31; c += 32) tiles.add(this.scene.tiles.at(Math.min(r, r1), Math.min(c, c1)));
    return [...tiles].flatMap((tile) => tile?.notes ?? []);
  }

  private paintSelection(pane: Pane): void {
    const { context } = this;
    const { selection, palette, scale } = this.scene;
    if (!selection) return;
    const { r0, c0, r1, c1 } = selection.range;
    if (r0 > pane.area.r1 || r1 < pane.area.r0 || c0 > pane.area.c1 || c1 < pane.area.c0) return;
    const [x, y, width, height] = this.boxOf(pane, selection.range);
    const active = this.boxOf(pane, selection.active);
    if (width > active[2] || height > active[3]) {
      context.fillStyle = palette.accentSoft;
      context.beginPath();
      context.rect(x, y, width, height);
      context.rect(...active);
      context.fill('evenodd');
    }
    const line = Math.max(2, Math.round(2 * Math.min(scale, 2)));
    context.strokeStyle = palette.accent;
    context.lineWidth = line;
    context.strokeRect(x - 1 + (line % 2) / 2, y - 1 + (line % 2) / 2, width, height);
  }

  private paintHeads(panes: Pane[]): void {
    const { context, pen } = this;
    const { heads, palette, axes, width, height, selection, scale } = this.scene;
    if (!heads.width) return;
    const fill = (box: Box, color: string) => {
      context.fillStyle = color;
      context.fillRect(...this.mirrored(box));
    };
    fill([0, 0, width, heads.height], palette.header);
    fill([0, 0, heads.width, height], palette.header);
    const size = Math.round(11.5 * scale);
    const font = `${size}px ${palette.font}`;
    const name = (text: string, box: Box, isActive: boolean) => {
      if (isActive) fill(box, palette.accentSoft);
      const [x, y, w, h] = this.mirrored(box);
      if (h < size * 0.8) return;
      pen.use(isActive ? `600 ${font}` : font);
      context.fillStyle = isActive ? palette.accent : palette.headerText;
      const { ascent, descent } = pen.height();
      context.fillText(text, Math.round(x + (w - 1 - pen.width(text)) / 2), Math.round(y + (h - 1 + ascent - descent) / 2));
    };
    const seen = { rows: new Set<number>(), cols: new Set<number>() };
    for (const { area, box, dx, dy } of panes) {
      if (!seen.cols.has(area.c0)) {
        seen.cols.add(area.c0);
        this.clipTo(this.mirrored([box[0], 0, box[2], heads.height]));
        for (let c = area.c0; c <= area.c1; c++) {
          const w = axes.cols.size(c);
          if (!w) continue;
          const x = axes.cols.start(c) + dx;
          const isActive = !!selection && c >= selection.range.c0 && c <= selection.range.c1;
          if (w > size * 0.8) name(columnName(c), [x, 0, w, heads.height], isActive);
          fill([x + w - 1, 0, 1, heads.height], palette.strongLine);
        }
        this.unclip();
      }
      if (!seen.rows.has(area.r0)) {
        seen.rows.add(area.r0);
        this.clipTo(this.mirrored([0, box[1], heads.width, box[3]]));
        for (let r = area.r0; r <= area.r1; r++) {
          const h = axes.rows.size(r);
          if (!h) continue;
          const y = axes.rows.start(r) + dy;
          const isActive = !!selection && r >= selection.range.r0 && r <= selection.range.r1;
          name(String(r + 1), [0, y, heads.width, h], isActive);
          fill([0, y + h - 1, heads.width, 1], palette.strongLine);
        }
        this.unclip();
      }
    }
    fill([0, heads.height - 1, width, 1], palette.strongLine);
    fill([heads.width - 1, 0, 1, height], palette.strongLine);
  }

  private paintFrozenEdges(): void {
    const { context } = this;
    const { axes, frozen, heads, palette, width, height } = this.scene;
    context.fillStyle = palette.headerText;
    if (frozen.cols) context.fillRect(...this.mirrored([heads.width + axes.cols.start(frozen.cols) - 1, 0, 1, height]));
    if (frozen.rows) context.fillRect(...this.mirrored([0, heads.height + axes.rows.start(frozen.rows) - 1, width, 1]));
  }
}

/** Space for the names of the rows, wide enough for the last one in view. */
export function headSizes(lastRow: number, scale: number): { width: number; height: number } {
  const digits = Math.max(2, String(Math.min(MAX_ROWS, lastRow + 1)).length);
  return { width: Math.round((digits * 7 + 16) * scale), height: Math.round(22 * scale) };
}
