import { describe, expect, it } from 'vitest';
import { getDocument, OPS } from 'pdfjs-dist/legacy/build/pdf.mjs';
import { AsciiWriter } from '../../src/renderers/cad/pdf/asciiWriter';
import { traceAlpha, type GlyphOutline } from '../../src/renderers/cad/pdf/glyphOutline';
import { PdfFile } from '../../src/renderers/cad/pdf/pdfFile';
import { addPicture, packRows } from '../../src/renderers/cad/pdf/pdfImage';
import { PdfFonts } from '../../src/renderers/cad/pdf/pdfFonts';
import { PdfPage } from '../../src/renderers/cad/pdf/pdfPage';
import { simplifyLine } from '../../src/renderers/cad/pdf/simplify';
import { sceneToSvg } from '../../src/renderers/cad/cadExport';
import { sceneToPdf } from '../../src/renderers/cad/pdf/scenePdf';
import { exportArea } from '../../src/renderers/cad/sceneShapes';
import {
  PATTERN_ROW,
  SEGMENT_STRIDE,
  VERTEX_STRIDE,
  type CadLabel,
  type CadScene,
} from '../../src/renderers/cad/protocol';

type Rgba = [number, number, number, number];
interface Segment {
  line: [number, number, number, number];
  color?: Rgba;
  layer?: number;
  pattern?: number;
  weight?: number;
  dash?: [number, number];
}
interface Vertex {
  at: [number, number];
  color?: Rgba;
  layer?: number;
}

const BLACK: Rgba = [0, 0, 0, 255];

function vertices(list: Vertex[]): ArrayBuffer {
  const view = new DataView(new ArrayBuffer(list.length * VERTEX_STRIDE));
  list.forEach(({ at, color = BLACK, layer = 0 }, i) => {
    const byte = i * VERTEX_STRIDE;
    at.forEach((v, k) => view.setFloat32(byte + k * 4, v, true));
    color.forEach((v, k) => view.setUint8(byte + 8 + k, v));
    view.setUint16(byte + 12, layer, true);
  });
  return view.buffer;
}

function makeScene(parts: {
  bounds?: CadScene['bounds'];
  paper?: CadScene['paper'];
  segments?: Segment[];
  fills?: Vertex[];
  points?: Vertex[];
  labels?: CadLabel[];
  patterns?: number[][];
}): CadScene {
  const segments = parts.segments ?? [];
  const view = new DataView(new ArrayBuffer(segments.length * SEGMENT_STRIDE));
  segments.forEach(({ line, color = BLACK, layer = 0, pattern = 0, weight = 0, dash = [0, 0] }, i) => {
    const byte = i * SEGMENT_STRIDE;
    [...line, ...dash].forEach((v, k) => view.setFloat32(byte + k * 4, v, true));
    color.forEach((v, k) => view.setUint8(byte + 24 + k, v));
    view.setUint16(byte + 28, layer, true);
    view.setUint16(byte + 30, pattern, true);
    view.setUint8(byte + 33, weight);
  });
  const patterns = new Float32Array((parts.patterns?.length ?? 0) * PATTERN_ROW);
  parts.patterns?.forEach((elements, row) => {
    const period = elements.reduce((sum, v) => sum + Math.abs(v), 0);
    patterns.set([elements.length, period, ...elements], row * PATTERN_ROW);
  });
  return {
    layout: 'Sheet 1',
    origin: [0, 0],
    bounds: parts.bounds ?? [0, 0, 404, 281],
    paper: parts.paper ?? null,
    segments: view.buffer,
    segmentCount: segments.length,
    points: vertices(parts.points ?? []),
    pointCount: parts.points?.length ?? 0,
    fills: vertices(parts.fills ?? []),
    fillCount: parts.fills?.length ?? 0,
    patterns,
    patternCount: parts.patterns?.length ?? 0,
    labels: parts.labels ?? [],
    pictures: [],
    layerNames: ['0', 'NOTES'],
    notes: [],
    stats: { strokes: 0, fills: 0, skipped: 0, truncated: false },
    compileMs: 0,
  };
}

const label = (t: string, extra: Partial<CadLabel> = {}): CadLabel => ({
  t, x: 100, y: 100, ax: [1, 0], ay: [0, 1], h: 5, w: 1, ha: 0, va: 0, ob: 0, bk: false, ud: false,
  c: [0, 0, 0], a7: true, op: 1, l: 1, ...extra,
});

