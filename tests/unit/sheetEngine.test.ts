import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { Engine, initSync } from '../../src/renderers/sheet/engine/sheet.js';
import { engineMethods } from '../../src/renderers/sheet/engineMethods';
import type { CellLook, OpenedWorkbook, SheetApi, TileData } from '../../src/renderers/sheet/protocol';
import { looksAfter, NUMBER, readTile, TileStore, type Tile } from '../../src/renderers/sheet/tiles';
import { warmUpFile } from '../../src/renderers/sheet/warmUp';
import { protectedXls } from './protectedSheet';

const root = join(import.meta.dirname, '..', '..');
const VIEW = { width: 1200, height: 800 };
const sample = (name: string): ArrayBuffer => new Uint8Array(readFileSync(join(root, 'demo/public/samples', name))).buffer;
const text = (value: string): ArrayBuffer => new TextEncoder().encode(value).slice().buffer;

/** Every character is half as wide as the font is high; no canvas is needed. */
const measurer = {
  advances: (_css: string, _bold: boolean, _italic: boolean, texts: string) =>
    Float32Array.from(texts.split('\n'), (line) => line.length * 0.5),
  lineMetrics: () => Float32Array.of(0.8, 0.2),
  wordEnds: (value: string) => Uint32Array.of(value.length),
};

let api: SheetApi;

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src/renderers/sheet/engine/sheet_bg.wasm')) });
  const engine = new Engine(measurer as unknown as ConstructorParameters<typeof Engine>[0]);
  api = engineMethods(() => engine);
});

/** Open a file with a number of its own, as the page does. */
let next = 1;
function open(...args: Parameters<SheetApi['open']> extends [number, ...infer Rest] ? Rest : never): OpenedWorkbook & { doc: number } {
  const doc = next++;
  return { doc, ...api.open(doc, ...args) };
}

function readAll(doc: number, sheet: number) {
  for (;;) {
    const { read, page } = api.more(doc, sheet);
    if (page) return { read, page };
  }
}

const cellOf = (tile: Tile, row: number, col: number) => tile.rows.get(row)?.find((cell) => cell.col === col);

describe('spreadsheet engine', () => {
  it('gives the sheets and the first cells in one answer', () => {
    const opened = open(sample('sales-report.xlsx'), 'xlsx', 0, VIEW);
    expect(opened.sheets.map((sheet) => sheet.name)).toEqual(['Orders', 'Summary', 'Products']);
    const looks: CellLook[] = [];
    const tile = readTile(opened.tiles[0], looks);
    expect(cellOf(tile, 0, 0)?.text).toBe('Order');
    expect(cellOf(tile, 1, 1)).toMatchObject({ text: '2026-01-01', flags: NUMBER });
    expect(looks[cellOf(tile, 1, 1)!.look].font).toBeTruthy();
    expect(readAll(opened.doc, 0).page.head).toMatchObject({ complete: true, rows: 481, cols: 7 });
    expect(api.cell(opened.doc, 0, 1, 0)).toBe('SO-10001');
    api.close(opened.doc);
  });

  it('opens old and other kinds of files, whatever their names are', () => {
    const files = {
      'a web page': '<table><tr><td>first<td>second</table>',
      'XML of Excel 2003':
        '<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet"><Worksheet Name="A"><Table><Row><Cell><Data Type="String">first</Data></Cell></Row></Table></Worksheet></Workbook>',
      'OpenDocument in one piece':
        '<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"><office:body><office:spreadsheet><table:table table:name="A"><table:table-row><table:table-cell office:value-type="string"><text:p>first</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document>',
      'a text': 'first,second',
      // The beginning of a sheet, a text in the first cell, the end.
      'Excel 2': '\u0009\0\u0004\0\u0002\0\u0010\0\u0004\0\u000d\0\0\0\0\0\0\0\0\u0005first\u000a\0\0\0',
    };
    for (const [kind, content] of Object.entries(files)) {
      const { doc } = open(text(content), 'xls', 0, VIEW);
      readAll(doc, 0);
      expect(api.cell(doc, 0, 0, 0), kind).toBe('first');
      api.close(doc);
    }
  });

  it('gives merged cells of a web page one look, and its columns their width in pixels', () => {
    const page = '<table border=1><tr><td rowspan=2 bgcolor=yellow>both<td>x<tr><td>y</table>';
    const { doc, tiles, page: first } = open(text(page), 'xls', 0, VIEW);
    const last = readAll(doc, 0);
    const looks: CellLook[] = [];
    readTile(tiles[0], looks);
    const tile = readTile(api.tiles(doc, 0, [0, 0], looks.length)[0], looks);
    expect(cellOf(tile, 1, 0)?.look).toBe(cellOf(tile, 0, 0)?.look);
    expect(cellOf(tile, 1, 0)?.text).toBe('');
    expect(last.page.head.columnWidth).toBe(64);
    expect(first.head.columnWidth).toBe(64);
    api.close(doc);
  });

  it('does not send the same looks twice', () => {
    const { doc, tiles } = open(sample('sales-report.xlsx'), 'xlsx', 0, VIEW);
    readAll(doc, 0);
    const known = looksAfter(tiles[tiles.length - 1]);
    const looks: CellLook[] = new Array<CellLook>(known).fill({ font: 'known', size: 1 });
    readTile(api.tiles(doc, 0, [64, 0], known)[0], looks);
    expect(looks.slice(0, known).every((look) => look.font === 'known')).toBe(true);
    api.close(doc);
  });

  it('opens the sheet that is asked for, and the first one when there is no such', () => {
    const second = open(sample('sales-report.xlsx'), 'xlsx', 1, VIEW);
    expect(second.page.index).toBe(1);
    const none = open(sample('sales-report.xlsx'), 'xlsx', 40, VIEW);
    expect(none.page.index).toBe(0);
    api.close(second.doc);
    api.close(none.doc);
  });

  it('copies numbers as they are shown', () => {
    const { doc } = open(text('a,b\r\n1,"x ""y"""\r\n'), 'csv', 0, VIEW);
    readAll(doc, 0);
    expect(api.copy(doc, 0, { r0: 0, c0: 0, r1: 9, c1: 9 })).toBe('a\tb\r\n1\t"x ""y"""');
    api.close(doc);
  });

  it('refuses what is not a spreadsheet, and goes on', () => {
    expect(() => open(new ArrayBuffer(0), 'xlsx', 0, VIEW)).toThrow(/^\[empty\]/);
    expect(() => open(sample('pattern.png'), 'xlsx', 0, VIEW)).toThrow(/^\[unsupported\]/);
    expect(() => open(sample('kickoff-notes.docx'), 'xlsx', 0, VIEW)).toThrow(/^\[(unsupported|damaged)\]/);
    const { doc } = open(warmUpFile(), 'xlsx', 0, VIEW);
    api.close(doc);
  });

  it('opens a protected file with its password only', () => {
    const file = () => new Uint8Array(protectedXls('hidden', 'p\u00e4ss')).buffer;
    expect(() => open(file(), 'xls', 0, VIEW)).toThrow(/^\[password\] This file is protected/);
    for (const wrong of ['', 'pass']) {
      expect(() => open(file(), 'xls', 0, VIEW, wrong)).toThrow(/^\[password\] The password is not correct/);
    }
    const { doc } = open(file(), 'xls', 0, VIEW, 'p\u00e4ss');
    expect(api.cell(doc, 0, 0, 0)).toBe('hidden');
    api.close(doc);
  });

  it('answers for missing sheets, and refuses closed documents', () => {
    const { doc } = open(text('1'), 'csv', 0, VIEW);
    expect(api.cell(doc, 7, 0, 0)).toBe('');
    expect(api.tiles(doc, 7, [0, 0], 0)[0].data).toHaveLength(0);
    api.close(doc);
    const calls = [
      () => api.cell(doc, 0, 0, 0),
      () => api.copy(doc, 0, { r0: 0, c0: 0, r1: 0, c1: 0 }),
      () => api.tiles(doc, 0, [0, 0], 0),
      () => api.sheet(doc, 0, 0, VIEW),
      () => api.more(doc, 0),
      () => api.drawings(doc, 0, [0, 10, 10]),
      () => api.picture(doc, 0),
      () => api.place(doc, 'A1', 0),
    ];
    for (const call of calls) expect(call).toThrow(/^\[closed\]/);
    api.close(doc);
  });
});

