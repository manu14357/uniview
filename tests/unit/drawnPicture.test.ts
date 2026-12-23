// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { drawPicture } from '../../src/preview/drawnPicture';

const openModel = vi.hoisted(() => vi.fn());
const destroyed = vi.hoisted(() => vi.fn());
vi.mock('../../src/renderers/model/shared/modelClient', () => ({ openModel }));
vi.mock('../../src/renderers/model/shared/ModelView', () => ({
  ModelView: class {
    setScene() {}
    setParts() {}
    picture = async () => ({ width: 4, height: 4, close: () => undefined });
    destroy = destroyed;
  },
}));
vi.mock('../../src/preview/picture', () => ({ contentOf: (image: unknown) => ({ image }) }));

const scene = (nodes: { name: string; missing?: string }[] = [{ name: 'a' }], meshes: unknown[] = [[]]) => ({ scene: { info: { meshes, nodes } } });
const model = { name: 'a.stp', format: 'step', size: 3, picture: null } as const;
const draw = (signal = new AbortController().signal, file = new Uint8Array([1, 2, 3])) =>
  drawPicture(file, model, { fileName: 'a.stp', theme: 'light', signal });
const settled = () => new Promise((done) => setTimeout(done, 20));

beforeEach(() => {
  openModel.mockReset().mockResolvedValue(scene());
  destroyed.mockClear();
});

describe('drawPicture', () => {
  it('draws the model, gives the view back and leaves the bytes of the page alone', async () => {
    const file = new Uint8Array([1, 2, 3]);
    expect(await draw(undefined, file)).not.toBeNull();
    expect(openModel.mock.calls[0][2]).not.toBe(file.buffer);
    expect(destroyed).toHaveBeenCalledTimes(1);
    expect(document.body.children).toHaveLength(0);
  });

  it.each([
    ['there is nothing to draw', scene([{ name: 'a' }], [])],
    ['parts of it are in other files', scene([{ name: 'a' }, { name: 'b', missing: 'b.stp' }])],
  ])('gives none if %s', async (_, answer) => {
    openModel.mockResolvedValue(answer);
    expect(await draw()).toBeNull();
    expect(destroyed).not.toHaveBeenCalled();
  });

  it('draws two at a time, goes on after a failure, and skips what was closed meanwhile', async () => {
    const answers: { resolve: (value: unknown) => void; reject: (cause: Error) => void }[] = [];
    openModel.mockImplementation(() => new Promise((resolve, reject) => answers.push({ resolve, reject })));
    const closed = new AbortController();
    const drawings = [draw(), draw(), draw(closed.signal), draw()].map((drawing) => drawing.then(() => 'drawn', () => 'failed'));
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
