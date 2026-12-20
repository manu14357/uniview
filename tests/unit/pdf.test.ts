import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync } from '../../src/renderers/pdf/engine/pdf.js';
import { pdfMethods, warmUp } from '../../src/renderers/pdf/pdfMethods';

const root = join(import.meta.dirname, '..', '..');

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'pdf', 'engine', 'pdf_bg.wasm')) });
});

const buffer = (bytes: Uint8Array) => bytes.slice().buffer as ArrayBuffer;
const brief = () => buffer(readFileSync(join(root, 'demo', 'public', 'samples', 'product-brief.pdf')));

/** A file with the given objects and no table of them, which the engine has to find by itself. */
const pdf = (...objects: string[]) =>
  buffer(
    new TextEncoder().encode(
      `%PDF-1.7\n${objects.map((object, i) => `${i + 1} 0 obj\n${object}\nendobj\n`).join('')}trailer\n<< /Root 1 0 R >>\n%%EOF`,
    ),
  );
const stream = (content: string) => `<< /Length ${content.length} >>\nstream\n${content}\nendstream`;
const onePage = (content: string, page = '') =>
  pdf(
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 150] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> ${page} >>`,
    stream(content),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Differences [1 /fi] >> >>',
  );

function pixel(pixels: Uint8ClampedArray, width: number, x: number, y: number) {
  return [...pixels.subarray((y * width + x) * 4, (y * width + x) * 4 + 4)];
}

describe('PDF engine', () => {
  it('opens a document with its pages, title and links', () => {
    const id = 7;
    const { pages } = pdfMethods.open(id, brief(), '');
    expect(pages).toHaveLength(8);
    expect(pages[0].width).toBeCloseTo((595.28 * 96) / 72, 0);
    const links = pages.flatMap((_, page) => pdfMethods.links(id, page));
    expect(links.some((link) => link.url?.startsWith('https://'))).toBe(true);
    const text = pdfMethods.text(id, 0).runs.map((run) => run.text).join('');
    expect(text.length).toBeGreaterThan(100);
    pdfMethods.close(id);
    expect(() => pdfMethods.text(id, 0)).toThrow(/^\[closed\]/);
  });

  it('draws the asked part at the asked scale on white', () => {
    const id = 1;
    pdfMethods.open(id, onePage('1 0 0 rg 75 0 75 150 re f'), '');
    const whole = pdfMethods.draw(id, 0, { scale: 1, left: 0, top: 0 }, 400, 200);
    expect(whole).toHaveLength(400 * 200 * 4);
    expect(pixel(whole, 400, 50, 100)).toEqual([255, 255, 255, 255]);
    expect(pixel(whole, 400, 150, 100)).toEqual([255, 0, 0, 255]);
    const part = pdfMethods.draw(id, 0, { scale: 2, left: 190, top: 100 }, 20, 10);
    expect(pixel(part, 20, 5, 5)).toEqual([255, 255, 255, 255]);
    expect(pixel(part, 20, 15, 5)).toEqual([255, 0, 0, 255]);
    pdfMethods.close(id);
  });

  it('places text in CSS pixels and takes ligatures apart', () => {
    const id = 1;
    pdfMethods.open(id, onePage('BT /F1 12 Tf 30 75 Td (of\\001ce) Tj 0 -20 Td (end) Tj ET'), '');
    const { runs } = pdfMethods.text(id, 0);
    expect(runs.map((run) => run.text)).toEqual(['office\n', 'end\n']);
    expect(runs[0].x).toBeCloseTo(40, 1);
    expect(runs[0].height).toBeCloseTo(16, 1);
    expect(runs[0].angle).toBeUndefined();
    pdfMethods.close(id);
  });

  it('refuses what it cannot open with a code', () => {
    const refusal = (data: ArrayBuffer) => {
      try {
        pdfMethods.open(1, data, '');
      } catch (error) {
        return String(error);
      }
      return 'opened';
    };
    expect(refusal(new ArrayBuffer(0))).toMatch(/^\[damaged\]/);
    expect(refusal(buffer(new TextEncoder().encode('PK\u0003\u0004 not a pdf')))).toMatch(/^\[damaged\]/);
    expect(refusal(pdf('<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [] /Count 0 >>'))).toMatch(
      /^\[(empty|damaged)\]/,
    );
  });

  it('warms up without leaving anything open', () => {
    expect(() => {
      warmUp(0);
      warmUp(1);
    }).not.toThrow();
  });
});
