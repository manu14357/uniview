import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { detectFormat, unsupportedReason } from '../../src/core/formats';
import { sceneToSvg } from '../../src/renderers/cad/cadExport';
import { initSync, InventorDrawing } from '../../src/renderers/cad/inventor/engine/idw.js';
import { compileFirst, compileScene } from '../../src/renderers/cad/packScene';
import type { CadDrawingInfo } from '../../src/renderers/cad/protocol';

const root = join(import.meta.dirname, '..', '..');
const samples = join(root, 'demo', 'public', 'samples');
const file = readFileSync(join(samples, 'bracket.idw'));

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'cad', 'inventor', 'engine', 'idw_bg.wasm')) });
});

function compile(layout: string) {
  const drawing = new InventorDrawing(file);
  const scene = compileScene(drawing, layout);
  drawing.free();
  return scene;
}

describe('Inventor drawings', () => {
  it('lists sheets and layers', () => {
    const drawing = new InventorDrawing(file);
    const info = JSON.parse(drawing.info()) as CadDrawingInfo;
    expect(info).toMatchObject({ version: 'Inventor 2024', units: 4, layouts: ['Sheet:1', 'Sheet:2'] });
    expect(info.layers[3]).toEqual({ name: 'Dimension (ISO)', color: '#2563eb', off: false, frozen: false });
    expect(compileFirst(drawing, info.layouts).layout).toBe('Sheet:1');
    drawing.free();
  });

  it('compiles a sheet into the buffers the viewer draws', () => {
    const scene = compile('Sheet:1');
    expect(scene.paper).toEqual([-210, -148.5, 210, 148.5]);
    expect(scene.segmentCount).toBeGreaterThan(150);
    expect(scene.fillCount).toBe(30); // ten arrow heads
    expect(scene.patternCount).toBe(2); // hidden and centre lines
    expect(scene.stats.skipped).toBe(0);
    expect(scene.notes).toEqual([]);
    expect(scene.labels.find((label) => label.t === 'BRACKET')).toMatchObject({ f: 'Tahoma', b: true, x: 44, ax: [1, 0], w: 1 });
  });

  it('has the logo and the shading of a view as files that browsers show', () => {
    const [logo, shading, ...others] = compile('Sheet:1').pictures;
    expect(others).toEqual([]);
    expect(new TextDecoder().decode(logo.data.slice(0, 2))).toBe('BM');
    expect(new TextDecoder('latin1').decode(shading.data.slice(1, 4))).toBe('PNG');
    expect(shading.box.map((v) => Math.round(v * 10) / 10)).toEqual([60, -8.5, 160, 91.5]);
  });

  it('writes the texts of a sheet into an SVG', () => {
    const svg = sceneToSvg(compile('Sheet:2'), () => true);
    expect(svg).toContain('VIEW A ( 2 : 1 )');
    expect(svg).toMatch(/font-family="[^"]*Tahoma/);
  });

  it('is found by its name, and says why another file cannot be shown', () => {
    expect(detectFormat({ name: 'BRACKET.IDW', data: new Uint8Array(file).buffer })).toBe('idw');
    expect(unsupportedReason('bracket.idw')).toBeNull();
    expect(() => new InventorDrawing(new Uint8Array(100))).toThrow('not an Autodesk Inventor drawing');
    const part = readFileSync(join(samples, 'nist-ctc-03.ipt'));
    expect(() => new InventorDrawing(part)).toThrow('part or assembly');
  });
});