/** Every character a box of its own width. */
const box = (text: string): GlyphOutline => ({
  advance: 1000 * text.length,
  loops: text.trim() ? [[100, 0, 900, 0, 900, 800, 100, 800]] : [],
});

const noPicture = () => {
  throw new Error('no picture expected');
};
const toPdf = (scene: CadScene, visible = (_layer: number) => true) =>
  sceneToPdf(scene, visible, { picture: noPicture, glyphs: box });

async function open(pdf: Blob) {
  const data = new Uint8Array(await pdf.arrayBuffer());
  const task = getDocument({ data, verbosity: 0, useSystemFonts: false });
  const document = await task.promise;
  return { document, page: await document.getPage(1) };
}

/** The packed page description, unpacked. */
async function content(pdf: Blob): Promise<string> {
  const bytes = new Uint8Array(await pdf.arrayBuffer());
  const text = new TextDecoder('latin1').decode(bytes);
  const object = Number(/\/Contents (\d+) 0 R/.exec(text)![1]);
  const start = text.indexOf('stream\n', text.indexOf(`\n${object} 0 obj\n`)) + 7;
  const length = Number(/\/Length (\d+)/.exec(text.slice(text.indexOf(`\n${object} 0 obj\n`)))![1]);
  const packed = new Blob([bytes.slice(start, start + length)]);
  return new Response(packed.stream().pipeThrough(new DecompressionStream('deflate'))).text();
}

/** Area of a closed line; the sign says which way it turns. */
function area(loop: number[]): number {
  let sum = 0;
  for (let i = 0; i < loop.length; i += 2) {
    const j = (i + 2) % loop.length;
    sum += loop[i] * loop[j + 1] - loop[j] * loop[i + 1];
  }
  return sum / 2;
}

describe('PDF file', () => {
  it('lists every object at the place where it starts', async () => {
    const pdf = await toPdf(makeScene({ segments: [{ line: [0, 0, 10, 10] }], labels: [label('漢字')] }));
    const text = new TextDecoder('latin1').decode(await pdf.arrayBuffer());
    expect(text.startsWith('%PDF-1.7\n')).toBe(true);
    const table = Number(/startxref\n(\d+)\n%%EOF\n$/.exec(text)![1]);
    const rows = text.slice(table).split('\n');
    expect(rows[0]).toBe('xref');
    const count = Number(rows[1].split(' ')[1]);
    for (let id = 1; id < count; id++) {
      const row = rows[2 + id];
      expect(row).toHaveLength(19);
      expect(text.slice(Number(row.slice(0, 10))).startsWith(`${id} 0 obj\n`)).toBe(true);
    }
  });

  it('keeps titles of any language', async () => {
    const file = new PdfFile();
    const pages = file.reserve();
    const page = await new PdfPage(100, 50).finish(file, pages, new PdfFonts(box));
    file.set(pages, `<< /Type /Pages /Kids [${page} 0 R] /Count 1 >>`);
    const root = file.add(`<< /Type /Catalog /Pages ${pages} 0 R >>`);
    const title = 'Plan (é) 図面 😀 \\';
    const { document, page: opened } = await open(file.finish(root, { title, created: new Date(Date.UTC(2026, 0, 2)) }));
    const { info } = (await document.getMetadata()) as unknown as { info: Record<string, string> };
    expect(info.Title).toBe(title);
    expect(info.CreationDate).toBe('D:20260102000000Z');
    expect(opened.view).toEqual([0, 0, 100, 50]);
  });
});

describe('AsciiWriter', () => {
  it('writes whole numbers of any size, across the ends of its blocks', async () => {
    const writer = new AsciiWriter();
    const numbers = [0, -0, 5, -7, 10, 99, 100, -1000, 123456789012, Number.MAX_SAFE_INTEGER, -Number.MAX_SAFE_INTEGER];
    const round = numbers.map((n) => `${n} `).join('') + 'l\n';
    for (let i = 0; i < 2000; i++) {
      for (const n of numbers) writer.number(n);
      writer.text('l\n');
    }
    const long = 'x'.repeat(200_000);
    writer.text(long);
    const text = await writer.blob().text();
    expect(text.slice(0, round.length)).toBe(round);
    expect(text === round.repeat(2000) + long).toBe(true);
  });
});

