import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  linksOf,
  paintList,
  picturesOf,
  PictureStore,
  textOf,
  type DisplayList,
  type PictureFile,
  type PictureSource,
} from '../../src/renderers/office/painter';
import { fontsOf } from '../../src/renderers/office/painter/format';
import { applyEffects } from '../../src/renderers/office/painter/pictureEffects';

const f = (value: number) => new Uint32Array(new Float32Array([value]).buffer)[0];

interface Tables {
  fonts?: string[];
  pictures?: [number, number, number][];
}

/** A list as the engine writes it, from commands `[op, ...words]`. */
function makeList(
  commands: number[][],
  text = '',
  { fonts = [], pictures = [] }: Tables = {},
): DisplayList {
  const body = commands.flatMap(([op, ...words]) => [((words.length + 1) << 8) | op, ...words]);
  const end = 8 + body.length;
  const table: number[] = [];
  for (const font of fonts) {
    table.push(text.length, font.length, 700, 1);
    text += font;
  }
  const at = end + table.length;
  for (const [picture, width, height] of pictures) table.push(picture, f(width), f(height), 0);
  const header = [0x55564c01, 8, end, end, fonts.length, at, pictures.length, 0];
  return { words: Uint32Array.from([...header, ...body, ...table]), text };
}

/** A context that writes down what is done to it. */
function recorder(transform = [1, 0, 0, 1, 0, 0]) {
  const calls: string[] = [];
  const values: Record<string, unknown> = {
    globalAlpha: 1,
    canvas: { width: 300, height: 200 },
    getTransform: () => Object.fromEntries('abcdef'.split('').map((key, i) => [key, transform[i]])),
    measureText: (text: string) => ({ width: text.length * 10 }),
    createLinearGradient: (...args: number[]) => {
      calls.push(`gradient ${args}`);
      return {
        addColorStop: (offset: number, color: string) => calls.push(`stop ${offset} ${color}`),
      };
    },
  };
  const context = new Proxy(values, {
    get: (target, key: string) =>
      key in target ? target[key] : (...args: unknown[]) => calls.push([key, ...args].join(' ')),
    set: (target, key: string, value) => {
      if (target[key] !== value) calls.push(`${key}=${value}`);
      target[key] = value;
      return true;
    },
  });
  return { calls, context: context as unknown as CanvasRenderingContext2D };
}

const NO_PICTURES: PictureSource = { get: () => undefined };

function paint(list: DisplayList, transform?: number[], pictures = NO_PICTURES) {
  const { calls, context } = recorder(transform);
  paintList(context, list, pictures);
  // Without the setup in front and the save and restore around it.
  return calls.slice(calls.findIndex((call) => call.startsWith('imageSmoothing')) + 1, -1);
}

