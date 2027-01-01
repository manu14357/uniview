// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { aboutBasket, addTo, goodBasket, MOST_IN_BASKET, movedIn, takeFrom } from '../../desktop/src/basket/basket';
import { BasketPanel } from '../../desktop/src/basket/BasketPanel';
import { lookAt, rootOf } from '../../desktop/src/basket/looks';
import { useBasket } from '../../desktop/src/basket/useBasket';
import type { Entry } from '../../desktop/src/entry';

const app = vi.hoisted(() => ({
  safety: async () => ({ hasBin: true, isNetwork: false }),
  fileEntry: async (path: string) => (path.endsWith('gone') ? Promise.reject('It is not there any more.') : { name: path.split('\\').pop()!, path, isFolder: false, size: 1000, modified: 5 }),
}));
vi.mock('../../desktop/src/api', () => ({ api: app, urlOf: () => '' }));
vi.mock('../../desktop/src/drag', () => ({ dragOut: () => undefined }));
vi.mock('../../desktop/src/Tile', () => ({ Badge: () => null }));

const entry = (path: string, more: Partial<Entry> = {}): Entry => ({ name: path.split('\\').pop()!, path, isFolder: false, size: 1000, modified: 5, ...more });
const paths = (entries: readonly Entry[]) => entries.map(({ path }) => path);

describe('what is in the basket', () => {
  it('is there only once, in the order it came', () => {
    const first = addTo([], [entry('C:\\b\\1.stp'), entry('C:\\a\\2.stp')]);
    expect(paths(addTo(first, [entry('c:\\B\\1.STP'), entry('C:\\c'), entry('C:\\c')]))).toEqual(['C:\\b\\1.stp', 'C:\\a\\2.stp', 'C:\\c']);
    expect(addTo(first, [entry('C:\\b\\1.stp')])).toBe(first);
  });
  it('is no more than it can hold', () => {
    const many = Array.from({ length: MOST_IN_BASKET + 5 }, (_, i) => entry(`C:\\${i}`));
    expect(addTo([entry('D:\\x')], many)).toHaveLength(MOST_IN_BASKET);
  });
  it('can be taken out, whatever letters the path is written with', () => {
    const now = [entry('C:\\a'), entry('C:\\b')];
    expect(paths(takeFrom(now, ['c:\\A']))).toEqual(['C:\\b']);
    expect(takeFrom(now, ['C:\\x'])).toBe(now);
  });
  it('follows what is renamed and moved', () => {
    const now = [entry('C:\\a\\1.stp'), entry('C:\\ab\\2.stp')];
    const next = movedIn(now, 'C:\\a', 'D:\\new');
    expect(next.map(({ name, path }) => [name, path])).toEqual([['1.stp', 'D:\\new\\1.stp'], ['2.stp', 'C:\\ab\\2.stp']]);
    expect(movedIn(now, 'C:\\a\\1.stp', 'C:\\a\\one.stp')[0].name).toBe('one.stp');
    expect(movedIn(now, 'C:\\z', 'D:\\z')).toBe(now);
  });
  it('comes from the store only when it is good', () => {
    expect(goodBasket(null)).toEqual([]);
    expect(goodBasket({ length: 2 })).toEqual([]);
    expect(goodBasket([null, 3, { name: 'a' }, { ...entry('C:\\a'), size: 'x' }, { ...entry('C:\\b'), isHidden: true }])).toEqual([entry('C:\\b')]);
  });
  it('is told in words', () => {
    expect(aboutBasket([])).toBe('Empty');
    expect(aboutBasket([entry('C:\\a', { isFolder: true, size: 0 })])).toBe('1 folder');
    expect(aboutBasket([entry('C:\\a', { isFolder: true }), entry('C:\\b'), entry('C:\\c')])).toBe('1 folder, 2 files · 2.0 KB');
  });
});