describe('PDF of a drawing', () => {
  it('turns the A3 page to suit the drawing', async () => {
    const wide = await open(await toPdf(makeScene({ bounds: [0, 0, 200, 100] })));
    expect(wide.page.view.map(Math.round)).toEqual([0, 0, 1191, 842]);
    const tall = await open(await toPdf(makeScene({ bounds: [0, 0, 100, 200] })));
    expect(tall.page.view.map(Math.round)).toEqual([0, 0, 842, 1191]);
  });

  it('cuts off what is beyond a paper sheet, but nothing of model space', async () => {
    const segments: Segment[] = [{ line: [-50, 0, 500, 0] }];
    expect(await content(await toPdf(makeScene({ segments })))).not.toContain(' W n');
    expect(await content(await toPdf(makeScene({ segments, paper: [0, 0, 404, 281] })))).toMatch(/^\d+ \d+ \d+ \d+ re W n$/m);
  });

  it('joins lines that look the same, and writes a setting only when it changes', async () => {
    const text = await content(
      await toPdf(
        makeScene({
          segments: [
            { line: [0, 0, 10, 0] },
            { line: [10, 0, 10, 10] },
            { line: [50, 50, 60, 60] },
            { line: [0, 0, 10, 0], color: [255, 0, 0, 255], weight: 50 },
          ],
        }),
      ),
    );
    expect(text.match(/^S$/gm)).toHaveLength(2);
    expect(text.match(/ m$/gm)).toHaveLength(3);
    expect(text).toContain('0 0 0 RG');
    expect(text).toContain('1 0 0 RG');
    // 0.1 mm and 0.5 mm in hundredths of a point.
    expect(text).toContain('\n28 w\n');
    expect(text).toContain('\n142 w\n');
    // 404 mm wide between margins of 8 mm: the scale is 1.
    const start = Math.round((8 * 7200) / 25.4);
    expect(text).toContain(`\n${start} ${start} m\n`);
  });

  it('splits very long paths', async () => {
    const segments = Array.from({ length: 3000 }, (_, i): Segment => ({ line: [i % 400, 0, i % 400, 100] }));
    const text = await content(await toPdf(makeScene({ segments })));
    expect(text.match(/^S$/gm)).toHaveLength(2);
    expect(text.match(/ m$/gm)).toHaveLength(3000);
  });

  it('draws dashes, and a pattern with gaps too fine to see as a solid line', async () => {
    const scene = makeScene({
      patterns: [[10, -5, 0, -5], [8, -0.1]],
      segments: [
        { line: [0, 0, 100, 0], pattern: 1, dash: [-3, 97] },
        { line: [0, 9, 100, 9], pattern: 2, dash: [0, 100] },
      ],
    });
    const text = await content(await toPdf(scene));
    const mm = 7200 / 25.4;
    const dash = /\[(\d+) (\d+) (\d+) (\d+)\] (\d+) d/.exec(text)!.slice(1).map(Number);
    expect(dash[0] / mm).toBeCloseTo(10, 2);
    expect(dash[1] / mm).toBeCloseTo(5, 2);
    // A dot has a little length, the pattern starts 3 mm before its end.
    expect(dash[2]).toBeGreaterThan(0);
    expect(dash[4] / mm).toBeCloseTo(17, 1);
    expect(text.match(/\] \d+ d/g)).toHaveLength(2);
    expect(text).toContain('[] 0 d');
  });

  it('keeps see-through lines and areas see-through', async () => {
    const half: Rgba = [0, 0, 255, 128];
    const pdf = await toPdf(
      makeScene({
        fills: [{ at: [0, 0], color: half }, { at: [10, 0], color: half }, { at: [0, 10], color: half }],
        segments: [{ line: [0, 0, 10, 10] }],
      }),
    );
    const text = await content(pdf);
    expect(text.indexOf('/A128 gs')).toBeLessThan(text.indexOf(' l h'));
    expect(text.indexOf('/A255 gs')).toBeGreaterThan(text.indexOf(' l h'));
    const raw = new TextDecoder('latin1').decode(await pdf.arrayBuffer());
    expect(raw).toContain('/A128 << /CA 0.50196 /ca 0.50196 >>');
    expect(raw).toContain('/A255 << /CA 1 /ca 1 >>');
  });

  it('writes all triangles turning the same way, so that shared edges leave no seam', async () => {
    const corners: [number, number][] = [[0, 0], [10, 0], [10, 10], [0, 0], [0, 10], [10, 10]];
    const text = await content(await toPdf(makeScene({ fills: corners.map((at) => ({ at })) })));
    const triangles = [...text.matchAll(/^(\d+) (\d+) m\n(\d+) (\d+) l\n(\d+) (\d+) l h$/gm)].map((m) => m.slice(1).map(Number));
    expect(triangles).toHaveLength(2);
    for (const triangle of triangles) expect(area(triangle)).toBeGreaterThan(0);
    expect(text.match(/^f$/gm)).toHaveLength(1);
  });

  it('draws point objects as dots and leaves out hidden layers', async () => {
    const scene = makeScene({
      points: [{ at: [5, 5] }, { at: [6, 6], layer: 1 }],
      segments: [{ line: [0, 0, 1, 1], layer: 1 }],
      fills: [{ at: [0, 0], layer: 1 }, { at: [1, 0], layer: 1 }, { at: [0, 1], layer: 1 }],
      labels: [label('図')],
    });
    const text = await content(await toPdf(scene, (layer) => layer === 0));
    expect(text.match(/^(\d+ \d+ )m\n\1l$/gm)).toHaveLength(1);
    expect(text).not.toContain(' l h');
    expect(text).not.toContain('BT');
  });

  it('writes an empty drawing and one without a size as a blank page', async () => {
    for (const bounds of [[0, 0, 0, 0], [5, 5, 5, 5], [0, 0, 100, 0]] as CadScene['bounds'][]) {
      const { page } = await open(await toPdf(makeScene({ bounds })));
      expect((await page.getOperatorList()).fnArray).not.toContain(OPS.stroke);
    }
  });

  it('writes numbers pdf.js reads back, far from the origin too', async () => {
    const scene = makeScene({ bounds: [-1e6, -1e6, 1e6, 1e6], segments: [{ line: [-1e6, -1e6, 1e6, 1e6], weight: 211 }] });
    const text = await content(await toPdf(scene));
    expect(text).not.toMatch(/NaN|Infinity|undefined|\de[+-]?\d/);
    const { page } = await open(await toPdf(scene));
    expect((await page.getOperatorList()).fnArray).toContain(OPS.constructPath);
  });
});

