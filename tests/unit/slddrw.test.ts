import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { detectFormat } from '../../src/core/formats';
import { sceneToSvg } from '../../src/renderers/cad/cadExport';
import { compileFirst, compileScene } from '../../src/renderers/cad/packScene';
import type { CadDrawingInfo } from '../../src/renderers/cad/protocol';
import { initSync, SolidWorksDrawing } from '../../src/renderers/cad/solidworks/engine/slddrw.js';

const root = join(import.meta.dirname, '..', '..');
const file = readFileSync(join(root, 'demo', 'public', 'samples', 'plate.slddrw'));

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'cad', 'solidworks', 'engine', 'slddrw_bg.wasm')) });
});

function compile(layout: string) {
  const drawing = new SolidWorksDrawing(file);
  const scene = compileScene(drawing, layout);
  drawing.free();
  return scene;
}

describe('SolidWorks drawings', () => {
  it('lists sheets and layers, and which of them are hidden', () => {
    const drawing = new SolidWorksDrawing(file);
    const info = JSON.parse(drawing.info()) as CadDrawingInfo;
    expect(info).toMatchObject({ version: 'SolidWorks 2018', units: 4, layouts: ['Plate', 'Section'] });
    expect(info.layers.map((layer) => [layer.name, layer.off])).toEqual([
      ['Format', false],
      ['Dimensions', false],
      ['Centre lines', false],
      ['Construction', true],
      ['-None-', false],
    ]);
    expect(compileFirst(drawing, info.layouts)?.layout).toBe('Plate');
    drawing.free();
  });

  it('compiles a sheet into the buffers the viewer draws', () => {
    const scene = compile('Plate');
    expect(scene.paper).toEqual([-210, -148.5, 210, 148.5]);
    expect(scene.segmentCount).toBeGreaterThan(500);
    expect(scene.fillCount).toBe(39); // thirteen arrow heads
    expect(scene.patternCount).toBe(2);
    expect(scene.stats.skipped).toBe(0);
    expect(scene.notes).toEqual([]);
    const title = scene.labels.find((label) => label.t === 'PLATE WITH RECESS');
    expect(title).toMatchObject({ f: 'Arial', x: 38, ax: [1, 0], l: 0 });
    expect(title?.em).toBeCloseTo(7 * (4 / 3), 3);
  });

  it('has the pictures of a sheet with their place', () => {
    const [picture, ...others] = compile('Section').pictures;
    expect(others).toEqual([]);
    expect(picture.box.map((v) => Math.round(v * 10) / 10)).toEqual([22, -111, 33, -100]);
    expect(new TextDecoder().decode(picture.data.slice(0, 2))).toBe('BM');
  });

  it('writes the fonts of the drawing into an SVG', () => {
    const svg = sceneToSvg(compile('Section'), () => true);
    expect(svg).toContain('SECTION A-A');
    expect(svg).toMatch(/font-family="[^"]*Arial/);
  });

  it('says why another file cannot be shown', () => {
    expect(() => new SolidWorksDrawing(new Uint8Array(100))).toThrow('not a SolidWorks drawing');
    const part = readFileSync(join(root, 'demo', 'public', 'samples', 'nist-ftc-06.sldprt'));
    expect(() => new SolidWorksDrawing(part)).toThrow('part or assembly');
    expect(detectFormat({ name: 'PLATE.SLDDRW', data: new Uint8Array(file).buffer })).toBe('slddrw');
  });
});