describe('looking whether files are still there', () => {
  it('knows drives and shares', () => {
    expect(['C:\\a\\b', '\\\\Server\\Share\\a', '/Volumes/Stick/a', '/Users/me'].map(rootOf)).toEqual(['c:', '\\\\server\\share', '/volumes/stick', '/']);
  });
  it('marks what is gone, and asks a network drive only once in a while', async () => {
    const now = vi.spyOn(Date, 'now').mockReturnValue(1e6);
    const ask = {
      safety: vi.fn(async ([path]: string[]) => ({ hasBin: true, isNetwork: path.startsWith('\\\\') })),
      fileEntry: vi.fn(async (path: string) => (path.endsWith('gone') ? Promise.reject('It is not there any more.') : entry(path, { size: 7 }))),
    };
    const files = ['X:\\a', 'X:\\gone', '\\\\s\\t\\b'];
    const look = async () => {
      const told = new Map<string, string | number>();
      await lookAt(files, ask, (path, { entry: found, problem }) => told.set(path, found?.size ?? problem));
      return told;
    };
    const right = new Map<string, string | number>([['X:\\a', 7], ['X:\\gone', 'It is not there any more.'], ['\\\\s\\t\\b', 7]]);
    expect(await look()).toEqual(right);
    expect(ask.fileEntry).toHaveBeenCalledTimes(3);
    expect(await look()).toEqual(right);
    expect(ask.fileEntry).toHaveBeenCalledTimes(3);
    now.mockReturnValue(1e6 + 20_000);
    expect(await look()).toEqual(right);
    // The two on the disk of this computer.
    expect(ask.fileEntry).toHaveBeenCalledTimes(5);
    expect(ask.safety).toHaveBeenCalledTimes(2);
    now.mockRestore();
  });
  it('is not held up by a drive that is away, and ends when nobody waits', async () => {
    let isWanted = true;
    const ask = { safety: async () => ({ hasBin: true, isNetwork: false }), fileEntry: vi.fn((path: string) => (path.startsWith('Y:') ? new Promise<Entry>(() => undefined) : Promise.resolve(entry(path)))) };
    const told: string[] = [];
    void lookAt(['Y:\\1', 'Y:\\2', 'Y:\\3', 'Y:\\4', 'Z:\\1'], ask, (path) => told.push(path), () => isWanted);
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(told).toEqual(['Z:\\1']);
    expect(ask.fileEntry).toHaveBeenCalledTimes(4);
    isWanted = false;
    await lookAt(['Z:\\9'], ask, (path) => told.push(path), () => isWanted);
    expect(told).toEqual(['Z:\\1']);
  });
});

describe('the basket in the window', () => {
  beforeEach(() => localStorage.clear());
  afterEach(cleanup);
  it('is still there the next time', () => {
    const { result, unmount } = renderHook(useBasket);
    let added = 0;
    act(() => {
      added = result.current.add([entry('C:\\a', { isReadOnly: true }), entry('C:\\b')]) + result.current.add([entry('C:\\b'), entry('C:\\c')]);
    });
    expect([added, paths(result.current.entries)]).toEqual([3, ['C:\\a', 'C:\\b', 'C:\\c']]);
    act(() => result.current.take(['C:\\b']));
    unmount();
    expect(renderHook(useBasket).result.current.entries).toEqual([entry('C:\\a'), entry('C:\\c')]);
  });
  it('follows another window, without writing it once more', () => {
    const { result } = renderHook(useBasket);
    localStorage.setItem('basket', JSON.stringify([entry('C:\\other')]));
    const write = vi.spyOn(Storage.prototype, 'setItem');
    act(() => void window.dispatchEvent(new StorageEvent('storage', { key: 'basket' })));
    expect(paths(result.current.entries)).toEqual(['C:\\other']);
    expect(write).not.toHaveBeenCalled();
    act(() => void result.current.add([entry('C:\\mine')]));
    expect(paths(result.current.entries)).toEqual(['C:\\other', 'C:\\mine']);
    write.mockRestore();
  });
});

describe('the panel of the basket', () => {
  beforeEach(() => {
    localStorage.clear();
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  });
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });
  it('copies what is still there, and marks the rest', async () => {
    const does = { onCopyHere: vi.fn(), onMoveHere: vi.fn(), onPack: vi.fn(), onSend: vi.fn(), onTake: vi.fn(), onClear: vi.fn(), onShow: vi.fn(), onClose: vi.fn(), onProblem: vi.fn() };
    const entries = [entry('P:\\1.stp'), entry('P:\\gone')];
    const panel = (folder: string | null) => createElement(BasketPanel, { entries, folder, dropTarget: null, ...does });
    const view = render(panel(null));
    await act(async () => void (await new Promise((resolve) => setTimeout(resolve, 150))));
    expect(view.getByText('Not found')).toBeTruthy();
    expect(view.getByText('Copy here').closest('button')!.disabled).toBe(true);
    view.rerender(panel('Q:\\'));
    fireEvent.click(view.getByText('Copy here'));
    expect(does.onCopyHere).toHaveBeenCalledWith(['P:\\1.stp']);
    fireEvent.click(view.getByText('Take out 1 not found'));
    expect(does.onTake).toHaveBeenCalledWith(['P:\\gone']);
    fireEvent.keyDown(view.getByRole('listbox'), { key: 'ArrowDown' });
    fireEvent.keyDown(view.getByRole('listbox'), { key: 'Delete' });
    expect(does.onTake).toHaveBeenCalledTimes(2);
    fireEvent.click(view.getByLabelText('Show one line'));
    expect([view.queryByRole('listbox'), view.getByText('2 files · 2.0 KB')]).toEqual([null, expect.anything()]);
  });
});