describe('drawings of unusual sizes', () => {
  const area = (bounds: CadScene['bounds']) => exportArea(makeScene({ bounds }));

  it('gives a single line or point some room, and leaves others as they are', () => {
    expect(area([0, 0, 100, 60])).toEqual([0, 0, 100, 60]);
    expect(area([0, 5, 100, 5])).toEqual([0, 4.5, 100, 5.5]);
    expect(area([3, 0, 3, 100])).toEqual([2.5, 0, 3.5, 100]);
    expect(area([0, 0, 0, 0])).toEqual([-0.5, -0.5, 0.5, 0.5]);
    const [left, , right] = area([6e8, 6e8, 6e8, 6e8]);
    expect(right - left).toBe(600);
    expect(area([NaN, 0, Infinity, 1])).toEqual([0, 0, 1, 1]);
  });

  it('puts a point in the middle of the page', async () => {
    const at = [1234.5678, 98.7654] as [number, number];
    const [x, y] = at.map(Math.fround);
    const text = await content(await toPdf(makeScene({ bounds: [...at, ...at], points: [{ at: [x, y] }] })));
    expect(text).toMatch(/\n595\d\d 420\d\d m\n/);
  });

  it('shows a single line in an SVG', () => {
    const svg = sceneToSvg(makeScene({ bounds: [0, 0, 100, 0], segments: [{ line: [0, 0, 100, 0] }] }), () => true);
    expect(svg).toContain('width="100" height="1"');
  });

  it('leaves out shapes whose coordinates are no numbers', async () => {
    const scene = makeScene({
      bounds: [NaN, NaN, NaN, NaN],
      segments: [{ line: [0, 0, 1, 1] }, { line: [1, 1, Infinity, 1] }, { line: [NaN, 0, 1, 1] }, { line: [0, 1, 1, 0] }],
      points: [{ at: [NaN, 1] }],
      fills: [{ at: [0, 0] }, { at: [1, 0] }, { at: [0, Infinity] }],
    });
    const text = await content(await toPdf(scene));
    expect(text.match(/ m\n/g)).toHaveLength(2);
    expect(text).not.toContain('\0');
    expect(sceneToSvg(scene, () => true)).not.toMatch(/NaN|Infinity/);
  });

  it('writes no characters into an SVG that make it unreadable', () => {
    const svg = sceneToSvg(makeScene({ labels: [label('漢\u0001\u001f\ufffe<&😀')] }), () => true);
    expect(svg).toContain('>漢&lt;&amp;😀</text>');
  });
});

