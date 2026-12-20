// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';
import { type EngineScope, serveEngine } from '../../src/renderers/shared/engineServe';
import { Engine, initSync } from '../../src/renderers/sheet/engine/sheet.js';
import { engineMethods } from '../../src/renderers/sheet/engineMethods';
import type { SheetApi } from '../../src/renderers/sheet/protocol';
import { dropSheetRead, SheetFile, startSheetRead, takeSheetRead } from '../../src/renderers/sheet/sheetClient';
import { readTile } from '../../src/renderers/sheet/tiles';
import { protectedXls } from './protectedSheet';

const measurer = {
  advances: (_css: string, _bold: boolean, _italic: boolean, texts: string) =>
    Float32Array.from(texts.split('\n'), (line) => line.length * 0.5),
  lineMetrics: () => Float32Array.of(0.8, 0.2),
  wordEnds: (value: string) => Uint32Array.of(value.length),
};

/** A file that stops the engine. */
const TRAP = 'trap';
const workers: RealWorker[] = [];

/** The worker of the viewer with its real engine, but on the same thread. */
class RealWorker {
  onmessage: ((event: { data: EngineResponse }) => void) | null = null;
  onerror = null;
  terminated = false;
  readonly open = new Set<number>();
  private readonly scope: EngineScope = {
    onmessage: null,
    postMessage: (data) => setTimeout(() => this.terminated || this.onmessage?.({ data })),
  };

  constructor() {
    workers.push(this);
    const engine = new Engine(measurer as unknown as ConstructorParameters<typeof Engine>[0]);
    const real = engineMethods(() => engine);
    const methods: SheetApi = {
      ...real,
      open: (doc, data, ...rest) => {
        if (new TextDecoder().decode(data) === TRAP) throw new WebAssembly.RuntimeError('unreachable');
        const opened = real.open(doc, data, ...rest);
        this.open.add(doc);
        return opened;
      },
      close: (doc) => {
        this.open.delete(doc);
        real.close(doc);
      },
    };
    serveEngine<SheetApi>({ load: () => Promise.resolve(), methods }, this.scope);
  }
  postMessage(data: EngineRequest) {
    if (!this.terminated) this.scope.onmessage?.({ data } as MessageEvent<EngineRequest>);
  }
  terminate() {
    this.terminated = true;
  }
}

const bytes = (text: string) => new TextEncoder().encode(text).slice().buffer;
const firstCell = (file: SheetFile) => file.call('cell', () => [0, 0, 0]);
const settle = () => new Promise((resolve) => setTimeout(resolve, 30));
const current = () => workers[workers.length - 1];

beforeEach(() => {
  vi.stubGlobal('Worker', RealWorker);
  initSync({ module: readFileSync(join(import.meta.dirname, '../../src/renderers/sheet/engine/sheet_bg.wasm')) });
});

describe('spreadsheets in a worker that is replaced', () => {
  it('opens an idle file again, and never shows another one', async () => {
    const a = await SheetFile.open(bytes('file A,x'), 'csv', 1);
    const before = workers.length;
    await expect(SheetFile.open(bytes(TRAP), 'csv', 1)).rejects.toMatchObject({ code: 'stopped' });
    const b = await SheetFile.open(bytes('file B,y'), 'csv', 1);
    expect(workers.length).toBeGreaterThan(before);
    expect(await firstCell(a)).toBe('file A');
    expect(await firstCell(b)).toBe('file B');
    expect(current().open.size).toBe(2);
    a.close();
    expect(await firstCell(b)).toBe('file B');
    expect(current().open.size).toBe(1);
    b.close();
    await settle();
    expect(current().open.size).toBe(0);
  });

  it('gives a file that waited behind the broken one a second chance', async () => {
    const broken = SheetFile.open(bytes(TRAP), 'csv', 1);
    broken.catch(() => undefined);
    const waiting = SheetFile.open(bytes('fine'), 'csv', 1);
    await expect(broken).rejects.toMatchObject({ code: 'stopped' });
    const file = await waiting;
    expect(await firstCell(file)).toBe('fine');
    file.close();
  });

  it('reads the whole sheet again, and says that looks start anew', async () => {
    const rows = Array.from({ length: 60_000 }, (_, i) => `${i + 1},text`).join('\n');
    const file = await SheetFile.open(bytes(rows), 'csv', 1);
    while (!(await file.call('more', () => [0])).page);
    const looks: never[][] = [[]];
    const tiles = () => file.call('tiles', () => [0, [0, 0], looks[0].length]);
    readTile((await tiles())[0], looks[0]);
    const known = looks[0].length;
    expect(known).toBeGreaterThan(0);
    file.onReopen = () => looks.unshift([]);
    await SheetFile.open(bytes(TRAP), 'csv', 1).catch(() => undefined);
    // Two calls at the same time open it once.
    const [[tile], text] = await Promise.all([tiles(), file.call('cell', () => [0, 59_999, 0])]);
    expect([looks.length, tile.read, text]).toEqual([2, Infinity, '60000']);
    readTile(tile, looks[0]);
    expect(looks[0]).toHaveLength(known);
    file.close();
  });

  it('opens a protected file again without asking for its password', async () => {
    const data = new Uint8Array(protectedXls('hidden', 'word')).buffer;
    await expect(SheetFile.open(data, 'xls', 1)).rejects.toMatchObject({ code: 'password' });
    const file = await SheetFile.open(data, 'xls', 1, 'word');
    await SheetFile.open(bytes(TRAP), 'csv', 1).catch(() => undefined);
    expect(await firstCell(file)).toBe('hidden');
    file.close();
  });

  it('refuses a closed file and does not open it again', async () => {
    const file = await SheetFile.open(bytes('a'), 'csv', 1);
    file.close();
    await expect(firstCell(file)).rejects.toMatchObject({ code: 'closed' });
    await settle();
    expect(current().open.size).toBe(0);
  });

  it('closes a file that is dropped while it opens, or after', async () => {
    const data = [bytes('1'), bytes('2'), bytes('3')];
    data.forEach((file) => startSheetRead(file, 'csv', 1));
    dropSheetRead(data[0]);
    takeSheetRead(data[1], 'csv', 1).drop();
    const last = takeSheetRead(data[2], 'csv', 1);
    expect(await firstCell(await last.file)).toBe('3');
    last.drop();
    await settle();
    expect(current().open.size).toBe(0);
  });
});
