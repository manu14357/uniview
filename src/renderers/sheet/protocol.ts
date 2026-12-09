export interface SheetMeta {
  name: string;
  hidden: boolean;
}

export interface SheetMerge {
  r0: number;
  c0: number;
  r1: number;
  c1: number;
}

export interface SheetData {
  rowCount: number;
  colCount: number;
  /** Display text per row; `null` for an empty row. */
  cells: (string[] | null)[];
  /** Per row, the columns holding numbers or dates (aligned right). */
  numeric: (number[] | null)[];
  /** Column widths in pixels at 100 %, 0 for hidden columns. */
  colWidths: number[];
  /** Row heights in pixels at 100 %, 0 for hidden rows. */
  rowHeights: number[];
  merges: SheetMerge[];
  links: { r: number; c: number; url: string }[];
  /** True when the sheet was cut to the display limits. */
  truncated: boolean;
}

export type SheetRequest =
  | { type: 'open'; data: ArrayBuffer; format: string }
  | { type: 'sheet'; index: number };

export type SheetResponse =
  | { type: 'opened'; sheets: SheetMeta[] }
  | { type: 'sheet'; index: number; data: SheetData }
  | { type: 'error'; message: string };

export const DEFAULT_COL_WIDTH = 96;
export const DEFAULT_ROW_HEIGHT = 22;
/** Browsers cannot scroll elements taller than roughly 16 million pixels. */
export const MAX_ROWS = 600_000;
export const MAX_COLS = 4_096;

/** Spreadsheet column name: 0 → A, 25 → Z, 26 → AA. */
export function columnName(index: number): string {
  let name = '';
  let n = index + 1;
  while (n > 0) {
    const rem = (n - 1) % 26;
    name = String.fromCharCode(65 + rem) + name;
    n = Math.floor((n - 1) / 26);
  }
  return name;
}

/** Running offsets for a list of sizes: offsets[i] is where item i starts; the last entry is the total. */
export function prefixSums(sizes: number[]): Float64Array {
  const out = new Float64Array(sizes.length + 1);
  for (let i = 0; i < sizes.length; i++) out[i + 1] = out[i] + sizes[i];
  return out;
}

/** Index of the item that contains position `x` in a prefix-sum array. */
export function indexAt(offsets: Float64Array, x: number): number {
  let lo = 0;
  let hi = offsets.length - 2;
  if (hi < 0) return 0;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (offsets[mid] <= x) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}