describe('text in the PDF', () => {
  it('can be searched and copied, in any language', async () => {
    const texts = ['熱処理：真空焼き入れ', 'Ａ４ 😀', 'か\u3099き'];
    const labels = texts.map((t, i) => label(t, { y: 100 + i * 20 }));
    const { page } = await open(await toPdf(makeScene({ labels })));
    const { items } = await page.getTextContent();
    const found = items.map((item) => ('str' in item ? item.str : '')).join('').normalize();
    for (const text of texts) expect(found).toContain(text.normalize());
  });

  it('says what it reads as, in reading order also from right to left', async () => {
    const text = await content(await toPdf(makeScene({ labels: [label('قياس')] })));
    expect(text).toContain('/ActualText <FEFF0642064a06270633>');
  });

  it('stands where the label stands, at its size', async () => {
    const { page } = await open(await toPdf(makeScene({ labels: [label('図', { ax: [0, 1], ay: [-1, 0] })] })));
    const { items } = await page.getTextContent();
    const { transform } = items.find((item) => 'str' in item && item.str === '図') as { transform: number[] };
    const mm = 72 / 25.4;
    expect(transform[4]).toBeCloseTo(108 * mm, 1);
    expect(transform[5]).toBeCloseTo(108 * mm, 1);
    // Turned a quarter: the text runs up the page.
    expect(transform[0]).toBeCloseTo(0, 4);
    expect(transform[1]).toBeGreaterThan(0);
    expect(transform[2]).toBeLessThan(0);
  });

  it('uses more fonts when one is full', async () => {
    const text = Array.from({ length: 300 }, (_, i) => String.fromCharCode(0x4e00 + i)).join('');
    // Small enough to stay on the page: pdf.js leaves out what is beyond it.
    const small = { x: 10, h: 1 };
    const pdf = await toPdf(makeScene({ labels: [label(text, small), label(text, { ...small, y: 50 })] }));
    const raw = new TextDecoder('latin1').decode(await pdf.arrayBuffer());
    expect(raw.match(/\/Subtype \/Type3/g)).toHaveLength(2);
    const { page } = await open(pdf);
    const { items } = await page.getTextContent();
    const found = items.map((item) => ('str' in item ? item.str : '')).join('');
    expect(found.split(text)).toHaveLength(3);
  });

  it('reads the shape of a character once, and joined scripts in one piece', () => {
    const asked: string[] = [];
    const fonts = new PdfFonts((text) => {
      asked.push(text);
      return box(text);
    });
    const encode = (t: string) => fonts.encode({ t } as CadLabel);
    expect(encode('図図面')).toEqual([{ font: 0, codes: '010102' }]);
    encode('قياس');
    expect(asked).toEqual(['図', '面', 'قياس']);
    expect(encode('')).toEqual([]);
  });
});

describe('outlines of characters', () => {
  const picture = (rows: string[]) => ({
    alpha: Uint8Array.from(rows.join(''), (ch) => (ch === '#' ? 255 : 0)),
    width: rows[0].length,
    height: rows.length,
  });
  const trace = (rows: string[]) => {
    const { alpha, width, height } = picture(rows);
    return traceAlpha(alpha, width, height);
  };

  it('goes around an area, with its holes turning the other way', () => {
    const loops = trace(['#####', '#####', '##.##', '#####', '#####']);
    expect(loops).toHaveLength(2);
    const areas = loops.map(area).sort((a, b) => Math.abs(b) - Math.abs(a));
    expect(Math.sign(areas[0])).toBe(-Math.sign(areas[1]));
    expect(Math.abs(areas[0])).toBeCloseTo(24.5, 0);
    expect(Math.abs(areas[1])).toBeLessThan(1);
  });

  it('closes lines at the border, and keeps areas that touch at a corner apart', () => {
    for (const loops of [trace(['#.', '.#']), trace(['.#', '#.'])]) {
      expect(loops).toHaveLength(2);
      for (const loop of loops) expect(Math.abs(area(loop))).toBeCloseTo(0.5, 1);
    }
  });

  it('places an edge by how much a pixel is covered', () => {
    const [loop] = traceAlpha(Uint8Array.from([255, 255, 191, 255, 255, 191, 255, 255, 191]), 3, 3);
    expect(Math.max(...loop.filter((_, i) => i % 2 === 0))).toBeCloseTo(2.33, 1);
  });

  it('finds nothing in an empty picture', () => {
    expect(trace(['...', '...'])).toEqual([]);
    expect(traceAlpha(new Uint8Array(0), 0, 0)).toEqual([]);
  });
});

