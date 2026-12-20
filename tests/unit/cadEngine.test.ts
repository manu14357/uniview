import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { Drawing, initSync } from '../../src/renderers/cad/engine/cad_engine.js';
import { sceneToSvg } from '../../src/renderers/cad/cadExport';
import { compileFirst, compileScene } from '../../src/renderers/cad/packScene';
import { dashArray, scenePolylines } from '../../src/renderers/cad/sceneShapes';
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
    // Plain Latin text is all strokes.
    expect(scene.labels).toEqual([]);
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
    // Every segment is there; the chord of an arc may come as several pieces.
    const pieces = all.reduce((n, line) => n + line.points.length / 2 - 1, 0);
    expect(pieces).toBeGreaterThanOrEqual(scene.segmentCount);
    expect(all.length).toBeLessThan(scene.segmentCount);
    const wall = scene.layerNames.indexOf('A-WALL');
    const withoutWalls = scenePolylines(scene, (layer) => layer !== wall);
    expect(withoutWalls.length).toBeLessThan(all.length);
  });

  it('keeps straight lines in one piece and puts every point of a circle on the circle', () => {
    const dxf = [
      '0', 'SECTION', '2', 'ENTITIES',
      '0', 'LINE', '8', 'LINES', '10', 0, '20', 0, '30', 0, '11', 300, '21', 0, '31', 0,
      '0', 'CIRCLE', '8', 'ROUND', '10', 150, '20', 120, '30', 0, '40', 100,
      '0', 'ENDSEC', '0', 'EOF',
    ].join('\n');
    const d = new Drawing(new TextEncoder().encode(dxf), true);
    const scene = compileScene(d, 'Model');
    d.free();
    const only = (name: string) => scenePolylines(scene, (layer) => scene.layerNames[layer] === name);
    const [line] = only('LINES');
    expect(line.points).toHaveLength(4);
    const [circle] = only('ROUND');
    // The scene has its own origin: find the centre from the line's start.
    const [cx, cy] = [line.points[0] + 150, line.points[1] + 120];
    for (let i = 0; i < circle.points.length; i += 2) {
      const radius = Math.hypot(circle.points[i] - cx, circle.points[i + 1] - cy);
      expect(Math.abs(radius - 100)).toBeLessThan(0.01);
    }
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

describe('CAD text the stroke font cannot draw', () => {
  const text = (value: string, x: number, y: number, height: number, extra: (string | number)[] = []) => [
    '0', 'TEXT', '8', 'NOTES', '10', x, '20', y, '30', 0, '40', height, '1', value, ...extra,
  ];
  const dxf = [
    '0', 'SECTION', '2', 'HEADER', '9', '$ACADVER', '1', 'AC1021', '0', 'ENDSEC',
    '0', 'SECTION', '2', 'ENTITIES',
    ...text('熱処理：真空焼き入れ', 0, 0, 5),
    ...text('%%p０．１', 0, 10, 3),
    // Fit text, stretched between (0,20) and (30,20).
    ...text('FIT', 0, 20, 2, ['72', 5, '11', 30, '21', 20, '31', 0]),
    '0', 'LINE', '8', '0', '10', 0, '20', 0, '30', 0, '11', 10, '21', 0, '31', 0,
    '0', 'ENDSEC', '0', 'EOF',
  ].join('\n');
  const compile = () => {
    const d = new Drawing(new TextEncoder().encode(dxf), true);
    const scene = compileScene(d, 'Model');
    d.free();
    return scene;
  };

  it('hands Japanese and full-width text over as labels, control codes decoded', () => {
    const scene = compile();
    expect(scene.labels.map((l) => l.t)).toEqual(['熱処理：真空焼き入れ', '±０．１']);
    const [first] = scene.labels;
    expect(first.h).toBe(5);
    expect(scene.layerNames[first.l]).toBe('NOTES');
    // Left-aligned on the insertion point, relative to the scene origin.
    expect(first.x - scene.labels[1].x).toBeCloseTo(0, 6);
    expect(scene.labels[1].y - first.y).toBeCloseTo(10, 6);
  });

  it('stretches fit text between its two points', () => {
    const scene = compile();
    const origin = scene.labels[0].x; // the scene x of drawing x = 0
    const notes = scene.layerNames.indexOf('NOTES');
    const xs = scenePolylines(scene, (layer) => layer === notes).flatMap((line) => line.points.filter((_, i) => i % 2 === 0));
    // The font leaves a little room before its F.
    expect(Math.min(...xs) - origin).toBeGreaterThanOrEqual(0);
    expect(Math.min(...xs) - origin).toBeLessThan(3);
    expect(Math.max(...xs) - origin).toBeCloseTo(30, 0);
  });

  describe('counts in the size of the drawing', () => {
    const open = (...entities: (string | number)[][]) =>
      new Drawing(
        new TextEncoder().encode(
          [...dxf.split('\n').slice(0, 10), '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF'].join('\n'),
        ),
        true,
      );
    /** Width and height, and the middle in the coordinates of the drawing. */
    const size = (drawing: Drawing) => {
      const scene = compileScene(drawing, 'Model');
      drawing.free();
      const [minX, minY, maxX, maxY] = scene.bounds;
      const { origin } = scene;
      return { width: maxX - minX, height: maxY - minY, x: origin[0] + (minX + maxX) / 2, y: origin[1] + (minY + maxY) / 2 };
    };
    const line = (x: number, y: number) => ['0', 'LINE', '8', '0', '10', 0, '20', 0, '30', 0, '11', x, '21', y, '31', 0];

    it('when there is nothing else, wherever it stands', () => {
      // Four characters, each as wide as the text is high; a little hangs below the line.
      for (const [x, y] of [[0, 0], [500_000, -300_000]]) {
        const it = size(open(text('図面番号', x, y, 5)));
        expect(it.width).toBeCloseTo(20, 1);
        expect(it.height).toBeGreaterThanOrEqual(5);
        expect(it.height).toBeLessThan(6);
        expect(it.x).toBeCloseTo(x + 10, 1);
        expect(Math.abs(it.y - y)).toBeLessThan(3);
      }
    });

    it('at the edge, and turned', () => {
      const flat = size(open(line(100, 50), text('図面番号', 95, 20, 5)));
      expect(flat.width).toBeCloseTo(115, 1);
      expect(flat.height).toBeCloseTo(50, 1);
      const upright = size(open(line(100, 50), text('図面番号', 50, 45, 5, ['50', 90])));
      expect(upright.width).toBeCloseTo(100, 1);
      expect(upright.height).toBeCloseTo(65, 1);
      // Right-aligned text reaches to the left of its point.
      const right = size(open(line(100, 50), text('図面番号', 0, 20, 5, ['72', 2, '11', 5, '21', 20, '31', 0])));
      expect(right.width).toBeCloseTo(115, 1);
    });

    it('and is not taken for an empty layout when a file is opened', () => {
      const drawing = open(text('図面番号', 0, 0, 5));
      const { layouts } = JSON.parse(drawing.info()) as CadDrawingInfo;
      expect(layouts.length).toBeGreaterThan(1);
      expect(compileFirst(drawing, layouts).layout).toBe('Model');
      drawing.free();
    });
  });

  it.each(['floor-plan.dwg', 'floor-plan.dxf'])('leaves the first view of %s as it was', (name) => {
    const drawing = new Drawing(sample(name), name.endsWith('dxf'));
    const { layouts } = JSON.parse(drawing.info()) as CadDrawingInfo;
    const scene = compileFirst(drawing, layouts);
    const compiled = drawing.compile('Model');
    expect(scene.layout).toBe('Model');
    expect(scene.bounds).toEqual([...compiled.bounds()]);
    compiled.free();
    drawing.free();
  });

  it('writes labels into the SVG export', () => {
    const svg = sceneToSvg(compile(), () => true);
    expect(svg).toContain('>熱処理：真空焼き入れ</text>');
    expect(svg).toContain('>±０．１</text>');
    expect(svgWithoutNotes(compile())).not.toContain('</text>');
  });

  const svgWithoutNotes = (scene: ReturnType<typeof compile>) => {
    const notes = scene.layerNames.indexOf('NOTES');
    return sceneToSvg(scene, (layer) => layer !== notes);
  };
});
