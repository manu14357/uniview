import type { DisplayList, PictureFile } from '../office/painter';
import { moving } from '../shared/engineServe';
import { axesOf } from './axis';
import type { Engine } from './engine/sheet';
import { TILE_COLS, TILE_ROWS, type SheetApi, type SheetHead, type SheetInfo, type SheetPage, type TileData, type ViewSize } from './protocol';
import { looksAfter } from './tiles';

/** Time a call may spend on reading rows that are not needed yet. */
const MORE_MS = 8;
/** Blocks that come together with a sheet, at most. */
const FIRST_TILES = 12;

/** Days since the start of 1900, as spreadsheets count them, in local time. */
function now(): number {
  const date = new Date();
  return (date.getTime() - date.getTimezoneOffset() * 60_000) / 86_400_000 + 25_569;
}

/** The calls of {@link SheetApi}, answered by an engine. */
export function engineMethods(engine: () => Engine): SheetApi {
  const list = (doc: number) => JSON.parse(engine().sheets(doc)) as SheetInfo[];

  const pageOf = (doc: number, index: number): SheetPage => ({
    index,
    head: JSON.parse(engine().head(doc, index)) as SheetHead,
    heights: engine().heights(doc, index),
    merges: engine().merges(doc, index),
  });

  const tilesOf = (doc: number, index: number, places: number[], known: number, read: number): TileData[] => {
    const tiles: TileData[] = [];
    for (let i = 0; i < places.length; i += 2) {
      const [row, col] = [places[i], places[i + 1]];
      const data = engine().tile(doc, index, row, col, row + TILE_ROWS - 1, col + TILE_COLS - 1, known);
      tiles.push({ row, col, read, data });
      known = Math.max(known, looksAfter(tiles[tiles.length - 1]));
    }
    return tiles;
  };

  const sheet = (doc: number, index: number, known: number, view: ViewSize) => {
    const page = pageOf(doc, index);
    const axes = axesOf(page, 1);
    const [lastRow, lastCol] = [axes.rows.at(view.height), axes.cols.at(view.width)];
    const places: number[] = [];
    for (let row = 0; row <= lastRow; row += TILE_ROWS) {
      for (let col = 0; col <= lastCol; col += TILE_COLS) {
        if (places.length < FIRST_TILES * 2) places.push(row, col);
      }
    }
    const tiles = tilesOf(doc, index, places, known, engine().read_rows(doc, index));
    return { page, tiles, sheets: list(doc) };
  };

  const buffers = (tiles: TileData[]) => tiles.map((tile) => tile.data.buffer);

  return {
    open(data, kind, wanted, view) {
      const doc = engine().open(new Uint8Array(data), kind, now());
      const opened = { doc, ...sheet(doc, engine().first(doc, wanted), 0, view) };
      return moving(opened, buffers(opened.tiles));
    },
    close: (doc) => engine().close(doc),
    sheet(doc, index, known, view) {
      const result = sheet(doc, index, known, view);
      return moving(result, buffers(result.tiles));
    },
    more(doc, index) {
      const end = performance.now() + MORE_MS;
      while (!engine().more(doc, index)) {
        if (performance.now() > end) return { read: engine().read_rows(doc, index) };
      }
      return { read: Infinity, page: pageOf(doc, index) };
    },
    tiles(doc, index, places, known) {
      const tiles = tilesOf(doc, index, places, known, engine().read_rows(doc, index));
      return moving(tiles, buffers(tiles));
    },
    cell: (doc, index, row, col) => engine().cell(doc, index, row, col),
    copy: (doc, index, { r0, c0, r1, c1 }) => engine().copy(doc, index, r0, c0, r1, c1),
    drawings(doc, index, wanted) {
      const lists: DisplayList[] = [];
      for (let i = 0; i < wanted.length; i += 3) {
        lists.push(engine().drawing(doc, index, wanted[i], wanted[i + 1], wanted[i + 2]) as DisplayList);
      }
      return moving(lists, lists.map((list) => list.words.buffer));
    },
    picture(doc, number) {
      const picture = engine().picture(doc, number) as PictureFile | null;
      return picture && moving(picture, [picture.bytes.buffer]);
    },
    place: (doc, text, from) => Array.from(engine().place(doc, text, from) ?? []),
  };
}
