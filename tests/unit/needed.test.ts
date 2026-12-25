import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { largeBlob, largeBytes, LargeFile, MOST_BYTES, sizeOf, TooLargeError, type Part } from '../../src/core/largeFile';
import { neededBlock, neededParts } from '../../src/core/needed';
import { compoundParts } from '../../src/core/needed/compound';
import { MODEL_FORMATS } from '../../src/renderers/model/formats';
import { withJtSegment, withMember, withNxStream, withPicture, withStream, withWideMember } from './hugeFiles';

const models = join(import.meta.dirname, '../../src/renderers/model');
const signal = new AbortController().signal;
const sample = (engine: string, name: string) => new Uint8Array(readFileSync(join(models, engine, 'rust/assets', name)));

/** What an engine makes of a file, as far as it can be compared. */
async function sceneOf(engine: string, file: Uint8Array) {
  const loaded = await import(`../../src/renderers/model/${engine}/engine/${engine}.js`);
  loaded.initSync({ module: readFileSync(join(models, engine, `engine/${engine}_bg.wasm`)) });
  const model = loaded.open(file);
  return [model.info(), ...model.takeBlocks(), model.takeMatrices(), model.takeLinks()].map((one) =>
    typeof one === 'string' ? one : Buffer.from(one.buffer, one.byteOffset, one.byteLength).toString('base64'),
  );
}

/** The small file of SolidWorks lacks the header that tells what it is. */
function solidWorks() {
  const file = sample('solidworks', 'warm-up.sldasm');
  file[7] = 4;
  file.set([0x14, 0, 6, 0, 8, 0], 12);
  return file;
}

const HUGE = 2.5e9;
const FILES: [title: string, engine: string, file: Uint8Array, huge: (file: Uint8Array) => Blob][] = [
  ['SolidWorks', 'solidworks', solidWorks(), (file) => withMember(file, 'Contents/Config-0-ResolvedFeatures', HUGE, 8, true)],
  ['NX', 'nx', sample('nx', 'warm-up.prt'), (file) => withNxStream(file, '/Root/images/preview', HUGE)],
  ['JT', 'jt', sample('jt', 'warm-up.jt'), (file) => withJtSegment(file, 17, HUGE)],
  ['GLB', 'gltf', sample('gltf', 'warm-up.glb'), (file) => withPicture(file, HUGE)],
  ['USDZ', 'usd', sample('usd', 'warm-up.usdz'), (file) => withMember(file, 'textures/wood.png', HUGE)],
  ['Fusion', 'fusion', sample('fusion', 'warm-up.f3d'), (file) => withMember(file, 'Asset[Active]/OGS.BlobFolder/OGS/world', HUGE)],
  ['Inventor', 'inventor', sample('inventor', 'warm-up.ipt'), (file) => withStream(file, '\x05Zrxrt4arFafyu34gYa3l3ohgHg', HUGE)],
  ['Solid Edge', 'solidedge', sample('solidedge', 'warm-up.par'), (file) => withStream(file, 'Attachments', HUGE)],
];
const needsOf = (engine: string) => MODEL_FORMATS.find((format) => format.engine === engine)!.needs;

describe('what is needed of a file above the limit of browsers', () => {
  it.each(FILES)('makes a small %s file with the same model', async (_title, engine, file, huge) => {
    const large = await largeBlob(huge(file), signal);
    expect(large.size).toBeGreaterThan(MOST_BYTES);
    const block = (await neededBlock(large, needsOf(engine))) as ArrayBuffer;
    expect(block.byteLength).toBeLessThan(file.length * 1.5 + 4096);
    expect(await sceneOf(engine, new Uint8Array(block))).toEqual(await sceneOf(engine, file));
  });

  it.each([
    ['usd', 'warm-up.usdz', 'textures/wood.png'],
    ['fusion', 'warm-up.f3d', 'Asset[Active]/OGS.BlobFolder/OGS/world'],
  ])('is found in an archive of more than 4 GB (%s)', async (engine, name, added) => {
    const file = sample(engine, name);
    const block = (await neededBlock(withWideMember(file, added, 5e9, signal), needsOf(engine))) as ArrayBuffer;
    expect(block.byteLength).toBeLessThan(file.length * 1.5);
    expect(await sceneOf(engine, new Uint8Array(block))).toEqual(await sceneOf(engine, file));
  });

  it('can still be too much, which is said', async () => {
    const usdz = withMember(sample('usd', 'warm-up.usdz'), 'b.usdc', HUGE);
    const error = await neededBlock(await largeBlob(usdz, signal), needsOf('usd')).catch((cause: unknown) => cause);
    // Nearly all of it is needed, so that nothing is left out.
    expect(error).toBeInstanceOf(TooLargeError);
    expect((error as Error).message).toBe('This file has 2.5 GB. In a browser, files of its kind can have up to 2.1 GB.');
    expect(new TooLargeError(5e9, 3e9).message).toContain('5.0 GB, and 3.0 GB of them are needed');
  });

  it('is found in a download, too, whose server sends no parts', async () => {
    const [, engine, file, huge] = FILES[2];
    const blob = huge(file);
    const pieces = async function* () {
      for (let at = 0; at < blob.size; at += 2 ** 28) yield blob.slice(at, at + 2 ** 28);
    };
    const download = new LargeFile(blob.size, await blob.slice(0, 65536).arrayBuffer(), pieces);
    const block = (await neededBlock(download)) as ArrayBuffer;
    expect(await sceneOf(engine, new Uint8Array(block))).toEqual(await sceneOf(engine, file));
  });

  it('is not looked for in files that are laid out in another way', async () => {
    const step = await largeBlob(new Blob(['ISO-10303-21;'.padEnd(5000)]), signal);
    expect(await neededParts(step)).toBeNull();
    expect(await neededParts(step, /x/)).toBeNull();
  });

  it('comes from bytes in memory, too', async () => {
    const file = sample('usd', 'warm-up.usdz');
    const padded = new Uint8Array(await withMember(file, 'a.png', 1e6).arrayBuffer());
    const block = (await neededBlock(largeBytes(padded, signal), needsOf('usd'))) as ArrayBuffer;
    expect(block.byteLength).toBeLessThan(2 * file.length);
    expect(await sceneOf('usd', new Uint8Array(block))).toEqual(await sceneOf('usd', file));
  });
});

it.each(FILES)('a damaged %s file does no harm', async (_title, engine, file) => {
  const needs = needsOf(engine);
  const check = async (damaged: Uint8Array) => {
    const large = largeBytes(damaged, signal);
    const read = async (parts: readonly Part[]) => new Uint8Array(await large.take!(parts));
    // Of a small compound file, no parts are looked for.
    const isCompound = file[0] === 0xd0 && damaged.length >= 512;
    const parts = isCompound
      ? await compoundParts({ size: large.size, read }, damaged, /^x$/).catch(() => null)
      : await neededParts(large, needs);
    if (parts) expect(sizeOf(parts)).toBeLessThan(damaged.length + 8192);
  };
  const step = Math.ceil(file.length / 150);
  for (let cut = 1; cut < file.length; cut += step) await check(file.slice(0, cut));
  const places = [...Array(150).keys(), ...Array.from({ length: 150 }, (_, i) => file.length - 1 - i), ...Array.from({ length: 150 }, (_, i) => i * step)];
  for (const place of places) {
    for (const change of [0x01, 0x80, 0xff]) {
      const damaged = file.slice();
      damaged[place % file.length] ^= change;
      await check(damaged);
    }
  }
});
