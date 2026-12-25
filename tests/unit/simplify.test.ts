import { afterEach, describe, expect, it, vi } from 'vitest';
import * as client from '../../src/renderers/model/shared/modelClient';
import type { Arrays, Place, Pool } from '../../src/renderers/model/shared/geometry';
import type { MeshRange, ModelBlock, ModelScene } from '../../src/renderers/model/shared/protocol';
import { SimpleVersions } from '../../src/renderers/model/shared/simpleVersions';
import { AS_BEFORE, CELLS, simplifyBlock, type SimpleBlock } from '../../src/renderers/model/shared/simplify';

const RED = 0xff0000ff;
const BLUE = 0xffff0000;

/** A flat plate of `steps` by `steps` squares around the origin; its right half can have another colour. */
function plate(steps: number, size: number, right = RED) {
  const row = steps + 1;
  const vertices = new Uint8Array(row * row * 20);
  const view = new DataView(vertices.buffer);
  const indices: number[] = [];
  const edges: number[] = [];
  for (let y = 0; y < row; y++) {
    for (let x = 0; x < row; x++) {
      const at = (y * row + x) * 20;
      view.setFloat32(at, (x / steps - 0.5) * size, true);
      view.setFloat32(at + 4, (y / steps - 0.5) * size, true);
      view.setInt8(at + 14, 127);
      view.setUint32(at + 16, x * 2 > steps ? right : RED, true);
      if (x === steps || y === steps) continue;
      const v = y * row + x;
      indices.push(v, v + 1, v + row, v + row, v + 1, v + row + 1);
    }
  }
  for (let x = 0; x < steps; x++) edges.push(...[x, x + 1].flatMap((at) => [(at / steps - 0.5) * size, -size / 2, 0]));
  const mesh: MeshRange = [0, indices.length, 0, edges.length / 3, size / 2, size / 2, 0, 0];
  return { block: { vertices, indices: new Uint32Array(indices), edges: new Float32Array(edges) }, mesh };
}

function areaOf(vertices: Uint8Array, indices: Uint32Array) {
  const view = new DataView(vertices.buffer);
  const at = (i: number, k: number) => view.getFloat32(indices[i] * 20 + 4 * k, true);
  let area = 0;
  for (let i = 0; i < indices.length; i += 3) {
    const [ax, ay] = [at(i + 1, 0) - at(i, 0), at(i + 1, 1) - at(i, 1)];
    const [bx, by] = [at(i + 2, 0) - at(i, 0), at(i + 2, 1) - at(i, 1)];
    area += Math.abs(ax * by - ay * bx) / 2;
  }
  return area;
}

describe('simplifyBlock', () => {
  it('makes ever simpler versions that cover the same area', () => {
    const { block, mesh } = plate(200, 100);
    const simple = simplifyBlock(block, [mesh]);
    let before = mesh[1];
    let points = mesh[3];
    simple.ranges[0].forEach(([first, count, firstEdge, edgeCount], i) => {
      const cell = (100 * Math.SQRT2) / CELLS[i];
      if (i === 0) {
        expect([count, edgeCount]).toEqual([AS_BEFORE, AS_BEFORE]); // the plate is as simple as that itself
        return;
      }
      expect(count).toBeGreaterThan(0);
      expect(count).toBeLessThan(before / 2);
      before = count;
      const area = areaOf(block.vertices, simple.indices.subarray(first, first + count));
      expect(Math.abs(area - 1e4)).toBeLessThan(4 * 100 * cell);
      if (i === CELLS.length - 1) {
        expect(edgeCount).toBe(AS_BEFORE); // so small, it is drawn without edges
        return;
      }
      expect(edgeCount).toBeLessThan(points);
      points = edgeCount;
      const xs = [...simple.edges.subarray(firstEdge, firstEdge + edgeCount)].map((point) => block.edges[point * 3]);
      expect(Math.max(...xs) - Math.min(...xs)).toBeGreaterThan(100 - 2 * cell);
    });
  });

  it('keeps the colours of faces and the sides they show to', () => {
    const { block, mesh } = plate(100, 100, BLUE);
    const colors = new Uint32Array(block.vertices.buffer);
    const [first, count] = simplifyBlock(block, [mesh]).ranges[0][4];
    const simple = simplifyBlock(block, [mesh]).indices.subarray(first, first + count);
    const used = new Set([...simple].map((vertex) => colors[vertex * 5 + 4]));
    expect(used).toEqual(new Set([RED, BLUE]));

    // Two sides of a thin plate, one under the other.
    const both = plate(50, 100);
    const under = both.block.vertices.slice();
    for (let at = 0; at < under.length; at += 20) new DataView(under.buffer).setInt8(at + 14, -127);
    const corners = under.length / 20;
    const vertices = new Uint8Array([...both.block.vertices, ...under]);
    const indices = new Uint32Array([...both.block.indices, ...both.block.indices.map((i) => i + corners)]);
    const sides = simplifyBlock({ ...both.block, vertices, indices }, [[0, indices.length, 0, 0, 50, 50, 0, 0]]);
    const [start, length] = sides.ranges[0][3];
    const upper = sides.indices.subarray(start, start + length).filter((vertex) => vertex < corners);
    expect(upper).toHaveLength(length / 2);
  });

  it('has finer versions of dense edges than of faces', () => {
    const { block, mesh } = plate(2000, 100);
    const [[finest, next]] = simplifyBlock({ ...block, indices: new Uint32Array(0) }, [[0, 0, ...mesh.slice(2)] as MeshRange]).ranges;
    expect(finest[1]).toBe(AS_BEFORE);
    expect(finest[3]).toBeLessThan(mesh[3] / 2);
    expect(next[3]).toBeLessThan(finest[3] / 2);
  });

  it('stores nothing for meshes that are simple already', () => {
    const { block, mesh } = plate(1, 100);
    const simple = simplifyBlock(block, [mesh, [0, 0, 0, 0, 0, 0, 0, 0]]);
    expect(simple.ranges[0].map((range) => [range[1], range[3]])).toEqual(CELLS.map(() => [AS_BEFORE, AS_BEFORE]));
    expect(simple.indices.length + simple.edges.length).toBe(0);
  });

  it('puts versions of the same kind next to each other, to draw them in one go', () => {
    const { block, mesh } = plate(200, 100);
    const { ranges } = simplifyBlock(block, [mesh, mesh]);
    ranges[0].slice(1).forEach(([first, count, firstEdge, edgeCount], i) => {
      expect(ranges[1][i + 1][0]).toBe(first + count);
      if (edgeCount !== AS_BEFORE) expect(ranges[1][i + 1][2]).toBe(firstEdge + edgeCount);
    });
  });
});

