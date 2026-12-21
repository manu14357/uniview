import type { DisplayList, PictureFile } from '../office/painter';

/** What the page and the spreadsheet worker tell each other. */

/** Excel's limits. */
export const MAX_ROWS = 1_048_576;
export const MAX_COLS = 16_384;

/** Cells come in blocks of this size. */
export const TILE_ROWS = 64;
export const TILE_COLS = 32;

export interface SheetInfo {
  name: string;
  hidden: boolean;
  /** Colour of the tab. */
  tab?: string;
}

export interface CellRange {
  r0: number;
  c0: number;
  r1: number;
  c1: number;
}

/** Column, pixels and part of the column's width; the same for the row. */
type AnchorCorner = [col: number, x: number, xPart: number, row: number, y: number, yPart: number];

export interface SheetDrawing {
  anchor: { from?: AnchorCorner; to?: AnchorCorner; at?: [number, number]; size?: [number, number] };
  alt?: string;
  url?: string;
}

/** Everything about a sheet but its cells. Sizes are in pixels at 100 %. */
export interface SheetHead {
  /** All rows are read. */
  complete: boolean;
  /** Up to the last value. */
  rows: number;
  cols: number;
  /** Rows it can have: more in a text file than in a spreadsheet. */
  maxRows: number;
  /** Up to the last thing to see. */
  drawnRows: number;
  drawnCols: number;
  columnWidth: number;
  /** First and last column, and their width. */
  columns: [first: number, last: number, width: number][];
  gridlines: boolean;
  headings: boolean;
  rightToLeft: boolean;
  frozen: [rows: number, cols: number];
  /** Buttons of filters: row, column, and 1 when the filter is in use. */
  filters: [row: number, col: number, active: number][];
  drawings: SheetDrawing[];
  chartSheet: boolean;
}

export interface SheetPage {
  index: number;
  head: SheetHead;
  /** Pairs of a first row and the height of it and those after it. */
  heights: Uint32Array;
  /** Four numbers for each merged area. */
  merges: Uint32Array;
}

/** A block of cells as the engine writes them; see tiles.ts. */
export interface TileData {
  row: number;
  col: number;
  /** Rows that were read when it was made; infinite when that was all of them. */
  read: number;
  data: Uint8Array;
}

/** How much of a sheet is in view, in pixels at 100 %. */
export interface ViewSize {
  width: number;
  height: number;
}

export interface OpenedWorkbook {
  sheets: SheetInfo[];
  page: SheetPage;
  tiles: TileData[];
}

export type LineSpec = [kind: number, color: string | null];

/** Fonts as the painter needs them; `size` is in points. */
export interface FontLook {
  font: string;
  size: number;
  bold?: boolean;
  italic?: boolean;
  strike?: boolean;
  /** 1 single, 2 double, 3 and 4 the same for accounting. */
  underline?: number;
  /** 1 superscript, -1 subscript. */
  script?: number;
  /** Without one, the colour follows the theme. */
  color?: string;
}

/** How a cell looks. What is usual is left out. */
export interface CellLook extends FontLook {
  fill?: string;
  pattern?: [kind: number, color: string | null, background: string | null];
  gradient?: { path: boolean; degree: number; inner: [number, number, number, number]; stops: [number, string][] };
  left?: LineSpec;
  right?: LineSpec;
  top?: LineSpec;
  bottom?: LineSpec;
  diagonal?: LineSpec;
  up?: boolean;
  down?: boolean;
  /** 1 left, 2 centre, 3 right, 4 fill, 5 justify, 6 centre over empty cells, 7 distributed. */
  h?: number;
  /** 0 top, 1 centre, 3 justify, 4 distributed; bottom when it is missing. */
  v?: number;
  indent?: number;
  /** Degrees upwards; 255 for letters below each other. */
  rotation?: number;
  reading?: number;
  wrap?: boolean;
  shrink?: boolean;
}

export interface TextRun extends Partial<FontLook> {
  /** Where it starts in the text. */
  at: number;
}

export interface DataBar {
  from: number;
  to: number;
  color: string;
  gradient: boolean;
  leftwards: boolean;
  axis?: number;
  border?: string;
}

/** A small chart in a cell. Heights go from 0 at the bottom to 1. */
export interface Sparkline {
  /** A line, or columns. */
  line: boolean;
  /** Colours are null for that of the text. */
  color: string | null;
  /** Of the line, in points. */
  weight?: number;
  /** Where columns begin, and the axis is. */
  zero: number;
  points: (number | null)[];
  axis?: string | null;
  /** Points with a colour of their own. */
  marks?: [point: number, color: string | null][];
}

/** What few cells have. */
export interface CellExtra {
  runs?: TextRun[];
  fill?: string;
  bar?: DataBar;
  icon?: string;
  step?: number;
  spark?: Sparkline;
}

export interface CellLink {
  range: CellRange;
  url?: string;
  /** A place in the workbook. */
  place?: string;
  tip?: string;
}

export interface CellNote {
  row: number;
  col: number;
  author: string;
  text: string;
}

export interface SheetApi {
  /**
   * Open a workbook with the sheet `wanted`, counted from 0. The page gives it
   * the number `doc`; calls for a number that is not open are refused as `closed`.
   */
  open(doc: number, data: ArrayBuffer, kind: string, wanted: number, view: ViewSize, password?: string): OpenedWorkbook;
  /** The same for a large file, which is read here and now: no copy of it is in memory but the engine's. */
  openLarge(doc: number, file: Blob, kind: string, wanted: number, view: ViewSize): Promise<OpenedWorkbook>;
  close(doc: number): void;
  sheet(doc: number, index: number, known: number, view: ViewSize): { page: SheetPage; tiles: TileData[]; sheets: SheetInfo[] };
  /** Read on for a moment; gives the sheet again when all of it is there. */
  more(doc: number, index: number): { read: number; page?: SheetPage };
  /** `places` are pairs of the first row and column of a block. */
  tiles(doc: number, index: number, places: number[], known: number): TileData[];
  cell(doc: number, index: number, row: number, col: number): string;
  copy(doc: number, index: number, range: CellRange): string;
  /** How to paint drawings of a sheet: the number, width and height of each. */
  drawings(doc: number, index: number, wanted: number[]): DisplayList[];
  /** A picture that a display list names. */
  picture(doc: number, number: number): PictureFile | null;
  /** Sheet, rows and columns of a place such as `Sheet2!A1`. */
  place(doc: number, text: string, from: number): number[] | null;
  [method: string]: (...args: never[]) => unknown;
}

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
