import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { detectFormat, formatFromBytes, unsupportedReason } from '../../src/core/formats';
import { initSync } from '../../src/renderers/image/engine/tiff.js';
import { viewBoxSize, withNamespace } from '../../src/renderers/image/picture';
import { shrinkFor } from '../../src/renderers/image/protocol';
import { tiffReader } from '../../src/renderers/image/tiffReader';
import { covers, pieceAround, visibleArea } from '../../src/renderers/image/viewArea';

const raw = (...values: number[]) => new Uint8Array(values).buffer;

/** A gray page of 4 × 2 pixels without compression. */
function smallTiff(values = [0, 50, 100, 150, 200, 250, 25, 75]): ArrayBuffer {
  const entry = (tag: number, value: number) => [tag & 255, tag >> 8, 4, 0, 1, 0, 0, 0, value, 0, 0, 0];
  const tags = [entry(256, 4), entry(257, 2), entry(258, 8), entry(259, 1), entry(262, 1), entry(273, 98), entry(279, 8)];
  return raw(73, 73, 42, 0, 8, 0, 0, 0, tags.length, 0, ...tags.flat(), 0, 0, 0, 0, ...values);
}

beforeAll(() => {
  const engine = join(import.meta.dirname, '..', '..', 'src', 'renderers', 'image', 'engine', 'tiff_bg.wasm');
  initSync({ module: readFileSync(engine) });
});

describe('TIFF engine', () => {
  it('describes a file and draws its first page', () => {
    const { info, picture } = tiffReader.open(1, smallTiff(), 1000);
    expect(info).toEqual({ title: '', author: '', pages: [{ width: 4, height: 2, aspect: 1 }] });
    expect(picture).toMatchObject({ width: 4, height: 2, shrink: 1, damaged: false });
    expect([...picture.rgba.slice(0, 8)]).toEqual([0, 0, 0, 255, 50, 50, 50, 255]);
    tiffReader.close(1);
  });

  it('draws a large page smaller first, and pieces of it on demand', () => {
    const { picture } = tiffReader.open(1, smallTiff(), 2);
    expect(picture).toMatchObject({ width: 2, height: 1, shrink: 2 });
    expect([picture.rgba[0], picture.rgba[4]]).toEqual([125, 88]);
    const piece = tiffReader.draw(1, 0, { x: 2, y: 1, width: 2, height: 1 }, 1);
    expect([piece.width, piece.height, piece.rgba[0], piece.rgba[4]]).toEqual([2, 1, 25, 75]);
    tiffReader.close(1);
  });

  it('refuses what is no image, and leaves nothing open', () => {
    expect(() => tiffReader.open(1, new ArrayBuffer(0), 10)).toThrow(/^\[empty\]/);
    expect(() => tiffReader.open(1, raw(1, 2, 3), 10)).toThrow(/^\[damaged\]/);
    expect(() => tiffReader.draw(1, 0, { x: 0, y: 0, width: 1, height: 1 }, 1)).toThrow('closed');
  });
});

describe('shrinkFor', () => {
  it('keeps the page under the limit', () => {
    expect(shrinkFor({ width: 1000, height: 1000 }, 1_000_000)).toBe(1);
    expect(shrinkFor({ width: 1001, height: 1000 }, 1_000_000)).toBe(2);
    expect(shrinkFor({ width: 20_000, height: 14_000 }, 6_000_000)).toBe(8);
    expect(shrinkFor({ width: 1_000_000, height: 1_000_000 }, 1)).toBe(128);
  });
});

