import { MAX_COLS, type CellRange } from './protocol';

/** The merged areas of a sheet. */
export class Merges {
  /** `list` has four numbers for each area: first row and column, last row and column. */
  constructor(private readonly list: Uint32Array) {}

  private range(i: number): CellRange {
    return { r0: this.list[i], c0: this.list[i + 1], r1: this.list[i + 2], c1: this.list[i + 3] };
  }

  /** The area a cell is in. */
  at(row: number, col: number): CellRange | null {
    const { list } = this;
    for (let i = 0; i < list.length; i += 4) {
      if (row >= list[i] && row <= list[i + 2] && col >= list[i + 1] && col <= list[i + 3]) return this.range(i);
    }
    return null;
  }

  /** Those that can be seen in a part of the sheet, by {@link cellKey} of each cell they cover there. */
  within({ r0, c0, r1, c1 }: CellRange): Map<number, CellRange> {
    const { list } = this;
    const found = new Map<number, CellRange>();
    for (let i = 0; i < list.length; i += 4) {
      if (list[i] > r1 || list[i + 2] < r0 || list[i + 1] > c1 || list[i + 3] < c0) continue;
      const range = this.range(i);
      for (let r = Math.max(r0, range.r0); r <= Math.min(r1, range.r1); r++) {
        for (let c = Math.max(c0, range.c0); c <= Math.min(c1, range.c1); c++) found.set(cellKey(r, c), range);
      }
    }
    return found;
  }

  /** The range made larger until it cuts through no merged area. */
  whole(range: CellRange): CellRange {
    const { list } = this;
    let result = range;
    for (let grown = true; grown; ) {
      grown = false;
      for (let i = 0; i < list.length; i += 4) {
        const { r0, c0, r1, c1 } = result;
        if (list[i] > r1 || list[i + 2] < r0 || list[i + 1] > c1 || list[i + 3] < c0) continue;
        if (list[i] >= r0 && list[i + 1] >= c0 && list[i + 2] <= r1 && list[i + 3] <= c1) continue;
        result = union(result, this.range(i));
        grown = true;
      }
    }
    return result;
  }
}

export const cellKey = (row: number, col: number) => row * MAX_COLS + col;

export const union = (a: CellRange, b: CellRange): CellRange => ({
  r0: Math.min(a.r0, b.r0),
  c0: Math.min(a.c0, b.c0),
  r1: Math.max(a.r1, b.r1),
  c1: Math.max(a.c1, b.c1),
});

export const contains = ({ r0, c0, r1, c1 }: CellRange, row: number, col: number) =>
  row >= r0 && row <= r1 && col >= c0 && col <= c1;
