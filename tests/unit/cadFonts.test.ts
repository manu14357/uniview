import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { addFonts, cadFontFiles, setCadFonts } from '../../src/renderers/cad/cadFonts';
import { Drawing, initSync } from '../../src/renderers/cad/engine/cad_engine.js';
import { compileScene } from '../../src/renderers/cad/packScene';

const root = join(import.meta.dirname, '..', '..');
const floorPlan = () =>
  new Drawing(readFileSync(join(root, 'demo', 'public', 'samples', 'floor-plan.dxf')), true);

/** A shape font in which every letter is one upright line. */
function shapeFont(): Uint8Array<ArrayBuffer> {
  const letters = Array.from({ length: 94 }, (_, i) => 33 + i);
  const shapes: [number, number[]][] = [[0, [0, 6, 2, 0, 0]], ...letters.map((n): [number, number[]] => [n, [0, 0x64, 0]])];
  const numbers = [0, 126, shapes.length, ...shapes.flatMap(([number, codes]) => [number, codes.length])];
  return Uint8Array.from([
    ...new TextEncoder().encode('AutoCAD-86 shapes 1.0\r\n\x1a'),
    ...numbers.flatMap((n) => [n & 255, n >> 8]),
    ...shapes.flatMap(([, codes]) => codes),
  ]);
}

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'cad', 'engine', 'cad_engine_bg.wasm')) });
});

afterEach(() => {
  setCadFonts(null);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('setCadFonts', () => {
  it('takes file names in any spelling, and makes URLs absolute for the worker', () => {
    vi.stubGlobal('location', { href: 'https://example.com/app/' });
    expect(cadFontFiles()).toBeUndefined();
    const blob = new Blob(['x']);
    setCadFonts({ 'C:\\Fonts\\ROMANT.SHX': '/fonts/romant.shx', isocp: blob, 'txt.shx': new ArrayBuffer(3) });
    const files = cadFontFiles()!;
    expect(Object.keys(files)).toEqual(['romant', 'isocp', 'txt']);
    expect(files.romant).toBe('https://example.com/fonts/romant.shx');
    expect(files.isocp).toBe(blob);
    expect((files.txt as Blob).size).toBe(3);
    setCadFonts(null);
    expect(cadFontFiles()).toBeUndefined();
  });
});

describe('the fonts of a drawing', () => {
  const names = () => {
    const drawing = floorPlan();
    const fonts = JSON.parse(drawing.fonts()) as string[];
    drawing.free();
    return fonts;
  };
  const segments = async (files: Parameters<typeof addFonts>[1]) => {
    const drawing = floorPlan();
    await addFonts(drawing, files);
    const count = compileScene(drawing, 'Model').segmentCount;
    drawing.free();
    return count;
  };

  it('draws with the font of the app, loaded once and only when asked for', async () => {
    const [name] = names();
    const fetched = vi.fn(async () => new Response(shapeFont()));
    vi.stubGlobal('fetch', fetched);
    const before = await segments(undefined);
    const files = { [name]: 'https://example.com/once.shx', 'not-in-the-drawing': 'https://example.com/other.shx' };
    const after = await segments(files);
    expect(after).toBeLessThan(before);
    expect(await segments(files)).toBe(after);
    expect(fetched).toHaveBeenCalledTimes(1);
    expect(await segments({ [name]: new Blob([shapeFont()]) })).toBe(after);
  });

  it('keeps the built-in letters when a font cannot be used', async () => {
    const [name] = names();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    vi.stubGlobal('fetch', async () => new Response('', { status: 404 }));
    const before = await segments(undefined);
    expect(await segments({ [name]: 'https://example.com/missing.shx' })).toBe(before);
    expect(await segments({ [name]: new Blob(['no font']) })).toBe(before);
    expect(warn).toHaveBeenCalledTimes(2);
    expect(warn.mock.calls[0][0]).toContain(`${name}.shx`);
  });
});
