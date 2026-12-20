import { TILE_COLS, TILE_ROWS, type CellExtra, type CellLink, type CellLook, type CellNote, type TileData } from './protocol';

/** Bits of {@link Cell.flags}; the same as in tile.rs. */
export const NUMBER = 1;
export const CENTERED = 2;
/** The text has marks for spaces and repeated characters. */
export const MARKED = 4;
/** The cell is filled with `#`. */
export const HASHES = 8;
/** The cell is outside of its block; its text or merged area reaches in. */
export const OUTSIDE = 16;

export interface Cell {
  row: number;
  col: number;
  look: number;
  text: string;
  /** Pixels at 100 %; 0 for a text in several lines. */
  width: number;
  flags: number;
  extra?: CellExtra;
}

export interface Tile {
  row: number;
  col: number;
  read: number;
  /** The cells of each row, from left to right. */
  rows: Map<number, Cell[]>;
  links: CellLink[];
  notes: CellNote[];
}

interface RawExtra extends CellExtra {
  i?: number;
  link?: [number, number, number, number];
  url?: string;
  place?: string;
  tip?: string;
  note?: string;
  author?: string;
  at?: [number, number];
}

const decoder = new TextDecoder();

/** Number of looks that the page knows once it has read `tile`. */
export function looksAfter(tile: TileData): number {
  return tile.data.length ? new DataView(tile.data.buffer, tile.data.byteOffset).getUint32(12, true) : 0;
}

/** Read what `Tile::finish` in tile.rs wrote. New looks are put into `looks`. */
export function readTile({ row, col, read, data }: TileData, looks: CellLook[]): Tile {
  const tile: Tile = { row, col, read, rows: new Map(), links: [], notes: [] };
  if (!data.length) return tile;
  // Numbers must start at a multiple of four.
  const bytes = data.byteOffset % 4 ? data.slice() : data;
  const [count, textLength, jsonLength] = new Uint32Array(bytes.buffer, bytes.byteOffset, 4);
  const column = (at: number) => new Uint32Array(bytes.buffer, bytes.byteOffset + 16 + at * count * 4, count);
  const [rows, cols, ids, ends] = [column(0), column(1), column(2), column(3)];
  const widths = new Float32Array(bytes.buffer, bytes.byteOffset + 16 + count * 16, count);
  const flagsAt = 16 + count * 20;
  const textAt = flagsAt + count;
  const text = decoder.decode(bytes.subarray(textAt, textAt + textLength));
  const json = JSON.parse(decoder.decode(bytes.subarray(textAt + textLength, textAt + textLength + jsonLength))) as {
    from: number;
    looks: CellLook[];
    extras: RawExtra[];
  };
  json.looks.forEach((look, i) => (looks[json.from + i] = look));

  const cells: Cell[] = new Array<Cell>(count);
  let start = 0;
  for (let i = 0; i < count; i++) {
    cells[i] = { row: rows[i], col: cols[i], look: ids[i], text: text.slice(start, ends[i]), width: widths[i], flags: bytes[flagsAt + i] };
    start = ends[i];
    const list = tile.rows.get(rows[i]);
    if (list) list.push(cells[i]);
    else tile.rows.set(rows[i], [cells[i]]);
  }
  for (const list of tile.rows.values()) list.sort((a, b) => a.col - b.col);
  for (const { i, link, url, place, tip, note, author, at, ...extra } of json.extras) {
    if (i !== undefined) cells[i].extra = { ...cells[i].extra, ...extra };
    else if (link) tile.links.push({ range: { r0: link[0], c0: link[1], r1: link[2], c1: link[3] }, url, place, tip });
    else if (at) tile.notes.push({ row: at[0], col: at[1], author: author ?? '', text: note ?? '' });
  }
  return tile;
}

const keyOf = (row: number, col: number) => Math.floor(row / TILE_ROWS) * 1024 + Math.floor(col / TILE_COLS);

/** Blocks kept for scrolling back; the rest is asked for again. */
const MOST_TILES = 600;

/** The blocks of one sheet that the page has. */
export class TileStore {
  private readonly tiles = new Map<number, Tile>();
  private readonly asked = new Set<number>();
  /** Rows of the sheet that are read by now; infinite for all. */
  read = 0;

  /** More was read since the block was made, and it matters to the block. */
  private isOld(tile: Tile): boolean {
    return tile.read < this.read && (tile.read < tile.row + TILE_ROWS || this.read === Infinity);
  }

  put(tile: Tile): void {
    const key = keyOf(tile.row, tile.col);
    this.asked.delete(key);
    this.tiles.delete(key);
    this.tiles.set(key, tile);
    for (const old of this.tiles.keys()) {
      if (this.tiles.size <= MOST_TILES) break;
      this.tiles.delete(old);
    }
  }

  /** The block a cell is in. */
  at(row: number, col: number): Tile | undefined {
    return this.tiles.get(keyOf(row, col));
  }

  /**
   * The blocks of an area that are missing or old, as pairs of first row and column.
   * Each is named only once; a failed request gives them back with `forget`.
   */
  missing(r0: number, c0: number, r1: number, c1: number): number[] {
    const places: number[] = [];
    for (let row = r0 - (r0 % TILE_ROWS); row <= r1; row += TILE_ROWS) {
      for (let col = c0 - (c0 % TILE_COLS); col <= c1; col += TILE_COLS) {
        const key = keyOf(row, col);
        const tile = this.tiles.get(key);
        if (tile) {
          // Recently used ones stay longest.
          this.tiles.delete(key);
          this.tiles.set(key, tile);
        }
        if ((tile && !this.isOld(tile)) || this.asked.has(key)) continue;
        this.asked.add(key);
        places.push(row, col);
      }
    }
    return places;
  }

  forget(places: number[]): void {
    for (let i = 0; i < places.length; i += 2) this.asked.delete(keyOf(places[i], places[i + 1]));
  }

  /** The cells of a row that are in the blocks of some columns, or whose text reaches into them. */
  row(row: number, c0: number, c1: number): Cell[] {
    const first = Math.floor(c0 / TILE_COLS) * TILE_COLS;
    if (c1 < first + TILE_COLS) return this.at(row, first)?.rows.get(row) ?? [];
    const cells: Cell[] = [];
    const outside: Cell[] = [];
    for (let col = first; col <= c1; col += TILE_COLS) {
      for (const cell of this.at(row, col)?.rows.get(row) ?? []) (cell.flags & OUTSIDE ? outside : cells).push(cell);
    }
    // A text can reach into several blocks, or be in one of them itself.
    for (const cell of outside) {
      if (!cells.some((other) => other.col === cell.col)) cells.push(cell);
    }
    return outside.length ? cells.sort((a, b) => a.col - b.col) : cells;
  }
}