describe('SimpleVersions', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  const ranges: SimpleBlock['ranges'] = [
    [
      [0, AS_BEFORE, 0, AS_BEFORE],
      [0, 30, 0, 8],
      [30, AS_BEFORE, 8, AS_BEFORE],
      [30, AS_BEFORE, 8, AS_BEFORE],
      [30, 6, 8, AS_BEFORE],
    ],
  ];
  const simple: SimpleBlock = { indices: new Uint32Array(36), edges: new Uint32Array(8), ranges };
  const sceneOf = (count: number): ModelScene => ({
    info: {
      version: '',
      yUp: false,
      transparent: false,
      bounds: [0, 0, 0, 1, 1, 1],
      notes: [],
      nodes: [],
      meshes: Array.from({ length: count }, (_, i): MeshRange => [0, 300, 0, 80, 1, 1, 1, i]),
    },
    blocks: Array.from({ length: count }, () => plate(1, 1).block),
    matrices: new Float32Array(0),
    links: new Uint32Array(0),
  });
  /** The GPU with a pool for each `size` blocks. */
  const gpu = ({ blocks }: ModelScene, size = 1) => {
    const arrays = { faces: 'faces', lines: 'lines', buffers: [] } as unknown as Arrays;
    const pools = blocks.flatMap((_, i) => (i % size ? [] : [{ blocks: blocks.slice(i, i + size) } as unknown as Pool]));
    return {
      placeOf: (block: ModelBlock) => ({ pool: pools.find((pool) => pool.blocks.includes(block))! }) as Place,
      addSimple: vi.fn(() => arrays),
      release: vi.fn(),
    };
  };

  it('gives the simplest version that looks the same at a size', async () => {
    vi.spyOn(client, 'simplifyModelBlock').mockResolvedValue(simple);
    const scene = sceneOf(2);
    const versions = new SimpleVersions(gpu(scene, 2));
    const [block, other] = scene.blocks;
    expect(versions.find(block, 0, 5, 0)).toBeNull();
    expect(versions.areReady(scene.blocks)).toBe(false);
    await new Promise<void>((done) => versions.make(scene, () => 1, done));
    expect(versions.areReady(scene.blocks)).toBe(true);
    expect(versions.find(block, 0, 5, 0)).toEqual([30, 6, 'faces']);
    // One that is not there is drawn like the one before it.
    expect(versions.find(block, 0, 20, 0)).toEqual([0, 30, 'faces']);
    expect(versions.find(block, 0, 20, 2)).toEqual([0, 8, 'lines']);
    expect(versions.find(block, 0, 500, 0)).toBeNull();
    // The next block follows in the same arrays.
    expect(versions.find(other, 0, 5, 0)).toEqual([66, 6, 'faces']);
    expect(versions.find(other, 0, 20, 2)).toEqual([8, 8, 'lines']);
  });

  it('starts where it saves most, and stops when the model goes', async () => {
    const asked: unknown[] = [];
    const answers: (() => void)[] = [];
    vi.spyOn(client, 'simplifyModelBlock').mockImplementation((block) => {
      asked.push(block);
      return new Promise((resolve) => answers.push(() => resolve(simple)));
    });
    const scene = sceneOf(6);
    const { addSimple, release, placeOf } = gpu(scene);
    const versions = new SimpleVersions({ addSimple, release, placeOf });
    const done = vi.fn();
    versions.make(scene, (mesh) => mesh, done);
    expect(asked).toEqual([5, 4, 3, 2].map((i) => scene.blocks[i]));
    answers[0]();
    await vi.waitFor(() => expect(asked).toHaveLength(5));
    versions.keep(new Set());
    expect(release).toHaveBeenCalledTimes(1);
    answers.slice(1).forEach((answer) => answer());
    await new Promise((resolve) => setTimeout(resolve));
    expect(addSimple).toHaveBeenCalledTimes(1);
    expect(asked).toHaveLength(5);
    expect(done).not.toHaveBeenCalled();
  });
});