describe('paintList', () => {
  it('paints paths with fill and stroke', () => {
    const list = makeList([
      [
        4,
        0,
        f(1),
        f(2),
        1,
        f(3),
        f(4),
        2,
        f(0),
        f(1),
        f(2),
        f(3),
        3,
        f(1),
        f(1),
        f(2),
        f(2),
        f(3),
        f(3),
        4,
      ],
      [6, 1, 0, 0xff0000ff],
      [7, f(2), 1, 2, 0, 2, f(4), f(1), 0, 0x00ff0080],
    ]);
    expect(paint(list)).toEqual([
      'beginPath',
      'moveTo 1 2',
      'lineTo 3 4',
      'quadraticCurveTo 0 1 2 3',
      'bezierCurveTo 1 1 2 2 3 3',
      'closePath',
      'fillStyle=#ff0000ff',
      'fill evenodd',
      'lineWidth=2',
      'lineCap=round',
      'lineJoin=bevel',
      'miterLimit=8',
      'setLineDash 4,1',
      'strokeStyle=#00ff0080',
      'stroke',
    ]);
  });

  it('keeps transforms and goes back to the one before', () => {
    const list = makeList([
      [1],
      [3, f(2), 0, 0, f(2), f(5), 0],
      [2],
      [3, f(1), 0, 0, f(1), f(1), f(1)],
    ]);
    expect(paint(list, [2, 0, 0, 2, 10, 0])).toEqual([
      'save',
      'setTransform 4 0 0 4 20 0',
      'restore',
      'setTransform 2 0 0 2 12 2',
    ]);
  });

  it('puts areas and level lines on whole pixels', () => {
    const list = makeList([
      [8, f(0.3), f(0.3), f(10), f(0.1), 0x000000ff],
      [9, f(0), f(5.2), f(10), f(5.2), f(0.2), 0x000000ff],
    ]);
    const calls = paint(list);
    expect(calls).toContain('fillRect 0 0 10 1');
    expect(calls).toContain('lineWidth=1');
    expect(calls).toContain('moveTo 0 5.5');
    expect(calls).toContain('lineTo 10 5.5');
  });

  it('never strokes thinner than a pixel', () => {
    const list = makeList([[7, f(0.1), 0, 0, 0, 0, 0, 0xff]]);
    expect(paint(list, [0.5, 0, 0, 0.5, 0, 0])).toContain('lineWidth=2');
  });

  it('paints text in one go, stretched, or letter by letter', () => {
    const run = (flags: number, places: number[]) => [
      ...[11, 0, 4, 0, f(16), f(1), f(20), f(80), flags],
      ...[places.length, ...places.map(f), 0, 0x112233ff],
    ];
    const tables = { fonts: ['Calibri,sans-serif'] };
    expect(paint(makeList([run(0, [])], 'a😀b', tables))).toEqual([
      'font=italic 700 16px "Calibri", sans-serif',
      'direction=ltr',
      'fillStyle=#112233ff',
      'fillText a😀b 1 20',
    ]);
    // Measured 40 wide, wanted 80.
    const fitted = paint(makeList([run(3, [])], 'a😀b', tables));
    expect(fitted).toContain('direction=rtl');
    expect(fitted).toContain('setTransform 2 0 0 1 1 20');
    expect(fitted).toContain('fillText a😀b 0 0');
    const placed = paint(makeList([run(0, [0, 30, 30, 60])], 'a😀b', tables));
    expect(placed.filter((call) => call.startsWith('fillText'))).toEqual([
      'fillText a 1 20',
      'fillText 😀 31 20',
      'fillText b 61 20',
    ]);
  });

  it('paints gradients', () => {
    const list = makeList([
      [6, 0, 1, f(0), f(0), f(9), f(0), 2, f(0), 0xff0000ff, f(1), 0x0000ffff],
    ]);
    expect(paint(list).slice(0, 3)).toEqual([
      'gradient 0,0,9,0',
      'stop 0 #ff0000ff',
      'stop 1 #0000ffff',
    ]);
  });

  it('cuts pictures and leaves margins around them', () => {
    const picture = { source: 'pic' as unknown as CanvasImageSource, width: 100, height: 50 };
    const pictures = { get: (id: number) => (id === 7 ? picture : undefined) };
    const image = (id: number, left: number, right: number) => [
      ...[10, id, f(left), f(0), f(right), f(1)],
      ...[f(0), f(0), f(200), f(100), f(1), 0],
    ];
    const painted = (command: number[]) =>
      paint(makeList([command]), undefined, pictures).filter((call) =>
        call.startsWith('drawImage'),
      );
    expect(painted(image(7, 0.25, 0.75))).toEqual(['drawImage pic 25 0 50 50 0 0 200 100']);
    expect(painted(image(7, -0.5, 1.5))).toEqual(['drawImage pic 0 0 100 50 50 0 100 100']);
    expect(painted(image(7, 2, 3))).toEqual([]);
    expect(painted(image(8, 0, 1))).toEqual([]);
  });

  it('asks for other colours where the list has painted nothing below', () => {
    const line = (y: number) => [9, f(0), f(y), f(20), f(y), f(1), 0x000000ff];
    const words = (x: number, y: number) => [11, 0, 2, 0, f(10), f(x), f(y), f(20), 0, 0, 0, 0x000000ff];
    const list = makeList(
      [line(5), [8, f(100), f(0), f(50), f(50), 0xffffffff], words(110, 25), words(200, 25)],
      'ab',
      { fonts: ['Arial'] },
    );
    const { calls, context } = recorder([2, 0, 0, 2, 10, 0]);
    const asked: string[] = [];
    paintList(context, list, NO_PICTURES, (color, x, y) => {
      asked.push(`${color} ${x} ${y}`);
      return '#dddddd';
    });
    // The line, and the text that does not stand on the white area.
    expect(asked).toEqual(['#000000ff 30 10', '#000000ff 430 43']);
    const colors = calls.filter((call) => /^(strokeStyle|fillStyle)/.test(call));
    expect(colors).toEqual(['strokeStyle=#dddddd', 'fillStyle=#ffffffff', 'fillStyle=#000000ff', 'fillStyle=#dddddd']);
  });

  it('ignores lists it does not know', () => {
    const { calls, context } = recorder();
    paintList(context, { words: new Uint32Array(0), text: '' }, NO_PICTURES);
    paintList(context, { words: new Uint32Array(20), text: '' }, NO_PICTURES);
    expect(calls).toEqual([]);
    expect(paint(makeList([[200, 1, 2], [1], [2]]))).toEqual(['save', 'restore']);
  });
});

