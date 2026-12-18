import { describe, expect, it } from 'vitest';
import { Assembly, fileKey, joinShares, mergeParts, readParts } from '../../src/renderers/model/shared/assembly';
import { VERTEX_STRIDE, type ModelNode, type ModelScene } from '../../src/renderers/model/shared/protocol';

const at = (x: number, y = 0, z = 0) => [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z];

/** One triangle in a 2x2x2 box around `center`, shown by the node `owner`. */
function part(nodes: ModelNode[], owner: number, center = 0): ModelScene {
  return {
    info: {
      version: 'test',
      yUp: false,
      transparent: false,
      bounds: [center - 1, -1, -1, center + 1, 1, 1],
      notes: [],
      meshes: [[0, 3, 0, 2, 1, 1, 1, 0]],
      nodes,
    },
    blocks: [
      { vertices: new Uint8Array(3 * VERTEX_STRIDE), indices: new Uint32Array([0, 1, 2]), edges: new Float32Array(6) },
    ],
    matrices: new Float32Array(at(0)),
    links: new Uint32Array([0, owner, 7]),
  };
}

function assembly(nodes: ModelNode[]): ModelScene {
  const empty = part(nodes, 0);
  return {
    ...empty,
    info: { ...empty.info, bounds: [0, 0, 0, 0, 0, 0], meshes: [] },
    blocks: [],
    matrices: new Float32Array(),
    links: new Uint32Array(),
  };
}

describe('fileKey', () => {
  it('ignores folders and case', () => {
    expect(fileKey('C:\\work\\Bolt.SLDPRT')).toBe('bolt.sldprt');
    expect(fileKey('parts/bolt.sldprt')).toBe('bolt.sldprt');
  });
});

describe('mergeParts', () => {
  const root = assembly([
    { name: 'Top' },
    { name: 'Left', parent: 0, missing: 'bolt.prt', placement: at(-10) },
    { name: 'Right', parent: 0, missing: 'BOLT.prt', placement: at(10) },
    { name: 'Gone', parent: 0, missing: 'gone.prt', placement: at(50) },
  ]);
  // The part's own coordinates are 5 away from its zero point.
  const merged = mergeParts(root, new Map([['bolt.prt', part([{ name: 'bolt' }], 0, 5)]]));

  it('places one mesh twice', () => {
    expect(merged.info.meshes).toHaveLength(1);
    expect([...merged.links]).toEqual([0, 1, 7, 0, 2, 7]);
    expect(merged.info.bounds).toEqual([-6, -1, -1, 16, 1, 1]);
    expect([merged.matrices[3], merged.matrices[15]]).toEqual([-10, 10]);
  });

  it('keeps the names of the assembly and what is still missing', () => {
    expect(merged.info.nodes.map((node) => [node.name, node.missing])).toEqual([
      ['Top', undefined],
      ['Left', undefined],
      ['Right', undefined],
      ['Gone', 'gone.prt'],
    ]);
  });

  it('follows assemblies in assemblies and shifts what refers to buffers', () => {
    const outer = part([{ name: 'Top' }, { name: 'Sub', parent: 0, missing: 'sub.asm', placement: at(100) }], 0);
    const deep = mergeParts(
      outer,
      new Map([
        ['sub.asm', root],
        ['bolt.prt', part([{ name: 'a' }, { name: 'b' }], 1)],
      ]),
    );
    expect(deep.info.nodes.map((node) => [node.name, node.parent])).toEqual([
      ['Top', undefined],
      ['Sub', 0],
      ['Left', 1],
      ['Right', 1],
      ['Gone', 1],
      ['a', 2],
      ['b', 2],
      ['a', 3],
      ['b', 3],
    ]);
    expect(deep.info.meshes.map((mesh) => mesh[7])).toEqual([0, 1]);
    expect(deep.blocks[0]).toBe(outer.blocks[0]); // not copied
    expect(deep.info.bounds.slice(0, 4)).toEqual([-1, -1, -1, 111]);
    expect(deep.info.nodes[4].placement).toEqual(at(150));
  });

  it('gives parts the colour that the outermost assembly sets', () => {
    const red = 0xff0000ff;
    const glass = 0x40ffffff;
    const inner = assembly([{ name: 'Bolt', missing: 'bolt.prt', color: red }]);
    const outer = assembly([
      { name: 'As made', missing: 'inner.asm' },
      { name: 'Glass', missing: 'inner.asm', color: glass },
    ]);
    const { links, info } = mergeParts(
      outer,
      new Map([
        ['inner.asm', inner],
        ['bolt.prt', part([{ name: 'bolt' }], 0)],
      ]),
    );
    expect([links[2], links[5]]).toEqual([red, glass]);
    expect(info.transparent).toBe(true);
  });

  it('stops at an assembly that contains itself', () => {
    const loop = assembly([{ name: 'Loop' }, { name: 'Again', parent: 0, missing: 'loop.asm', placement: at(1) }]);
    expect(mergeParts(loop, new Map([['loop.asm', loop]])).info.nodes).toHaveLength(2);
  });
});

