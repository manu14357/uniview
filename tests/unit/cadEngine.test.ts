import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { Drawing, initSync } from '../../src/renderers/cad/engine/cad_engine.js';
import { dashArray, scenePolylines, sceneToSvg } from '../../src/renderers/cad/cadExport';
import { compileScene } from '../../src/renderers/cad/packScene';
import { PATTERN_ROW, SEGMENT_STRIDE, type CadDrawingInfo } from '../../src/renderers/cad/protocol';

const root = join(import.meta.dirname, '..', '..');
const sample = (name: string) => readFileSync(join(root, 'demo', 'public', 'samples', name));

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'cad', 'engine', 'cad_engine_bg.wasm')) });
});

describe.each([
  ['floor-plan.dwg', false],
  ['floor-plan.dxf', true],
])('CAD engine with %s', (file, isDxf) => {
  it('reads the drawing information', () => {
    const drawing = new Drawing(sample(file), isDxf);
    const info = JSON.parse(drawing.info()) as CadDrawingInfo;
    expect(info.version).toBe('AC1032');
    expect(info.layouts[0]).toBe('Model');
    expect(info.layers.map((l) => l.name)).toEqual(
      expect.arrayContaining(['A-WALL', 'A-DOOR', 'A-GRID', 'A-DIMS', 'A-FURN']),
    );
    expect(info.layers.find((l) => l.name === 'A-DOOR')?.color).toBe('#00ff00');
    drawing.free();
  });

  it('compiles model space into packed buffers', () => {
    const drawing = new Drawing(sample(file), isDxf);
    const scene = compileScene(drawing, 'Model');
    drawing.free();
    expect(scene.segmentCount).toBeGreaterThan(1000);
    expect(scene.segments.byteLength).toBe(scene.segmentCount * SEGMENT_STRIDE);
    expect(scene.fillCount).toBeGreaterThan(0); // column hatches
    expect(scene.paper).toBeNull();
    expect(scene.stats.skipped).toBe(0);
    expect(scene.layerNames).toContain('A-WALL');
    // The grid uses the dashed CENTER linetype.
    expect(scene.patternCount).toBeGreaterThan(0);
    const [minX, minY, maxX, maxY] = scene.bounds;
    expect(maxX - minX).toBeGreaterThan(9000);
    expect(maxY - minY).toBeGreaterThan(6600);
  });
});

describe('CAD export', () => {
  const drawing = () => new Drawing(sample('floor-plan.dxf'), true);

  it('joins segments into polylines and leaves out hidden layers', () => {
    const d = drawing();
    const scene = compileScene(d, 'Model');
    d.free();
    const all = scenePolylines(scene, () => true);
    const segments = all.reduce((n, line) => n + line.points.length / 2 - 1, 0);
    expect(segments).toBe(scene.segmentCount);
    expect(all.length).toBeLessThan(scene.segmentCount);
    const wall = scene.layerNames.indexOf('A-WALL');
    const withoutWalls = scenePolylines(scene, (layer) => layer !== wall);
    expect(withoutWalls.length).toBeLessThan(all.length);
  });

  it('turns patterns into dash arrays that start with a dash', () => {
    const d = drawing();
    const scene = compileScene(d, 'Model');
    d.free();
    const dashed = scenePolylines(scene, () => true).find((line) => line.pattern > 0);
    expect(dashed).toBeDefined();
    const dash = dashArray(scene, dashed!)!;
    expect(dash.array.length % 2).toBe(0);
    expect(dash.array.every((v) => v >= 0)).toBe(true);
    const period = scene.patterns[(dashed!.pattern - 1) * PATTERN_ROW + 1];
    expect(dash.array.reduce((a, b) => a + b, 0)).toBeCloseTo(period * dashed!.stretch, 3);
  });

  it('writes a vector SVG with a white page and no adaptive white ink', () => {
    const d = drawing();
    const scene = compileScene(d, 'Model');
    d.free();
    const svg = sceneToSvg(scene, () => true);
    expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg"')).toBe(true);
    expect(svg).toContain('stroke-dasharray');
    expect(svg).not.toMatch(/stroke="#ffffff"/i);
    expect((svg.match(/<(polyline|path|line)\b/g) ?? []).length).toBeGreaterThan(50);
  });
});