describe('blocks that the page keeps', () => {
  const tile = (row: number, col: number, read: number): Tile => ({ row, col, read, rows: new Map(), links: [], notes: [] });

  it('asks for each block once, and again when the request failed', () => {
    const store = new TileStore();
    expect(store.missing(0, 0, 70, 10)).toEqual([0, 0, 64, 0]);
    expect(store.missing(0, 0, 70, 10)).toEqual([]);
    store.forget([64, 0]);
    expect(store.missing(0, 0, 70, 10)).toEqual([64, 0]);
  });

  it('renews blocks that were made before their rows were read', () => {
    const store = new TileStore();
    store.read = 80;
    store.put(tile(0, 0, 80));
    store.put(tile(64, 0, 80));
    store.read = 500;
    expect(store.missing(0, 0, 127, 10)).toEqual([64, 0]);
    store.put(tile(64, 0, 500));
    // Colour scales and the like look at all rows, so everything is made anew in the end.
    store.read = Infinity;
    expect(store.missing(0, 0, 127, 10)).toEqual([0, 0, 64, 0]);
  });

  it('forgets the oldest blocks', () => {
    const store = new TileStore();
    for (let i = 0; i < 700; i++) store.put(tile(i * 64, 0, 0));
    expect(store.at(0, 0)).toBeUndefined();
    expect(store.at(699 * 64, 0)).toBeDefined();
  });

  it('joins the cells of a row over several blocks', () => {
    const store = new TileStore();
    const cell = (col: number, flags = 0) => ({ row: 0, col, look: 0, text: String(col), width: 1, flags });
    store.put({ ...tile(0, 0, 0), rows: new Map([[0, [cell(3), cell(31)]]]) });
    store.put({ ...tile(0, 32, 0), rows: new Map([[0, [cell(31, 16), cell(40)]]]) } as Tile & { data?: TileData });
    expect(store.row(0, 0, 50).map((c) => c.col)).toEqual([3, 31, 40]);
    expect(store.row(0, 33, 50).map((c) => c.col)).toEqual([31, 40]);
  });
});

it('reads a large file in pieces', async () => {
  const rows = Array.from({ length: 4_000_000 }, (_, i) => `${i},town ${i % 7}`).join('\n');
  const doc = next++;
  const opened = await api.openLarge(doc, new Blob([rows]), 'csv', 0, VIEW);
  expect(readTile(opened.tiles[0], []).rows.get(3)?.map((cell) => cell.text)).toEqual(['3', 'town 3']);
  const { page } = readAll(doc, 0);
  expect(page).toMatchObject({ head: { rows: 4_000_000, cols: 2, complete: true } });
  expect(api.cell(doc, 0, 3_999_999, 0)).toBe('3999999');
  api.close(doc);
}, 60_000);