describe('Assembly', () => {
  it('grows part by part and keeps the numbers of its nodes', () => {
    const root = assembly([
      { name: 'Top' },
      { name: 'Sub', parent: 0, missing: 'sub.asm', placement: at(100) },
      { name: 'Bolt', parent: 0, missing: 'bolt.prt', placement: at(-5) },
    ]);
    const whole = new Assembly(root);
    whole.add('bolt.prt', part([{ name: 'bolt' }], 0));
    const first = whole.scene();
    expect([...first.links]).toEqual([0, 2, 7]);
    expect(first.info.nodes[1].missing).toBe('sub.asm');
    // Its bolt is known already.
    whole.add('sub.asm', assembly([{ name: 'S' }, { name: 'B', parent: 0, missing: 'bolt.prt', placement: at(1) }]));
    const second = whole.scene();
    expect([...second.links]).toEqual([0, 2, 7, 0, 3, 7]);
    expect(second.info.nodes.slice(0, 3).map(({ name }) => name)).toEqual(['Top', 'Sub', 'Bolt']);
    expect(second.info.nodes.some(({ missing }) => missing)).toBe(false);
    expect(second.blocks).toEqual(first.blocks);
    expect(second.info.bounds).toEqual([-6, -1, -1, 102, 1, 1]);
  });
});

describe('joinShares', () => {
  it('puts the shares of several workers back together', () => {
    const own = part([{ name: 'Top' }, { name: 'A', parent: 0 }, { name: 'B', parent: 0, hidden: true }], 1);
    own.info.surfaces = [0, 10];
    const shown = part([], 0, 20);
    shown.info.surfaces = [2, 8];
    const whole = joinShares([own, shown, part([], 2, 500)]);
    expect([...whole.links]).toEqual([0, 1, 7, 1, 0, 7, 2, 2, 7]);
    expect(whole.info.meshes.map((mesh) => mesh[7])).toEqual([0, 1, 2]);
    // The hidden one does not count.
    expect(whole.info.bounds).toEqual([-1, -1, -1, 21, 1, 1]);
    expect([whole.matrices[3], whole.matrices[15], whole.matrices[27]]).toEqual([-10, 10, 490]);
    expect(whole.info.notes).toEqual(['2 of 20 surfaces could not be drawn.']);
    expect(whole.info.surfaces).toBeUndefined();
  });
});

describe('readParts', () => {
  it('reads every file once, also those of the parts', async () => {
    const root = assembly([
      { name: 'A', missing: 'a.asm' },
      { name: 'B', missing: 'C:\\x\\A.asm' },
      { name: 'C', missing: 'none.prt' },
    ]);
    const files: Record<string, ModelScene> = {
      'a.asm': assembly([{ name: 'P', missing: 'D:\\parts\\p.prt' }]),
      'p.prt': part([{ name: 'p' }], 0),
    };
    const asked: string[] = [];
    const steps: string[] = [];
    const parts = await readParts(
      root,
      async (file) => {
        asked.push(file);
        return files[file] ?? null;
      },
      2,
      (done, known) => steps.push(`${done}/${known}`),
    );
    expect(asked).toEqual(['a.asm', 'none.prt', 'p.prt']);
    expect([...parts.keys()]).toEqual(['a.asm', 'p.prt']);
    expect(steps.at(-1)).toBe('3/3');
  });
});