describe('visibleArea', () => {
  const window = { width: 100, height: 60 };
  const picture = { width: 400, height: 200 };

  it('is the middle of a picture that is not moved', () => {
    expect(visibleArea(window, picture, { zoom: 1, x: 0, y: 0 }, 0)).toEqual({ x: 150, y: 70, width: 100, height: 60 });
    expect(visibleArea(window, picture, { zoom: 2, x: 0, y: 0 }, 0)).toEqual({ x: 175, y: 85, width: 50, height: 30 });
    expect(visibleArea(window, picture, { zoom: 1, x: 0, y: 0 }, 90)).toEqual({ x: 170, y: 50, width: 60, height: 100 });
  });

  it('follows the picture, whichever way it is turned', () => {
    // Moved 50 to the right: its left part comes into view. Turned by 90° that is its lower one.
    const moved = { zoom: 1, x: 50, y: 0 };
    expect(visibleArea(window, picture, moved, 0)).toMatchObject({ x: 100, y: 70 });
    expect(visibleArea(window, picture, moved, 180)).toMatchObject({ x: 200, y: 70 });
    expect(visibleArea(window, picture, moved, 90)).toMatchObject({ x: 170, y: 100 });
    expect(visibleArea(window, picture, moved, 270)).toMatchObject({ x: 170, y: 0 });
  });

  it('ends at the edges, and is nothing outside', () => {
    expect(visibleArea(window, picture, { zoom: 0.1, x: 0, y: 0 }, 0)).toEqual({ x: 0, y: 0, width: 400, height: 200 });
    expect(visibleArea(window, picture, { zoom: 1, x: 999, y: 0 }, 0)).toBeNull();
  });
});

describe('pieceAround', () => {
  it('starts at multiples of the shrink and stays on the page', () => {
    const page = { width: 1000, height: 1000 };
    const piece = pieceAround({ x: 501, y: 0, width: 100, height: 990 }, page, 8);
    expect(piece.x % 8).toBe(0);
    expect(piece).toMatchObject({ y: 0, height: 1000 });
    expect(covers(piece, { x: 501, y: 0, width: 100, height: 990 })).toBe(true);
    expect(covers(piece, { x: 601, y: 0, width: 100, height: 990 })).toBe(false);
  });
});

describe('viewBoxSize', () => {
  it('is used only when the file gives no size of its own', () => {
    expect(viewBoxSize('<svg width="10" height="20px" viewBox="0 0 900 400">')).toBeNull();
    expect(viewBoxSize('<?xml version="1.0"?><!-- a --><svg xmlns="x" viewBox="0 0 900 400">')).toEqual({ width: 900, height: 400 });
    expect(viewBoxSize("<svg width='100%' height='100%' viewBox='0,0,900,400'>")).toEqual({ width: 900, height: 400 });
    expect(viewBoxSize('<svg viewBox="0 0 24 24">')).toEqual({ width: 256, height: 256 });
    expect(viewBoxSize('<svg viewBox="0 0 0 -4">')).toBeNull();
    expect(viewBoxSize('<svg>')).toBeNull();
    expect(viewBoxSize('no picture')).toBeNull();
  });
});

describe('withNamespace', () => {
  it('completes a drawing cut out of a web page, and nothing else', () => {
    expect(withNamespace('<!-- logo --><svg width="5"><path/></svg>')).toBe(
      '<!-- logo --><svg xmlns="http://www.w3.org/2000/svg" width="5"><path/></svg>',
    );
    expect(withNamespace('<svg><path/></svg>')).toContain('xmlns');
    expect(withNamespace('<svg xmlns="http://www.w3.org/2000/svg">')).toBeNull();
    expect(withNamespace('<html></html>')).toBeNull();
  });
});

describe('image formats', () => {
  it('knows them by content', () => {
    expect(formatFromBytes(raw(0x4d, 0x4d, 0, 0x2b, 0, 8, 0, 0))).toBe('tiff');
    expect(formatFromBytes(raw(0, 0, 1, 0, 2, 0, 16, 16, 0, 0))).toBe('ico');
    expect(formatFromBytes(new TextEncoder().encode('\0\0\0 ftypavif').buffer as ArrayBuffer)).toBe('avif');
    expect(formatFromBytes(raw(0, 0, 1, 0))).toBeNull();
  });

  it('knows them by name', () => {
    const data = new ArrayBuffer(0);
    expect(['a.avif', 'a.ico', 'a.jfif', 'a.dib'].map((name) => detectFormat({ name, data }))).toEqual(['avif', 'ico', 'jpg', 'bmp']);
    expect(unsupportedReason('IMG_1.HEIC')).toContain('JPEG');
  });
});