describe('the tables of a list', () => {
  it('quotes font names and keeps the ones of CSS', () => {
    const list = makeList([], '', { fonts: ['Open Sans, x"};body{, serif', ' '] });
    expect(fontsOf(list)).toEqual([
      { style: 'italic 700 ', families: '"Open Sans", "xbody", serif' },
      { style: 'italic 700 ', families: 'sans-serif' },
    ]);
  });

  it('names the pictures with their sizes', () => {
    const list = makeList([], '', { pictures: [[3, 100, 50]] });
    expect(picturesOf(list)).toEqual([{ picture: 3, width: 100, height: 50 }]);
  });
});

describe('reading a list', () => {
  const run = (start: number, length: number, x: number, flags = 0) => [
    ...[11, start, length, 0, f(10), f(x), f(20), f(40), flags, 0],
    ...[0, 0xff],
  ];

  it('gives text with its place', () => {
    const list = makeList(
      [
        run(0, 2, 5),
        [16, 1],
        [16, 1],
        [1],
        [3, 0, f(2), f(-2), 0, f(100), f(0)],
        run(2, 1, 0, 1),
        [2],
        [16, 2],
      ],
      'abc',
    );
    const { runs } = textOf(list);
    expect(runs).toHaveLength(2);
    expect(runs[0]).toEqual({
      text: 'ab\n',
      x: 5,
      y: expect.closeTo(11.8, 3),
      width: 40,
      height: 10,
    });
    expect(runs[1]).toMatchObject({
      text: 'c\t',
      angle: 90,
      width: 80,
      height: 20,
      rtl: true,
      y: 0,
    });
    expect(runs[1].x).toBeCloseTo(100 - 2 * 11.8, 3);
  });

  it('gives links as rectangles', () => {
    const list = makeList(
      [
        [3, 0, f(1), f(-1), 0, f(50), 0],
        [15, f(0), f(0), f(20), f(10), 0, 2],
        [15, f(0), f(0), f(1), f(1), 2, 8],
      ],
      '#4https://',
    );
    const links = linksOf(list);
    expect(links[0]).toEqual({ x: 40, y: 0, width: 10, height: 20, page: 4 });
    expect(links[1]).toMatchObject({ url: 'https://' });
  });
});

