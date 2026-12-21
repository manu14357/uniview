import type { Axes } from './axis';
import { cellKey, union, type Merges } from './merges';
import { columnName, MAX_COLS, MAX_ROWS, type CellRange } from './protocol';

/** The selected cells. */
export interface Selection {
  /** The cell that typing would go to: whole when it is merged. */
  active: CellRange;
  range: CellRange;
  /** The corner across from the active cell, which moves while the range changes. */
  row: number;
  col: number;
}

const one = (r: number, c: number): CellRange => ({ r0: r, c0: c, r1: r, c1: c });

export function selectCell(merges: Merges, row: number, col: number): Selection {
  const active = merges.at(row, col) ?? one(row, col);
  return { active, range: active, row, col };
}

/** Extend the selection so that `row` and `col` are its other corner. */
export function extendTo(selection: Selection, merges: Merges, row: number, col: number): Selection {
  const range = merges.whole(union(selection.active, one(row, col)));
  return { active: selection.active, range, row, col };
}

export function selectRange(merges: Merges, range: CellRange): Selection {
  return { active: merges.at(range.r0, range.c0) ?? one(range.r0, range.c0), range: merges.whole(range), row: range.r1, col: range.c1 };
}

export function selectRows(from: number, to: number): Selection {
  const [r0, r1] = [Math.min(from, to), Math.max(from, to)];
  return { active: one(from, 0), range: { r0, c0: 0, r1, c1: MAX_COLS - 1 }, row: to, col: MAX_COLS - 1 };
}

/** Whole columns, of a sheet that can have `count` rows. */
export function selectColumns(from: number, to: number, count = MAX_ROWS): Selection {
  const [c0, c1] = [Math.min(from, to), Math.max(from, to)];
  return { active: one(0, from), range: { r0: 0, c0, r1: count - 1, c1 }, row: count - 1, col: to };
}

/** What the keyboard needs to know about the sheet. */
export interface Ground {
  axes: Axes;
  merges: Merges;
  /** Up to the last value. */
  rows: number;
  cols: number;
  /** Rows in view, for Page Up and Page Down. */
  pageRows: number;
  hasText(row: number, col: number): boolean;
}

export interface Key {
  key: string;
  shiftKey: boolean;
  /** Ctrl, or Command on a Mac. */
  isFar: boolean;
}

const ARROWS: Record<string, [number, number]> = {
  ArrowUp: [-1, 0],
  ArrowDown: [1, 0],
  ArrowLeft: [0, -1],
  ArrowRight: [0, 1],
};

/** Cells looked at for a jump to the edge of the data; the page only knows those near the view. */
const FAR = 5000;

/** The cell that a key leads to from `row` and `col`, or `null` for other keys. */
function target({ key, shiftKey, isFar }: Key, selection: Selection, ground: Ground): [number, number] | null {
  const { axes, rows, cols } = ground;
  const { row, col } = shiftKey && key !== 'Tab' && key !== 'Enter' ? selection : { row: selection.active.r0, col: selection.active.c0 };
  const { r1, c1 } = shiftKey ? { r1: row, c1: col } : selection.active;
  const move = ARROWS[key] ?? (key === 'Tab' ? [0, shiftKey ? -1 : 1] : key === 'Enter' ? [shiftKey ? -1 : 1, 0] : null);
  if (move) {
    const [down, right] = move;
    const step = (down || right) as 1 | -1;
    const axis = down ? axes.rows : axes.cols;
    const from = down ? (step > 0 ? r1 : row) : step > 0 ? c1 : col;
    if (!isFar || !ARROWS[key]) {
      const next = axis.next(from + step, step) ?? from;
      return down ? [next, col] : [row, next];
    }
    // To the edge of the data, as Ctrl and an arrow do in every spreadsheet.
    const has = (at: number) => (down ? ground.hasText(at, col) : ground.hasText(row, at));
    const limit = down ? rows : cols;
    const isOnEdge = !has(from) || !has(from + step);
    let at = from + step;
    for (let i = 0; i < FAR && at >= 0 && at < limit; i++, at += step) {
      if (isOnEdge ? has(at) : !has(at + step)) break;
    }
    const end = at < 0 ? 0 : at >= limit ? Math.max(from, limit - 1) : at;
    return down ? [end, col] : [row, end];
  }
  const last = (axis: Axes['rows'], count: number) => axis.next(Math.max(0, count - 1), -1) ?? 0;
  const first = (axis: Axes['rows']) => axis.next(0, 1) ?? 0;
  switch (key) {
    case 'Home':
      return [isFar ? first(axes.rows) : row, first(axes.cols)];
    case 'End':
      return [isFar ? last(axes.rows, rows) : row, last(axes.cols, cols)];
    case 'PageDown':
      return [axes.rows.next(Math.min(axes.rows.count - 1, row + ground.pageRows), -1) ?? row, col];
    case 'PageUp':
      return [axes.rows.next(Math.max(0, row - ground.pageRows), 1) ?? row, col];
    default:
      return null;
  }
}

/** The selection after a key was pressed, or `null` when the key does nothing here. */
export function moveSelection(key: Key, selection: Selection | null, ground: Ground): Selection | null {
  if (key.isFar && key.key.toLowerCase() === 'a') {
    return selectRange(ground.merges, { r0: 0, c0: 0, r1: Math.max(0, ground.rows - 1), c1: Math.max(0, ground.cols - 1) });
  }
  if (!selection) {
    const isKnown = ARROWS[key.key] ?? /^(Tab|Enter|Home|End|PageDown|PageUp)$/.test(key.key);
    return isKnown ? selectCell(ground.merges, ground.axes.rows.next(0, 1) ?? 0, ground.axes.cols.next(0, 1) ?? 0) : null;
  }
  const to = target(key, selection, ground);
  if (!to) return null;
  const isExtending = key.shiftKey && key.key !== 'Tab' && key.key !== 'Enter';
  return isExtending ? extendTo(selection, ground.merges, ...to) : selectCell(ground.merges, ...to);
}

/** `B2`, `B2:D9`, `B:D` or `2:9`, in a sheet that can have `count` rows. */
export function addressOf({ active, range }: Selection, count = MAX_ROWS): string {
  const { r0, c0, r1, c1 } = range;
  if (c0 === 0 && c1 === MAX_COLS - 1) return `${r0 + 1}:${r1 + 1}`;
  if (r0 === 0 && r1 === count - 1) return `${columnName(c0)}:${columnName(c1)}`;
  const first = `${columnName(c0)}${r0 + 1}`;
  const isOne = cellKey(r0, c0) === cellKey(active.r0, active.c0) && r1 === active.r1 && c1 === active.c1;
  return isOne ? first : `${first}:${columnName(c1)}${r1 + 1}`;
}
