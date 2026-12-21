import { describe, expect, it } from 'vitest';
import { Assembly, fileKey, Growing, mergeParts, readParts } from '../../src/renderers/model/shared/assembly';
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

describe('Growing', () => {
  it('puts the shares of several workers together', () => {
    const own = part([{ name: 'Top' }, { name: 'A', parent: 0 }, { name: 'B', parent: 0, hidden: true }], 1);
    own.info.surfaces = [0, 10];
    const shown = part([], 0, 20);
    shown.info.surfaces = [2, 8];
    const growing = new Growing();
    growing.add(own);
    growing.addShare(shown);
    growing.addShare(part([], 2, 500));
    const whole = growing.scene();
    expect([...whole.links]).toEqual([0, 1, 7, 1, 0, 7, 2, 2, 7]);
    expect(whole.info.meshes.map((mesh) => mesh[7])).toEqual([0, 1, 2]);
    // The hidden one does not count.
    expect(whole.info.bounds).toEqual([-1, -1, -1, 21, 1, 1]);
    expect([whole.matrices[3], whole.matrices[15], whole.matrices[27]]).toEqual([-10, 10, 490]);
    expect(whole.info.notes).toEqual(['2 of 20 surfaces could not be drawn.']);
    expect(whole.info.surfaces).toBeUndefined();
  });

  it('grows by what the engine reads, with shares in between', () => {
    const growing = new Growing();
    const outline = assembly([{ name: 'Top' }, { name: 'A', parent: 0 }]);
    growing.add(outline);
    expect(growing.isVisible).toBe(false);
    growing.addShare(part([], 1, 20));
    expect(growing.isVisible).toBe(true);
    const first = part([{ name: 'B', parent: 0 }], 2);
    first.info.after = 2;
    growing.add(first);
    // The engine counts its own meshes and blocks; this one shows its first again.
    const second = part([], 1, 5);
    Object.assign(second.info, { after: 3, meshes: [[0, 3, 0, 2, 1, 1, 1, 1]], turned: [2], bare: [0] });
    second.matrices = new Float32Array([...at(0), ...at(1)]);
    second.links = new Uint32Array([1, 1, 7, 0, 1, 7]);
    growing.add(second);
    const whole = growing.scene();
    expect(whole.info.nodes.map(({ name, hidden = false }) => [name, hidden])).toEqual([
      ['Top', false],
      ['A', false],
      ['B', true],
    ]);
    expect([...whole.links]).toEqual([0, 1, 7, 1, 2, 7, 2, 1, 7, 1, 1, 7]);
    expect(whole.info.meshes.map((mesh) => mesh[7])).toEqual([0, 1, 2]);
    expect(whole.info.meshes.map((mesh) => mesh[3])).toEqual([2, 0, 2]);
    expect(whole.blocks).toHaveLength(3);
    for (const key of ['after', 'turned', 'bare']) expect(whole.info).not.toHaveProperty(key);
  });

  it('gets other nodes after a draft, and keeps the geometry', () => {
    const growing = new Growing();
    const draft = part([{ name: 'For now' }], 0, 50);
    draft.info.draft = true;
    growing.add(draft);
    const before = growing.scene();
    expect(before.info.draft).toBe(true);
    const last = assembly([{ name: 'Top' }, { name: 'A', parent: 0 }]);
    Object.assign(last.info, { after: 0, turned: [], bounds: [-1, -1, -1, 1, 1, 1] });
    last.matrices = new Float32Array(at(0));
    last.links = new Uint32Array([0, 1, 7]);
    growing.add(last);
    const whole = growing.scene();
    expect(whole.blocks[0]).toBe(before.blocks[0]);
    expect(whole.info.meshes).toHaveLength(1);
    expect(whole.info.nodes).toEqual([{ name: 'Top' }, { name: 'A', parent: 0 }]);
    expect([...whole.links]).toEqual([0, 1, 7]);
    expect(whole.matrices).toHaveLength(12);
    expect(whole.info.draft).toBeUndefined();
  });

  it('keeps the same model on the screen, unless the engine starts again', () => {
    const growing = new Growing();
    growing.add(part([{ name: 'Outline' }], 0));
    const before = growing.scene();
    const more = part([{ name: 'A' }], 1);
    Object.assign(more.info, { after: 1, meshes: [[0, 3, 0, 2, 1, 1, 1, 1]], bounds: [0, 0, 0, 8, 8, 8] });
    more.links = new Uint32Array([1, 1, 7]);
    growing.add(more);
    expect(growing.scene().blocks[0]).toBe(before.blocks[0]);
    expect(growing.scene().info.bounds).toEqual([0, 0, 0, 8, 8, 8]);
    growing.add(part([{ name: 'Exact' }], 0));
    const whole = growing.scene();
    expect(whole.blocks[0]).not.toBe(before.blocks[0]);
    expect(whole.info.nodes).toEqual([{ name: 'Exact' }]);
    expect([...whole.links]).toEqual([0, 0, 7]);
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
