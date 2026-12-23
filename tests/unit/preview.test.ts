import { readFile } from 'node:fs/promises';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { previewModel, readPreview } from '../../src/preview/readPreview';
import { uncompress } from '../../src/preview/unpack';
import { unzstd } from '../../src/preview/zstd';
import { compound, jpeg, nx, png, solidWorks, zip } from './savedFiles';

const PICTURE = png(640, 480);
const other = { name: 'Contents/Body', data: new Uint8Array(300).fill(5) };
const sample = (name: string) => readFile(new URL(`../../demo/public/samples/${name}`, import.meta.url));
const bytesOf = async (blob: Blob) => Buffer.from(await blob.arrayBuffer());
const signal = new AbortController().signal;

afterEach(() => vi.unstubAllGlobals());

describe('readPreview', () => {
  it.each([
    ['SolidWorks since 2015', solidWorks([other, { name: 'PreviewPNG', data: PICTURE }])],
    ['SolidWorks with a picture for each configuration', solidWorks([other, { name: 'Config-0-PreviewPNG', data: PICTURE }])],
    ['SolidWorks before 2015', compound('PreviewPNG', PICTURE)],
    ['SolidWorks before 2015, large picture', compound('PreviewPNG', Buffer.concat([PICTURE, Buffer.alloc(5000)]))],
    ['Fusion', zip([other, { name: 'FusionAssetName[Active]/Previews/small.png', data: PICTURE }])],
    ['FreeCAD', zip([other, { name: 'thumbnails/Thumbnail.png', data: PICTURE }])],
    ['NX since 11', nx([other, { name: '/Root/images/preview', data: PICTURE }])],
    ['NX before 11', compound('images/preview', PICTURE)],
  ])('finds the picture of %s', async (_, file) => {
    const found = await readPreview(file);
    expect(found).toMatchObject({ width: 640, height: 480 });
    expect(found!.blob.type).toBe('image/png');
    expect((await bytesOf(found!.blob)).subarray(0, 64)).toEqual(PICTURE);
  });

  it('finds the first design of a Fusion assembly', async () => {
    const design = zip([{ name: 'a/Previews/small.png', data: PICTURE }]);
    const file = zip([
      { name: 'other.f3d', data: zip([other]) },
      { name: 'main.f3d', data: design },
      { name: 'Manifest.json', data: Buffer.from('{"root":"main.f3d"}') },
    ]);
    expect(await readPreview(file)).toMatchObject({ width: 640 });
  });

  it('tells the size of a JPEG', async () => {
    const found = await readPreview(nx([{ name: '/Root/images/preview', data: jpeg(247, 185) }]));
    expect(found).toMatchObject({ width: 247, height: 185 });
    expect(found!.blob.type).toBe('image/jpeg');
  });

  it.each([
    ['nist-ctc-01.prt', 256, 256, 'image/jpeg', 23927], // Creo
    ['nist-ctc-03.catpart', 130, 110, 'image/jpeg', 2264],
    ['nist-ctc-03.ipt', 180, 180, 'image/png', 28584],
    ['nist-ctc-05.prt', 247, 185, 'image/jpeg', 11776], // NX
    ['nist-ftc-06.sldprt', 640, 480, 'image/png', 25920],
  ])('finds the picture in the real file %s', async (name, width, height, type, size) => {
    const found = await readPreview(await sample(name));
    expect(found).toMatchObject({ width, height });
    expect([found!.blob.type, found!.blob.size]).toEqual([type, size]);
  });

  it('has none for files without one', async () => {
    for (const file of [solidWorks([other]), zip([other]), nx([other]), compound('Contents', PICTURE), Buffer.from('ISO-10303-21;'), Buffer.alloc(0)]) {
      expect(await readPreview(file)).toBeNull();
    }
    expect(await readPreview(await sample('nist-ctc-01.stp'))).toBeNull();
  });

  it('has none for damaged files, and does not fail', async () => {
    const files = [
      solidWorks([other, { name: 'PreviewPNG', data: PICTURE }]),
      zip([{ name: 'thumbnails/Thumbnail.png', data: PICTURE }]),
      nx([{ name: '/Root/images/preview', data: PICTURE }]),
      compound('images/preview', PICTURE),
    ];
    let seed = 1;
    const random = (most: number) => (seed = (seed * 48271) % 0x7fffffff) % most;
    for (const file of files) {
      for (let i = 0; i < 150; i++) {
        const damaged = Buffer.from(file);
        for (let n = 0; n < 4; n++) damaged[random(damaged.length)] = random(256);
        const found = await readPreview(i % 3 ? damaged : damaged.subarray(0, random(damaged.length)));
        expect(found === null || found.blob.size > 0).toBe(true);
      }
    }
  });

  it('stops when told to', async () => {
    await expect(readPreview(PICTURE, { signal: AbortSignal.abort() })).rejects.toThrow();
  });
});

