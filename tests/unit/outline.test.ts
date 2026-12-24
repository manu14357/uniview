import { readFile } from 'node:fs/promises';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { FileBytes } from '../../src/preview/fileBytes';
import { outlineOf } from '../../src/preview/outline';
import { initSync, open, outline } from '../../src/renderers/model/jt/engine/jt.js';

// The engine itself, without its worker.
vi.mock('../../src/renderers/model/shared/modelClient', () => ({
  outlineModel: async (_: string, start: ArrayBuffer, most: number) => outline(new Uint8Array(start), most),
}));

const { signal } = new AbortController();
let data: Uint8Array;

beforeAll(async () => {
  initSync({ module: await readFile(new URL('../../src/renderers/model/jt/engine/jt_bg.wasm', import.meta.url)) });
  data = await readFile(new URL('../../demo/public/samples/nist-mtc-assembly.jt', import.meta.url));
});

/** The file, and how much of it is read. */
function counted(bytes: Uint8Array) {
  let read = 0;
  const file: FileBytes = {
    size: bytes.length,
    read: async (start, length) => {
      const part = bytes.subarray(start, start + length);
      read += part.length;
      return part;
    },
    has: () => true,
    expect: () => undefined,
  };
  return { file, read: () => read };
}

const infoOf = (bytes: Uint8Array) => {
  const { nodes, meshes, bounds } = JSON.parse(open(bytes).info()) as {
    nodes: { name: string }[];
    meshes: number[][];
    bounds: number[];
  };
  return { names: nodes.map(({ name }) => name), meshes, bounds };
};

describe('outlineOf', () => {
  it('makes a small file of the coarse shapes, with the same parts in the same places', async () => {
    const { file, read } = counted(data);
    const small = new Uint8Array((await outlineOf(file, data.subarray(0, 65536), 1e6, signal))!);
    expect(read()).toBeLessThan(data.length / 2);
    const [own, outlined] = [infoOf(data), infoOf(small)];
    expect(outlined.names).toEqual(own.names);
    expect(outlined.meshes.length).toBeGreaterThan(0);
    const size = Math.max(...own.bounds.slice(3).map((high, i) => high - own.bounds[i]));
    outlined.bounds.forEach((bound, i) => expect(Math.abs(bound - own.bounds[i])).toBeLessThan(size / 50));
  });

  it('reads no more than allowed', async () => {
    for (const most of [100_000, 200_000, 400_000, 800_000]) {
      const { file, read } = counted(data);
      await outlineOf(file, data.subarray(0, 65536), most, signal);
      expect(read()).toBeLessThanOrEqual(most + 4); // and the number of entries
    }
  });

  it('gives none if the picture needs more than allowed, or the file is damaged', async () => {
    expect(await outlineOf(counted(data).file, data.subarray(0, 65536), 20_000, signal)).toBeNull();
    const cut = data.subarray(0, 300);
    expect(await outlineOf(counted(cut).file, cut, 1e6, signal)).toBeNull();
    const step = new TextEncoder().encode('ISO-10303-21;'.padEnd(200));
    expect(await outlineOf(counted(step).file, step, 1e6, signal)).toBeNull();
  });
});
