import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/** A canvas on which every character is 80 wide and 70 high, 10 of them under the line. */
class FakeContext {
  font = '';
  transforms: number[][] = [];
  texts: string[] = [];
  constructor(readonly canvas: FakeCanvas) {}
  setTransform(...matrix: number[]) {
    this.transforms.push(matrix);
  }
  clearRect() {}
  measureText() {
    return {
      width: 100,
      actualBoundingBoxLeft: -10,
      actualBoundingBoxRight: 90,
      actualBoundingBoxAscent: 60,
      actualBoundingBoxDescent: 10,
    };
  }
  fillText(text: string) {
    this.texts.push(text);
  }
  getImageData(_x: number, _y: number, width: number, height: number) {
    return { data: new Uint8ClampedArray(width * height * 4).map((_, i) => (i % 4 === 3 ? 200 : 0)) };
  }
}

class FakeCanvas {
  static last: FakeCanvas | undefined;
  readonly context = new FakeContext(this);
  constructor(
    public width: number,
    public height: number,
  ) {
    FakeCanvas.last = this;
  }
  getContext() {
    return this.context;
  }
}

async function load() {
  vi.resetModules();
  return (await import('../../src/renderers/pdf/systemGlyph')).systemGlyph;
}

const matrix = (size: number) => new Float64Array([size / 1000, 0, 0, -size / 1000, 0.25, 0]);

describe('characters of the computer’s fonts', () => {
  beforeEach(() => vi.stubGlobal('OffscreenCanvas', FakeCanvas));
  afterEach(() => vi.unstubAllGlobals());

  it('says where the picture goes, and how much of each pixel is covered', async () => {
    const picture = (await load())('日', 0, 'ja', 1000, matrix(20))!;
    const [x, y, width, height] = new Int32Array(picture.buffer, 0, 4);
    // 2 to 18 pixels from the origin, 12 above the line and 2 under it, and one around.
    expect([x, y]).toEqual([1, -13]);
    expect([width, height]).toEqual([19, 16]);
    expect(picture).toHaveLength(16 + width * height);
    expect(new Set(picture.subarray(16))).toEqual(new Set([200]));
    expect(FakeCanvas.last!.context.texts).toEqual(['日']);
  });

  it('chooses a font of the language and the style', async () => {
    const systemGlyph = await load();
    systemGlyph('日', 1 | 4, 'ja', 0, matrix(20));
    const { context } = FakeCanvas.last!;
    expect(context.font).toMatch(/^normal bold 100px "Yu Mincho".*, serif$/);
    systemGlyph('ж', 2, '', 0, matrix(20));
    expect(context.font).toBe('italic normal 100px sans-serif');
    systemGlyph('ж', 8, 'xx', 0, matrix(20));
    expect(context.font).toBe('normal normal 100px monospace');
  });

  it('fits the character into its place, within reason', async () => {
    const systemGlyph = await load();
    const stretch = (advance: number) => {
      systemGlyph('ж', 0, '', advance, matrix(100));
      return FakeCanvas.last!.context.transforms.at(-1)![0];
    };
    expect(stretch(0)).toBeCloseTo(1);
    expect(stretch(800)).toBeCloseTo(0.8);
    expect(stretch(10)).toBeCloseTo(0.5);
    expect(stretch(9000)).toBeCloseTo(1.5);
  });

  it('makes a larger canvas when it has to, up to a limit', async () => {
    const systemGlyph = await load();
    const size = (points: number) => [...new Int32Array(systemGlyph('日', 0, 'ja', 1000, matrix(points))!.buffer, 0, 4)].slice(2);
    expect(size(1000)).toEqual([803, 702]);
    expect(FakeCanvas.last!.width).toBe(803);
    expect(size(1e7)).toEqual([2048, 2048]);
  });

  it('leaves characters out when there is nothing to draw with', async () => {
    vi.stubGlobal('OffscreenCanvas', undefined);
    expect((await load())('日', 0, 'ja', 1000, matrix(20))).toBeUndefined();
  });

  it('leaves a character out that has no size', async () => {
    expect((await load())('日', 0, 'ja', 1000, new Float64Array([NaN, 0, 0, NaN, 0, 0]))).toBeUndefined();
  });
});
