import { describe, expect, it, vi } from 'vitest';
import { DrawList, type MultiDraw } from '../../src/renderers/model/shared/drawList';
import { markMeshes, pooled } from '../../src/renderers/model/shared/geometry';
import type { MeshRange, ModelBlock } from '../../src/renderers/model/shared/protocol';

const block = (kilobytes: number): ModelBlock => ({
  vertices: new Uint8Array(kilobytes * 1024),
  indices: new Uint32Array(0),
  edges: new Float32Array(0),
});

describe('pooled', () => {
  it('puts small blocks together and leaves large ones alone, in their order', () => {
    const blocks = [block(1), block(2), block(20 << 10), block(3), block(1200), block(1000)];
    expect(pooled(blocks, () => 1)).toEqual([[blocks[0], blocks[1]], [blocks[2]], [blocks[3], blocks[4]], [blocks[5]]]);
    expect(pooled([], () => 1)).toEqual([]);
  });

  it('has room for the number of each mesh', () => {
    const blocks = [block(1), block(1), block(1)];
    expect(pooled(blocks, () => 40_000)).toEqual(blocks.map((one) => [one]));
  });
});

describe('markMeshes', () => {
  it('gives each vertex and each edge point the number of its mesh', () => {
    const indices = new Uint32Array([2, 0, 1, 5, 4, 3]);
    const meshes: MeshRange[] = [
      [0, 3, 0, 2, 1, 1, 1, 0],
      [3, 0, 2, 0, 0, 0, 0, 0], // with nothing in it
      [3, 3, 2, 4, 1, 1, 1, 0],
    ];
    const [ofVertices, ofPoints] = [new Uint16Array(8), new Uint16Array(8)];
    markMeshes({ ...block(0), indices }, meshes, { mesh: 7, vertex: 1, index: 0, point: 2 }, ofVertices, ofPoints);
    expect([...ofVertices]).toEqual([0, 7, 7, 7, 9, 9, 9, 0]);
    expect([...ofPoints]).toEqual([0, 0, 7, 7, 9, 9, 9, 9]);
  });
});

describe('DrawList', () => {
  const gl = () => ({ bindVertexArray: vi.fn(), drawElementsInstanced: vi.fn(), drawArraysInstanced: vi.fn(), UNSIGNED_INT: 5125 });
  const draw = (list: DrawList, on: ReturnType<typeof gl>, multi: MultiDraw | null = null) => {
    const setMesh = vi.fn();
    list.draw(on as unknown as WebGL2RenderingContext, multi, setMesh);
    expect(list.length).toBe(0);
    return setMesh.mock.calls.flat();
  };
  const marked = (list: DrawList) => Object.assign(list, { isMarked: true });

  it('joins ranges that touch, but none that is placed more than once', () => {
    const list = marked(new DrawList({}, 4, true));
    list.add(0, 0, 30, 1);
    list.add(1, 30, 6, 1);
    list.add(2, 36, 6, 2);
    list.add(3, 42, 6, 1);
    list.add(5, 60, 6, 1);
    const on = gl();
    expect(draw(list, on)).toEqual([null]);
    expect(on.drawElementsInstanced.mock.calls).toEqual([
      [4, 36, 5125, 0, 1],
      [4, 6, 5125, 144, 2],
      [4, 6, 5125, 168, 1],
      [4, 6, 5125, 240, 1],
    ]);
  });

  it('draws any number of ranges with one call where the browser can', () => {
    const list = marked(new DrawList({}, 1, false));
    for (let i = 0; i < 1000; i++) list.add(i, i * 10, 4, 1);
    const multi = { multiDrawArraysInstancedWEBGL: vi.fn(), multiDrawElementsInstancedWEBGL: vi.fn() };
    const on = gl();
    draw(list, on, multi);
    expect(on.drawArraysInstanced).not.toHaveBeenCalled();
    expect(multi.multiDrawArraysInstancedWEBGL).toHaveBeenCalledTimes(1);
    const [mode, firsts, , counts, , placed, , count] = multi.multiDrawArraysInstancedWEBGL.mock.calls[0] as unknown as Int32Array[];
    expect([mode, firsts[999], counts[999], placed[999], count]).toEqual([1, 9990, 4, 1, 1000]);
  });

  it('says the mesh of each range as long as the vertices do not', () => {
    const list = new DrawList({}, 1, false);
    list.add(7, 0, 4, 1);
    list.add(8, 4, 4, 1);
    const multi = { multiDrawArraysInstancedWEBGL: vi.fn(), multiDrawElementsInstancedWEBGL: vi.fn() };
    const on = gl();
    expect(draw(list, on, multi)).toEqual([7, 8]);
    expect(on.drawArraysInstanced.mock.calls).toEqual([
      [1, 0, 4, 1],
      [1, 4, 4, 1],
    ]);
  });
});
