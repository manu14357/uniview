import { MAX_COLS, MAX_ROWS, type SheetPage } from './protocol';

/**
 * Where the rows or columns of a sheet are. Rows of one size next to each
 * other are kept as one run, so a million of them cost nothing. Every size is
 * a whole number of screen pixels, which keeps all lines crisp.
 */
export class Axis {
  /** First index, size, and position of each run. */
  private readonly first: number[] = [];
  private readonly sizes: number[] = [];
  private readonly starts: number[] = [];
  readonly total: number;

  /** `runs` are pairs of a first index and a size at 100 %, in order, the first index being 0. */
  constructor(
    runs: ArrayLike<number>,
    readonly count: number,
    scale: number,
  ) {
    let at = 0;
    for (let i = 0; i < runs.length; i += 2) {
      const first = runs[i];
      if (first >= count) break;
      const size = runs[i + 1] > 0 ? Math.max(1, Math.round(runs[i + 1] * scale)) : 0;
      const last = this.first.length - 1;
      if (last >= 0) {
        if (this.sizes[last] === size) continue;
        at += (first - this.first[last]) * this.sizes[last];
      }
      this.first.push(first);
      this.sizes.push(size);
      this.starts.push(at);
    }
    const last = this.first.length - 1;
    this.total = last < 0 ? 0 : at + (count - this.first[last]) * this.sizes[last];
  }

  private run(list: number[], value: number): number {
    let low = 0;
    let high = list.length - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (list[middle] <= value) low = middle;
      else high = middle - 1;
    }
    return low;
  }

  size(index: number): number {
    return this.sizes[this.run(this.first, index)];
  }

  /** Position of the start of `index`, which may be the one after the last. */
  start(index: number): number {
    const run = this.run(this.first, index);
    return this.starts[run] + (index - this.first[run]) * this.sizes[run];
  }

  /** What is at a position. Hidden rows and columns are never found. */
  at(position: number): number {
    if (position <= 0) return this.next(0, 1) ?? 0;
    if (position >= this.total) return this.next(this.count - 1, -1) ?? this.count - 1;
    let run = this.run(this.starts, position);
    while (run > 0 && this.sizes[run] === 0) run--;
    const size = this.sizes[run];
    return size ? this.first[run] + Math.floor((position - this.starts[run]) / size) : this.first[run];
  }

  /** `index` or the first one after it (or before it) that is not hidden. */
  next(index: number, step: 1 | -1): number | null {
    if (index < 0 || index >= this.count) return null;
    let run = this.run(this.first, index);
    if (this.sizes[run]) return index;
    for (run += step; run >= 0 && run < this.first.length; run += step) {
      if (this.sizes[run]) return step > 0 ? this.first[run] : this.first[run + 1] - 1;
    }
    return null;
  }
}

export interface Axes {
  rows: Axis;
  cols: Axis;
}

/** `scale` is the zoom times the screen pixels in a CSS pixel. */
export function axesOf(page: SheetPage, scale: number): Axes {
  const { head } = page;
  const columns: number[] = [];
  let next = 0;
  for (const [first, last, width] of head.columns) {
    if (first > next || (next === 0 && first > 0)) columns.push(next, head.columnWidth);
    columns.push(first, width);
    next = last + 1;
  }
  columns.push(next, head.columnWidth);
  return { rows: new Axis(page.heights, MAX_ROWS, scale), cols: new Axis(columns, MAX_COLS, scale) };
}
