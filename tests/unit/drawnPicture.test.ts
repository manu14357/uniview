// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileSource } from '../../src/core/types';
import { drawPicture, type DrawOptions } from '../../src/preview/drawnPicture';
import type { ModelFile } from '../../src/preview/readPreview';

const openModel = vi.hoisted(() => vi.fn());
const destroyed = vi.hoisted(() => vi.fn());
const recalled = vi.hoisted(() => vi.fn());
vi.mock('../../src/renderers/model/shared/remembered', async (original) => ({ ...(await original<object>()), recallModel: recalled }));
vi.mock('../../src/renderers/model/shared/modelClient', () => ({ openModel }));
vi.mock('../../src/renderers/model/shared/ModelView', () => ({
  ModelView: class {
    setScene() {}
    setParts() {}
    picture = async () => ({ width: 4, height: 4, close: () => undefined });
    destroy = destroyed;
  },
}));
vi.mock('../../src/preview/picture', async (original) => ({ ...(await original<object>()), contentOf: (image: unknown) => ({ image }) }));

interface Node {
  name: string;
  missing?: string;
  hidden?: boolean;
}
const scene = (nodes: Node[] = [{ name: 'a' }], meshes: unknown[] = [[0, 3, 0, 0, 1, 1, 1, 0]]) => ({
  scene: {
    info: { meshes, nodes, notes: [], bounds: [0, 0, 0, 1, 1, 1] },
    blocks: [{}],
    matrices: new Float32Array(12),
    links: new Uint32Array([0, 0, 0]),
  },
});
const model: ModelFile = { name: 'a.stp', format: 'step', size: 3 };
const draw = (options: Partial<DrawOptions> = {}, file: FileSource = new Uint8Array([1, 2, 3]), of = model) =>
  drawPicture(file, of, { fileName: 'a.stp', theme: 'light', most: 1000, signal: new AbortController().signal, ...options });
const settled = () => new Promise((done) => setTimeout(done, 20));

beforeEach(() => {
  openModel.mockReset().mockResolvedValue(scene());
  destroyed.mockClear();
  recalled.mockReset().mockResolvedValue(null);
});

describe('drawPicture', () => {
  it('draws the model, gives the view back and leaves the bytes of the page alone', async () => {
    const file = new Uint8Array([1, 2, 3]);
    expect(await draw({}, file)).not.toBeNull();
    expect(openModel.mock.calls[0][2]).not.toBe(file.buffer);
    expect(destroyed).toHaveBeenCalledTimes(1);
    expect(document.body.children).toHaveLength(0);
  });

  it.each([
    ['there is nothing to draw', scene([{ name: 'a' }], [])],
    ['parts of it are in files that nobody has', scene([{ name: 'a' }, { name: 'b', missing: 'b.stp' }])],
  ])('gives none if %s', async (_, answer) => {
    openModel.mockResolvedValue(answer);
    expect(await draw()).toBeNull();
    expect(destroyed).not.toHaveBeenCalled();
  });

  it('reads no file that is larger than allowed', async () => {
    expect(await draw({ most: 2 })).toBeNull();
    expect(openModel).not.toHaveBeenCalled();
  });

  it('draws a large model that was opened before without its file', async () => {
    const large: ModelFile = { ...model, size: 5e8, identity: 'version 1' };
    expect(await draw({}, 'https://example.com/a.stp', large)).toBeNull();
    recalled.mockResolvedValue({ format: 'step', fileSize: 5e8, ...scene() });
    expect(await draw({}, 'https://example.com/a.stp', large)).not.toBeNull();
    expect(openModel).not.toHaveBeenCalled();
  });

  describe('of an assembly', () => {
    const assembly = scene([{ name: 'top' }, { name: 'b', missing: 'C:\\parts\\b.stp' }, { name: 'c', missing: 'c.stp' }, { name: 'd', missing: 'd.stp', hidden: true }]);
    const part = (size: number) => new Uint8Array(size).fill(32);

    it('draws the parts that are in other files too, but does not look for hidden ones', async () => {
      openModel.mockResolvedValueOnce(assembly);
      const resolveFile = vi.fn(async () => part(10));
      expect(await draw({ resolveFile })).not.toBeNull();
      expect(resolveFile.mock.calls).toEqual([
        ['b.stp', { path: 'C:\\parts\\b.stp' }],
        ['c.stp', { path: 'c.stp' }],
      ]);
      expect(openModel).toHaveBeenCalledTimes(3);
    });

    it.each([
      ['one of them is not there', async (name: string) => (name === 'b.stp' ? part(10) : null)],
      ['one of them cannot be read', async (name: string) => (name === 'b.stp' ? part(10) : Promise.reject(new Error('gone')))],
      ['they are larger than allowed together', async () => part(600)],
    ])('gives none if %s', async (_, resolveFile) => {
      openModel.mockResolvedValueOnce(assembly);
      expect(await draw({ resolveFile })).toBeNull();
      expect(destroyed).not.toHaveBeenCalled();
    });
  });

  it('draws two at a time, goes on after a failure, and skips what was closed meanwhile', async () => {
    const answers: { resolve: (value: unknown) => void; reject: (cause: Error) => void }[] = [];
    openModel.mockImplementation(() => new Promise((resolve, reject) => answers.push({ resolve, reject })));
    const closed = new AbortController();
    const drawings = [draw(), draw(), draw({ signal: closed.signal }), draw()].map((drawing) => drawing.then(() => 'drawn', () => 'failed'));
    await settled();
    expect(answers).toHaveLength(2);
    closed.abort();
    answers[0].reject(new Error('damaged'));
    await settled();
    expect(answers).toHaveLength(3);
    answers[1].resolve(scene());
    answers[2].resolve(scene());
    expect(await Promise.all(drawings)).toEqual(['failed', 'drawn', 'failed', 'drawn']);
  });
});