describe('applyEffects', () => {
  const pixel = (...values: number[]) => Uint8ClampedArray.from(values);

  it('changes colours', () => {
    const gray = pixel(255, 0, 0, 200);
    applyEffects(gray, [{ kind: 'gray' }]);
    expect([...gray]).toEqual([76, 76, 76, 200]);
    const split = pixel(200, 200, 200, 255, 20, 20, 20, 255);
    applyEffects(split, [{ kind: 'black-white', at: 0.5 }]);
    expect([...split]).toEqual([255, 255, 255, 255, 0, 0, 0, 255]);
    const two = pixel(0, 0, 0, 255, 255, 255, 255, 255);
    applyEffects(two, [{ kind: 'duotone', dark: 0x102030ff, bright: 0xa0b0c0ff }]);
    expect([...two]).toEqual(
      [16, 32, 48, 255, 159, 175, 191, 255].map((v) => expect.closeTo(v, -0.4)),
    );
    const away = pixel(250, 255, 255, 255, 10, 0, 0, 255);
    applyEffects(away, [{ kind: 'replace', from: 0xffffffff, to: 0xffffff00 }]);
    expect([...away]).toEqual([255, 255, 255, 0, 10, 0, 0, 255]);
    const bright = pixel(100, 100, 100, 255);
    applyEffects(bright, [
      { kind: 'brightness', brightness: 0.2, contrast: 0 },
      { kind: 'invert' },
    ]);
    expect([...bright]).toEqual([104, 104, 104, 255]);
  });
});

describe('PictureStore', () => {
  afterEach(() => vi.unstubAllGlobals());

  const decode = () => {
    const decoded = vi.fn(async (_blob: Blob, options?: ImageBitmapOptions) => ({
      width: options?.resizeWidth ?? 1000,
      height: options?.resizeHeight ?? 500,
    }));
    vi.stubGlobal('createImageBitmap', decoded);
    return decoded;
  };
  const file = (): PictureFile => ({
    type: 'image/png',
    bytes: new Uint8Array(1),
    width: 1000,
    height: 500,
  });

  it('decodes at the size that is painted, and again when that grows', async () => {
    const decoded = decode();
    const fetched = vi.fn(async () => file());
    const store = new PictureStore(fetched);
    const needs = [{ picture: 1, width: 100, height: 50 }];
    expect(store.has(needs, 1)).toBe(false);
    await Promise.all([store.load(needs, 1), store.load(needs, 1)]);
    expect(fetched).toHaveBeenCalledTimes(1);
    expect(store.get(1, [])).toMatchObject({ width: 100, height: 50 });
    expect(store.has(needs, 1.2)).toBe(true);
    expect(store.has(needs, 9)).toBe(false);
    await store.load(needs, 9);
    expect(store.get(1, [])).toMatchObject({ width: 1000, height: 500 });
    expect(store.has(needs, 50)).toBe(true);
    expect(decoded).toHaveBeenCalledTimes(2);
  });

  it('leaves out broken pictures', async () => {
    vi.stubGlobal('createImageBitmap', vi.fn().mockRejectedValue(new Error('broken')));
    const fetched = vi.fn(async (id: number) => (id === 1 ? file() : null));
    const store = new PictureStore(fetched);
    const needs = [1, 2].map((picture) => ({ picture, width: 10, height: 10 }));
    await store.load(needs, 1);
    await store.load(needs, 1);
    expect(fetched).toHaveBeenCalledTimes(2);
    expect(store.has(needs, 1)).toBe(true);
    expect(store.get(1, [])).toBeUndefined();
  });

  it('drops the pictures that were not used for the longest time', async () => {
    decode();
    const store = new PictureStore(async () => ({ ...file(), width: 8000, height: 5000 }));
    vi.stubGlobal('createImageBitmap', async () => ({ width: 8000, height: 5000 }));
    await store.load([{ picture: 1, width: 8000, height: 5000 }], 1);
    await store.load([{ picture: 2, width: 8000, height: 5000 }], 1);
    expect(store.get(1, [])).toBeUndefined();
    expect(store.get(2, [])).toBeDefined();
    store.close();
    expect(store.get(2, [])).toBeUndefined();
  });
});
