import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { fileSet } from '../../demo/files';
import { ENGINES, type Engine } from '../../src/renderers/model/engines';
import { gather as gatherGltf } from '../../src/renderers/model/gltf/gather';
import type { ModelScene } from '../../src/renderers/model/shared/protocol';
import { gather as gatherUsd } from '../../src/renderers/model/usd/gather';

const MODELS = join(import.meta.dirname, '../../src/renderers/model');
const bytes = (text: string) => new TextEncoder().encode(text).buffer as ArrayBuffer;

let engine: Engine;
async function load(name: string) {
  engine = await ENGINES[name]();
  const wasm = readFileSync(join(MODELS, name, `engine/${name}_bg.wasm`));
  await engine.default({ module_or_path: await WebAssembly.compile(wasm) });
}
const open = async (file: ArrayBuffer) => {
  const model = engine.open(new Uint8Array(file));
  const scene = { info: JSON.parse(model.info()) } as ModelScene;
  model.free();
  return scene;
};
const size = ({ info: { bounds: b } }: ModelScene) => [b[3] - b[0], b[4] - b[1], b[5] - b[2]].map(Math.round);
const tools = (files: Record<string, string | ArrayBuffer>) => {
  const read = vi.fn(async (path: string) => {
    const file = files[path];
    return typeof file === 'string' ? bytes(file) : (file ?? null);
  });
  return { read, open: vi.fn(open) };
};

describe('OpenUSD scenes in many files', () => {
  beforeAll(() => load('usd'));
  const layer = (body: string, more = '') => `#usda 1.0\n(\n metersPerUnit = 1\n upAxis = "Z"\n ${more}\n)\n${body}`;

  it('are read together: what one file says about another holds', async () => {
    const root = bytes(layer('over "World" { over "Ball" { double radius = 3 } }', 'subLayers = [@./layout/set.usda@]'));
    const files = tools({
      // Only one of the two shapes is asked for, and its own unit does not count.
      'layout/set.usda': layer('def Xform "World" { def "Ball" ( references = @../parts/balls.usda@</Ball> ) {} }'),
      'parts/balls.usda': '#usda 1.0\n(\n metersPerUnit = 0.01\n)\ndef Sphere "Ball" {}\ndef Cube "Other" { double size = 90 }',
    });
    const alone = await open(root);
    expect(alone.info.nodes.map(({ missing }) => missing)).toContain('layout/set.usda');
    const { scene, asked } = await gatherUsd(alone, 'scene.usda', root, files);
    expect([...asked]).toEqual(['layout/set.usda', 'parts/balls.usda']);
    expect(size(scene)).toEqual([6000, 6000, 6000]);
    expect(scene.info.nodes.some(({ missing }) => missing)).toBe(false);
  });

  it('ask for each file once, and not for those of other kinds', async () => {
    const root = bytes(layer('def Cube "A" {}\ndef "B" ( references = [@b.usd@, @c.obj@] ) {}\ndef "C" ( payload = @b.usd@ ) {}'));
    const files = tools({});
    const alone = await open(root);
    const { scene } = await gatherUsd(alone, 'scene.usda', root, files);
    expect(files.read.mock.calls).toEqual([['b.usd']]);
    expect(files.open).not.toHaveBeenCalled();
    expect(scene).toBe(alone);
  });
});

describe('glTF files with their geometry in others', () => {
  beforeAll(() => load('gltf'));
  const file = JSON.stringify({
    asset: { version: '2.0' },
    nodes: [{ mesh: 0 }],
    scenes: [{ nodes: [0] }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, indices: 1 }] }],
    accessors: [
      { bufferView: 0, componentType: 5126, type: 'VEC3', count: 3 },
      { bufferView: 1, componentType: 5123, type: 'SCALAR', count: 3 },
    ],
    bufferViews: [
      { buffer: 0, byteLength: 36 },
      { buffer: 1, byteLength: 6 },
    ],
    buffers: [{ uri: 'data/my%20points.bin' }, { uri: 'faces.bin' }],
  });
  const points = new Float32Array([0, 0, 0, 2, 0, 0, 0, 1, 0]).buffer;
  const faces = new Uint16Array([0, 1, 2]).buffer;

  it.each([
    ['as they are', file],
    ['with a mark at the start', `\ufeff${file} `],
  ])('are shown with them, %s', async (_, text) => {
    const own = bytes(text);
    const alone = await open(own);
    expect(alone.info.nodes.map(({ missing }) => missing)).toEqual(['data/my points.bin', 'faces.bin']);
    const { scene } = await gatherGltf(alone, 'a.gltf', own, tools({ 'data/my points.bin': points, 'faces.bin': faces }));
    expect(size(scene)).toEqual([2000, 1000, 0]);
    const files = tools({ 'faces.bin': faces });
    expect((await gatherGltf(alone, 'a.gltf', own, files)).scene).toBe(alone);
    expect(files.open).not.toHaveBeenCalled();
  });
});

describe('files given to the demo together', () => {
  const given = (path: string) => {
    const file = new File(['x'], path.slice(path.lastIndexOf('/') + 1));
    Object.defineProperty(file, 'webkitRelativePath', { value: path });
    return file;
  };

  it('show the scene that the others belong to, and take parts from the folder that is named', () => {
    const [ball, box, main] = ['set/ball/geo.usd', 'set/box/geo.usd', 'set/set.usd'].map(given);
    const set = fileSet([ball, box, given('set/all.usd'), main])!;
    expect(set.main).toBe(main);
    expect(set.find('geo.usd', './box/geo.usd')).toBe(box);
    expect(set.find('GEO.usd', 'ball\\geo.usd')).toBe(ball);
    expect(set.find('none.usd', 'none.usd')).toBeUndefined();
  });
});