describe('simplifyLine', () => {
  const off = ([x, y]: number[], line: readonly number[]) => {
    let nearest = Infinity;
    for (let i = 0; i + 3 < line.length; i += 2) {
      const [ax, ay, bx, by] = line.slice(i, i + 4);
      const length = (bx - ax) ** 2 + (by - ay) ** 2;
      const along = length ? Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / length)) : 0;
      nearest = Math.min(nearest, Math.hypot(x - ax - along * (bx - ax), y - ay - along * (by - ay)));
    }
    return nearest;
  };

  it('leaves out points on the line and keeps its corners and ends', () => {
    expect(simplifyLine([0, 0, 1, 0, 2, 0.01, 3, 0, 3, 3, 3, 4], 0.1)).toEqual([0, 0, 3, 0, 3, 4]);
    expect(simplifyLine([1, 2, 3, 4], 5)).toEqual([1, 2, 3, 4]);
    expect(simplifyLine([1, 2], 5)).toEqual([1, 2]);
  });

  it('keeps a line that turns back on itself, or ends where it starts', () => {
    expect(simplifyLine([0, 0, 10, 0, 5, 0], 0.1)).toEqual([0, 0, 10, 0, 5, 0]);
    expect(simplifyLine([0, 0, 10, 0, 10, 10, 0, 10, 0, 0], 0.1)).toHaveLength(10);
    expect(simplifyLine([4, 4, 4, 4, 4, 4], 0.1)).toEqual([4, 4, 4, 4]);
  });

  it('moves a curve by no more than asked, however long it is', () => {
    const spiral = Array.from({ length: 100_000 }, (_, i) => {
      const turn = (i >> 1) / 500;
      return turn * (i % 2 ? Math.sin(turn) : Math.cos(turn));
    });
    const simple = simplifyLine(spiral, 0.05);
    expect(simple.length).toBeLessThan(spiral.length / 10);
    for (let i = 0; i < spiral.length; i += 998) expect(off([spiral[i], spiral[i + 1]], simple)).toBeLessThanOrEqual(0.0501);
  });
});

describe('pictures in the PDF', () => {
  it('come back from a reader as they were', async () => {
    // Higher than a strip, so that one has to follow on the other.
    const [width, height] = [5, 600];
    const pixel = (x: number, y: number) => [(x * 50 + y) & 255, (y * 3) & 255, x * 9, 255];
    const getImageData = (_x: number, top: number, w: number, h: number) => ({
      data: Uint8ClampedArray.from({ length: w * h * 4 }, (_, i) => pixel((i >> 2) % w, top + Math.floor((i >> 2) / w))[i % 4]),
    });
    const canvas = { width, height, getContext: () => ({ getImageData }) } as unknown as HTMLCanvasElement;
    const file = new PdfFile();
    const pages = file.reserve();
    const sheet = new PdfPage(100, 100);
    sheet.image(await addPicture(file, canvas), 0, 0, 5000, 5000);
    const page = await sheet.finish(file, pages, new PdfFonts(box));
    file.set(pages, `<< /Type /Pages /Kids [${page} 0 R] /Count 1 >>`);
    const root = file.add(`<< /Type /Catalog /Pages ${pages} 0 R >>`);
    const { page: opened } = await open(file.finish(root, { title: '', created: new Date(0) }));
    const { fnArray, argsArray } = await opened.getOperatorList();
    const name = argsArray[fnArray.indexOf(OPS.paintImageXObject)][0] as string;
    const image = await new Promise<{ width: number; height: number; data: Uint8ClampedArray }>((done) => opened.objs.get(name, done));
    expect([image.width, image.height]).toEqual([width, height]);
    const channels = image.data.length / (width * height);
    for (const [x, y] of [[0, 0], [4, 255], [0, 256], [3, 599]]) {
      const at = (y * width + x) * channels;
      expect([...image.data.slice(at, at + 3)]).toEqual(pixel(x, y).slice(0, 3));
    }
  });

  it('writes each row as the difference to the one above, also across strips', () => {
    const above = new Uint8Array(6);
    const first = packRows(new Uint8ClampedArray([1, 2, 3, 255, 4, 5, 6, 255]), 2, above);
    expect([...first]).toEqual([2, 1, 2, 3, 4, 5, 6]);
    const second = packRows(new Uint8ClampedArray([1, 2, 3, 255, 4, 5, 5, 255, 0, 2, 3, 255, 4, 5, 6, 255]), 2, above);
    expect([...second]).toEqual([2, 0, 0, 0, 0, 0, 255, 2, 255, 0, 0, 0, 0, 1]);
  });
});