describe('a file on a server', () => {
  const LARGE = 6 * 1024 * 1024;
  const file = solidWorks([{ name: 'PreviewPNG', data: PICTURE }], LARGE);
  const url = 'https://example.com/a/bracket.sldprt';

  it('sends only the parts that lead to the picture', async () => {
    let sent = 0;
    vi.stubGlobal('fetch', async (_: string, init: RequestInit) => {
      const [, from, to] = /bytes=(\d+)-(\d+)/.exec(new Headers(init.headers).get('range')!)!;
      expect(init.cache).toBe('no-store'); // or a later download of all of it may fail
      const part = file.subarray(Number(from), Number(to) + 1);
      sent += part.length;
      const headers = { 'content-range': `bytes ${from}-${Number(from) + part.length - 1}/${file.length}` };
      return new Response(new Uint8Array(part), { status: 206, headers });
    });
    expect(await readPreview(url)).toMatchObject({ width: 640, height: 480 });
    expect(sent).toBeLessThan(LARGE / 10);
  });

  it('is read as a whole if its server cannot send parts', async () => {
    vi.stubGlobal('fetch', async () => new Response(new Uint8Array(file)));
    expect(await readPreview(url)).toMatchObject({ width: 640, height: 480 });
  });

  it('is read as a whole if its server refuses to be asked for a part', async () => {
    for (const refuse of [() => Promise.reject(new TypeError('Failed to fetch')), async () => new Response('', { status: 416 })]) {
      vi.stubGlobal('fetch', (_: string, init: RequestInit) => (new Headers(init.headers).has('range') ? refuse() : Promise.resolve(new Response(new Uint8Array(file)))));
      expect(await readPreview(url)).toMatchObject({ width: 640, height: 480 });
    }
  });

  it('fails if it is not there', async () => {
    vi.stubGlobal('fetch', async () => new Response('', { status: 404 }));
    await expect(readPreview(url)).rejects.toThrow('404');
  });
});

describe('previewModel', () => {
  it('names the format of parts and assemblies', async () => {
    const file = solidWorks([{ name: 'PreviewPNG', data: PICTURE }]);
    expect(await previewModel(file, { fileName: 'pump.SLDASM', signal })).toMatchObject({ name: 'pump.SLDASM', format: 'sldasm', size: file.length });
    expect(await previewModel(Buffer.from('ISO-10303-21;'), { fileName: 'a.stp', signal })).toMatchObject({ format: 'step', picture: null });
  });

  it('leaves drawings, documents and empty files alone', async () => {
    const file = solidWorks([{ name: 'PreviewPNG', data: PICTURE }]);
    for (const fileName of ['pump.slddrw', 'plan.dwg', 'notes.txt', 'unknown.xyz']) {
      expect(await previewModel(fileName === 'pump.slddrw' ? file : Buffer.from('hello'), { fileName, signal })).toBeNull();
    }
    expect(await previewModel(new Uint8Array(0), { fileName: 'a.sldprt', signal })).toBeNull();
  });
});

describe('unpacking', () => {
  const PACKED =
    'KLUv/WDbCT0JANLLHxqAKWkDYLHVH3j8CNkJMAMHkd2bdqrRb1ykQiciU4nS6LO57LlzyDV2W+P4ib0jq1n5SXVbbD+dZiKefXlW1it0HT//nYxuskSX02XZNPzvmR6SNW9GLqe1sse+YJRSCBQEGZI4EEQxKBIOApAgOBQUwzCQMnCQgAMy5CgMCAF2qKGk2/0/A0BjRGQdEkgQOEEgx6Qbgp8yu29S5w491t+S7sXRtNIm/Hzg0oMDDUTjH1InqF66EcLcCBK0k1yuHEKGEu0AizMaujwd2NjkruhFcWmhWwS1/he6odVMNP3nyP8PilyfRdVAY/Vz8P4M9HKokI4QwmYJnXy6oPL3qvGufZCZS+x3LwX+qTTxkWr7RhzQiGO9CsbqtPp1EcpMCD5ArQI=';
  const TEXT = Array.from({ length: 60 }, (_, i) => `part ${(i * 37) % 11} of the assembly, turned by ${i * i} degrees\n`).join('');

  it('reads Zstandard', () => {
    const packed = Buffer.from(PACKED, 'base64');
    expect(Buffer.from(unzstd(packed, TEXT.length)!).toString()).toBe(TEXT);
    for (let length = 0; length < packed.length - 4; length += 7) {
      const part = unzstd(packed.subarray(0, length), TEXT.length);
      expect(part === null || part.length === TEXT.length).toBe(true);
    }
  });

  it('reads what the Unix program compress packed', () => {
    // "abababab": the codes a, b, ab, aba, b of nine bits each.
    const codes = [97, 98, 257, 259, 98];
    const bits = codes.flatMap((code) => Array.from({ length: 9 }, (_, i) => (code >> i) & 1));
    const packed = new Uint8Array(3 + Math.ceil(bits.length / 8));
    packed.set([0x1f, 0x9d, 0x90]);
    bits.forEach((bit, i) => (packed[3 + (i >> 3)] |= bit << (i & 7)));
    expect(Buffer.from(uncompress(packed)!).toString()).toBe('abababab');
    expect(uncompress(new Uint8Array(20))).toBeNull();
  });
});
