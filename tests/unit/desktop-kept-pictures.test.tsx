// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Details } from '../../desktop/src/Details';
import type { Entry } from '../../desktop/src/entry';
import { pictureKey, tooMany } from '../../desktop/src/keptPictures';
import { loadPicture } from '../../desktop/src/pane/photos';
import { thumbnailOf } from '../../desktop/src/thumbnails';
import { Tile } from '../../desktop/src/Tile';

const app = vi.hoisted(() => ({ recall: vi.fn(), keep: vi.fn(), model: vi.fn(), draw: vi.fn(), properties: vi.fn() }));
vi.mock('../../desktop/src/keptPictures', async (original) => ({ ...(await original<object>()), recallPicture: app.recall, keepPicture: app.keep, WORTH_MS: 0 }));
vi.mock('../../src/preview/readPreview', () => ({ previewModel: app.model }));
vi.mock('../../src/preview/drawnPicture', () => ({ drawPicture: app.draw }));
vi.mock('../../desktop/src/api', async (original) => {
  const real = await original<typeof import('../../desktop/src/api')>();
  return { ...real, api: { ...real.api, properties: app.properties, findPart: async () => null } };
});
vi.mock('../../src', () => ({ UniView: () => <p>the viewer</p> }));

let count = 0;
/** Each test has files of its own: pictures stay in memory. */
const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\${++count}\\${name}`, isFolder: false, size: 5e6, modified: 1000, ...more });
const never = () => new AbortController().signal;
const bitmap = (width: number, height: number) => ({ width, height, close: vi.fn() });
const content = { x: 0, y: 0, width: 400, height: 300 };
let fetched: string[] = [];

beforeEach(() => {
  fetched = [];
  for (const mock of Object.values(app)) mock.mockReset();
  app.recall.mockResolvedValue(null);
  app.properties.mockResolvedValue([]);
  vi.stubGlobal('createImageBitmap', async (from: { width?: number; height?: number }, ...rest: (number | { resizeHeight?: number })[]) => {
    const { resizeHeight } = (rest.at(-1) ?? {}) as { resizeHeight?: number };
    const [width, height] = [from.width ?? 4000, from.height ?? 3000];
    return resizeHeight ? bitmap(Math.round((width / height) * resizeHeight), resizeHeight) : bitmap(width, height);
  });
  vi.stubGlobal('fetch', async (url: string) => {
    fetched.push(url);
    return { ok: true, blob: async () => ({ size: 5e6 }) };
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('pictures that are kept', () => {
  it('are of one version of a file, and say nothing of its path', () => {
    const file = entry('secret.stp');
    const key = pictureKey(file, 'model');
    expect(key).toMatch(/^[0-9a-f]{32}$/);
    expect(pictureKey({ ...file }, 'model')).toBe(key);
    for (const other of [pictureKey({ ...file, modified: 1001 }, 'model'), pictureKey({ ...file, size: 1 }, 'model'), pictureKey(file, 360), pictureKey(file, 960)]) expect(other).not.toBe(key);
  });

  it('go when there are too many, the ones used longest ago first', () => {
    const all = [5, 1, 4, 2, 3].map((used) => ({ key: `of day ${used}`, used, size: 10 }));
    expect(tooMany(all, 50)).toEqual([]);
    expect(tooMany(all, 40)).toEqual(['of day 1', 'of day 2']);
    expect(tooMany([], 40)).toEqual([]);
  });
});

describe('the picture of a model', () => {
  it('comes from the disk, and the file is not read', async () => {
    app.recall.mockResolvedValue({ blob: { width: 360, height: 270 }, background: 'white' });
    expect(await thumbnailOf(entry('a.stp'), 'light', never())).toMatchObject({ background: 'white', image: { width: 360 } });
    expect(app.model).not.toHaveBeenCalled();
  });

  it('is kept when it was drawn, with the colours it was drawn for', async () => {
    app.model.mockResolvedValue({});
    app.draw.mockResolvedValue({ image: bitmap(400, 300), content });
    expect(await thumbnailOf(entry('a.stp'), 'dark', never())).not.toBeNull();
    expect(app.keep).toHaveBeenCalledWith(expect.any(String), expect.anything(), { background: undefined, theme: 'dark' });
  });

  it('is not kept when it has parts, which may change', async () => {
    app.model.mockResolvedValue({});
    app.draw.mockImplementation(async (_url: string, _model: unknown, { resolveFile }: { resolveFile: (name: string, about: { path: string }) => Promise<unknown> }) => {
      await resolveFile('b.stp', { path: 'b.stp' });
      return { image: bitmap(400, 300), content };
    });
    expect(await thumbnailOf(entry('a.stp'), 'light', never())).not.toBeNull();
    expect(app.keep).not.toHaveBeenCalled();
  });

  it('is tried again after something went wrong', async () => {
    const file = entry('a.stp');
    app.model.mockRejectedValueOnce(new Error('the network is gone')).mockResolvedValue({ picture: { image: bitmap(400, 300), content } });
    await expect(thumbnailOf(file, 'light', never())).rejects.toThrow('network');
    expect(await thumbnailOf(file, 'light', never())).not.toBeNull();
  });
});

describe('a photo', () => {
  it('is read once, kept, and made as small as it is asked for', async () => {
    const shown = vi.fn();
    expect(await loadPicture(entry('a.jpg'), 120, shown, never())).toBe(true);
    expect(shown).toHaveBeenCalledWith(expect.objectContaining({ width: 160, height: 120 }));
    expect(app.keep).toHaveBeenCalledWith(expect.any(String), expect.objectContaining({ height: 360 }), { isPhoto: true });
    expect(fetched).toHaveLength(1);
    expect(fetched[0]).toContain('-here');
  });

  it('comes from the disk in the size that is high enough', async () => {
    const [file, shown] = [entry('a.jpg'), vi.fn()];
    app.recall.mockImplementation(async (key: string) => (key === pictureKey(file, 960) ? { blob: { width: 1280, height: 960 } } : null));
    await loadPicture(file, 480, shown, never());
    expect(shown).toHaveBeenCalledWith(expect.objectContaining({ width: 640, height: 480 }));
    expect(fetched).toEqual([]);
  });
});

describe('a file that is only in the cloud', () => {
  const wait = () => act(async () => void (await new Promise((done) => setTimeout(done, 260))));

  it('is not downloaded for its picture, but shows one that was kept', async () => {
    expect(await thumbnailOf(entry('a.stp', { isOnline: true }), 'light', never())).toBeNull();
    await expect(loadPicture(entry('a.jpg', { isOnline: true }), 120, vi.fn(), never())).rejects.toThrow('cloud');
    app.recall.mockResolvedValue({ blob: { width: 360, height: 270 } });
    expect(await thumbnailOf(entry('a.stp', { isOnline: true }), 'light', never())).not.toBeNull();
    expect(app.model).not.toHaveBeenCalled();
    expect(fetched).toEqual([]);
  });

  it('gets its picture once it is on this computer', async () => {
    const file = entry('a.stp');
    app.model.mockResolvedValue({ picture: { image: bitmap(400, 300), content } });
    expect(await thumbnailOf({ ...file, isOnline: true }, 'light', never())).toBeNull();
    expect(await thumbnailOf(file, 'light', never())).not.toBeNull();
  });

  it('shows its sign in a list, also when it is small', async () => {
    const { container } = render(<Tile entry={entry('a.png', { size: 2000, isOnline: true })} theme="light" />);
    await wait();
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('.badge')).not.toBeNull();
  });

  it('is not opened beside the list', async () => {
    const nothing = () => undefined;
    const details = (one: Entry) => <Details entry={one} theme="light" revealLabel="Show" onOpen={nothing} onReveal={nothing} onCopyPath={nothing} onCopy={nothing} />;
    const { rerender } = render(details(entry('a.pdf', { isOnline: true })));
    await wait();
    expect(screen.queryByText('the viewer')).toBeNull();
    expect(screen.getByText(/It is not on this computer: .* download it/)).toBeTruthy();
    expect(app.properties).not.toHaveBeenCalled();
    rerender(details(entry('b.pdf')));
    await wait();
    expect(screen.getByText('the viewer')).toBeTruthy();
    expect(app.properties).toHaveBeenCalled();
  });
});
