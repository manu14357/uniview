import { describe, expect, it } from 'vitest';
import { cameraBasis, dot, nearestAngle, targetAround, viewFrom, type Vec3 } from '../../src/renderers/model/shared/camera';
import { glassMeshes } from '../../src/renderers/model/shared/glass';
import { boxOf, outerOf, partScene } from '../../src/renderers/model/shared/partScene';
import type { ModelNode, ModelScene } from '../../src/renderers/model/shared/protocol';

const at = (x: number) => [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0];

/** One block with two triangles, each a mesh with an edge, and a mesh that is only a line. */
function assembly(nodes: ModelNode[], placed: [mesh: number, node: number, x: number][]): ModelScene {
  const vertices = new Uint8Array(6 * 20).map((_, i) => Math.floor(i / 20));
  return {
    info: {
      version: 'Test',
      yUp: true,
      transparent: false,
      bounds: [90, -1, -1, 110, 1, 1],
      notes: ['A note.'],
      meshes: [
        [0, 3, 0, 2, 1, 1, 1, 0],
        [3, 3, 2, 2, 2, 1, 1, 0],
        [6, 0, 0, 4, 1, 1, 1, 0],
      ],
      nodes,
    },
    blocks: [{ vertices, indices: new Uint32Array([0, 1, 2, 5, 4, 3]), edges: new Float32Array(12).map((_, i) => i) }],
    matrices: new Float32Array(placed.flatMap(([, , x]) => at(x))),
    links: new Uint32Array(placed.flatMap(([mesh, node]) => [mesh, node, 7])),
  };
}

const NODES: ModelNode[] = [
  { name: 'Top' },
  { name: 'Group', parent: 0 },
  { name: 'A', parent: 1 },
  { name: 'B', parent: 1, hidden: true },
  { name: 'C', parent: 0 },
];

describe('partScene', () => {
  const whole = assembly(NODES, [
    [0, 2, -5],
    [1, 2, 3],
    [1, 3, 0],
    [0, 4, 9],
  ]);

  it('places only the part, around its own centre, with the geometry of the whole', () => {
    const part = partScene(whole, 4)!;
    expect([...part.links]).toEqual([0, 4, 7]);
    expect(part.info.bounds).toEqual([108, -1, -1, 110, 1, 1]);
    expect([...part.matrices]).toEqual(at(0));
    // Not a copy: a part can be nearly as large as the model.
    expect(part.blocks).toBe(whole.blocks);
    expect(part.info.meshes).toBe(whole.info.meshes);
    expect([part.info.yUp, part.info.notes]).toEqual([true, []]);
  });

  it('shows a group without what is hidden in it', () => {
    expect([...partScene(whole, 1)!.links]).toEqual([0, 2, 7, 1, 2, 7]);
    // One that is chosen itself is shown.
    expect([...partScene(whole, 3)!.links]).toEqual([1, 3, 7]);
  });

  it('is not there for everything, nor for nothing', () => {
    const visible = NODES.map(({ hidden: _hidden, ...node }) => node);
    expect(partScene(assembly(visible, [[0, 2, 0], [0, 4, 0]]), 0)).toBeNull();
    expect(partScene(assembly(visible, [[0, 2, 0]]), 2)).toBeNull();
    expect(partScene(assembly(visible, [[0, 2, 0]]), 4)).toBeNull();
    expect(boxOf(whole, NODES.map(() => false))).toBeNull();
  });
});

describe('the assembly that a part is in', () => {
  // Top > Group > (Wrapper > A), B; and C beside the group.
  const nodes: ModelNode[] = [
    { name: 'Top' },
    { name: 'Group', parent: 0 },
    { name: 'Wrapper', parent: 1 },
    { name: 'A', parent: 2 },
    { name: 'B', parent: 1 },
    { name: 'C', parent: 0 },
  ];
  const scene = assembly(nodes, [
    [0, 3, 0],
    [0, 4, 2],
    [0, 5, 4],
  ]);

  it('passes over levels with only that part in them', () => {
    expect([outerOf(scene, 3), outerOf(scene, 2), outerOf(scene, 4)]).toEqual([1, 1, 1]);
  });

  it('is none when that is the whole model', () => {
    expect([outerOf(scene, 1), outerOf(scene, 5), outerOf(scene, 0)]).toEqual([null, null, null]);
  });
});

describe('glassMeshes', () => {
  it('finds the meshes with a colour to see through', () => {
    const { blocks, info } = assembly([], []);
    const [block] = blocks;
    const alphas = (values: number[]) => ({
      ...block,
      vertices: new Uint8Array(6 * 20).map((_, i) => (i % 20 === 19 ? values[Math.floor(i / 20)] : 0)),
    });
    // 0 stands for no colour of its own, which is a solid one.
    expect([...glassMeshes(alphas([0, 255, 253, 0, 255, 254]), info.meshes)]).toEqual([]);
    expect([...glassMeshes(alphas([255, 255, 255, 255, 80, 255]), info.meshes)]).toEqual([3]);
  });
});

describe('the camera', () => {
  it('looks from a side of the cube', () => {
    const cases: [Vec3, Vec3][] = [
      [[0, -1, 0], [1, 0, 0]],
      [[1, 0, 0], [0, 1, 0]],
      [[0, 0, 1], [1, 0, 0]],
      [[0, 0, -1], [1, 0, 0]],
    ];
    for (const [from, right] of cases) {
      const basis = cameraBasis(...viewFrom(from), false);
      from.forEach((v, k) => expect(basis.back[k]).toBeCloseTo(v));
      right.forEach((v, k) => expect(basis.right[k]).toBeCloseTo(v));
    }
  });

  it('keeps the point it turns around at its place on the screen', () => {
    const [pivot, target]: Vec3[] = [
      [10, -4, 7],
      [1, 2, 3],
    ];
    const before = cameraBasis(0.3, 0.4, true);
    const after = cameraBasis(1.9, 2.5, true);
    const next = targetAround(pivot, target, before, after);
    for (const axis of ['right', 'up', 'back'] as const) {
      const offset = (from: Vec3) => pivot.map((v, k) => v - from[k]) as Vec3;
      expect(dot(offset(next), after[axis])).toBeCloseTo(dot(offset(target), before[axis]));
    }
  });

  it('goes the short way round', () => {
    expect(nearestAngle(3.1, -3.1)).toBeCloseTo(2 * Math.PI - 3.1);
    expect(nearestAngle(0.1, 0.2)).toBeCloseTo(0.2);
    expect(nearestAngle(-20, 0)).toBeCloseTo(-6 * Math.PI);
  });
});
