import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ENGINES, type Engine } from '../../src/renderers/model/engines';
import { engineFor } from '../../src/renderers/model/formats';
import { formatFamily, formatFromName } from '../../src/core/formats';
import { Growing } from '../../src/renderers/model/shared/assembly';
import { MATRIX_SIZE, type ModelScene } from '../../src/renderers/model/shared/protocol';

const MODELS = join(import.meta.dirname, '../../src/renderers/model');
const SAMPLES = join(import.meta.dirname, '../../demo/public/samples');

function sceneOf(model: ReturnType<Engine['open']>): ModelScene {
  const info = JSON.parse(model.info());
  const arrays = model.takeBlocks();
  const blocks = [];
  for (let i = 0; i < arrays.length; i += 3) {
    blocks.push({ vertices: arrays[i], indices: arrays[i + 1], edges: arrays[i + 2] });
  }
  const scene = { info, blocks, matrices: model.takeMatrices(), links: model.takeLinks() } as ModelScene;
  model.free();
  return scene;
}

/** What is drawn, whatever the numbers of the meshes and blocks: per placed mesh its part, place and size. */
function drawn({ info, blocks, links, matrices }: ModelScene) {
  const center = [0, 1, 2].map((k) => (info.bounds[k] + info.bounds[k + 3]) / 2);
  const rows = [];
  for (let i = 0; i < links.length / 3; i++) {
    const [first, count, firstEdge, edges, , , , block] = info.meshes[links[3 * i]];
    const at = [...matrices.subarray(i * MATRIX_SIZE, (i + 1) * MATRIX_SIZE)];
    const place = at.map((v, k) => Math.round((k % 4 === 3 ? v + center[(k - 3) / 4] : v) * 100) / 100 + 0);
    // Indices count from the start of the block, which is another one now.
    const indices = blocks[block].indices.subarray(first, first + count);
    const base = indices.reduce((least, index) => Math.min(least, index), Infinity);
    const shape = indices.reduce((sum, index, k) => (sum * 31 + (index - base) * (k % 7)) % 1e9, 0);
    const lines = blocks[block].edges.subarray(firstEdge * 3, (firstEdge + edges) * 3);
    rows.push([links[3 * i + 1], links[3 * i + 2], count, edges, shape, lines.length, ...place].join(' '));
  }
  return rows.sort();
}

async function load(name: string): Promise<Engine> {
  const engine = await ENGINES[name]();
  await engine.default({
    module_or_path: await WebAssembly.compile(readFileSync(join(MODELS, name, `engine/${name}_bg.wasm`))),
  });
  return engine;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe.each(Object.keys(ENGINES))('%s', (name) => {
  const assets = join(MODELS, name, 'rust/assets');
  const files = readdirSync(assets).map((file) => join(assets, file));
  for (const file of readdirSync(SAMPLES)) {
    const format = formatFromName(file);
    const path = join(SAMPLES, file);
    const data = () => new Uint8Array(readFileSync(path)).buffer;
    if (format && formatFamily(format) === 'model' && engineFor(format, data()).engine === name) files.push(path);
  }

  it('gives the same model in parts as in one go', async () => {
    const engine = await load(name);
    for (const file of files) {
      const bytes = new Uint8Array(readFileSync(file));
      engine.onLook(undefined);
      const whole = sceneOf(engine.open(bytes));
      expect(whole.info.after).toBeUndefined();

      // Each time the engine asks for it, it is time for the next look.
      let now = 0;
      vi.spyOn(Date, 'now').mockImplementation(() => (now += 1000));
      const growing = new Growing();
      let looks = 0;
      engine.onLook((part) => {
        growing.add(sceneOf(part));
        growing.scene();
        looks++;
      });
      growing.add(sceneOf(engine.open(bytes)));
      engine.onLook(undefined);
      vi.restoreAllMocks();

      // Of a single body there is nothing to see before the end.
      if (whole.links.length > 3) expect(looks, file).toBeGreaterThan(0);
      const grown = growing.scene();
      expect(grown.info.nodes).toEqual(whole.info.nodes);
      expect(grown.info.notes).toEqual(whole.info.notes);
      expect(grown.info.bounds).toEqual(whole.info.bounds);
      expect(grown.info.transparent).toBe(whole.info.transparent);
      expect(drawn(grown)).toEqual(drawn(whole));
    }
  });
});
