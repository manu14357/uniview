// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook, within } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { UsageNode } from '../../desktop/src/usage/api';
import { DiskUse } from '../../desktop/src/usage/DiskUse';
import { squarify, tilesOf, type Box } from '../../desktop/src/usage/tiles';
import { formatShare, isComplete, replaced, trailOf } from '../../desktop/src/usage/tree';
import { useDiskUse } from '../../desktop/src/usage/useDiskUse';

const app = vi.hoisted(() => ({ diskUsage: vi.fn(), stopUsage: vi.fn(async () => undefined) }));
vi.mock('../../desktop/src/usage/api', () => ({ usageApi: app }));
const heard = vi.hoisted(() => new Map<string, (payload: unknown) => void>());
vi.mock('../../desktop/src/state/useHeard', () => ({ useHeard: (name: string, tell: (payload: unknown) => void) => void heard.set(name, tell) }));
const fileEntry = vi.hoisted(() => vi.fn());
vi.mock('../../desktop/src/api', () => ({ api: { fileEntry }, urlOf: () => '' }));
vi.mock('../../desktop/src/Tile', () => ({ Badge: () => null }));

const file = (path: string, size: number): UsageNode => ({ name: path.split('\\').pop()!, path, size, files: 1, folders: 0, unread: 0, modified: 1, isFolder: false, children: [] });
const folder = (path: string, ...children: UsageNode[]): UsageNode => {
  const sum = (key: 'size' | 'files' | 'folders' | 'unread') => children.reduce((all, child) => all + child[key], 0);
  return { name: path.split('\\').filter(Boolean).pop()!, path, size: sum('size'), files: sum('files'), folders: sum('folders') + children.filter(({ isFolder }) => isFolder).length, unread: 0, modified: 1, isFolder: true, children };
};

const area = ({ width, height }: Box) => width * height;
const meet = (a: Box, b: Box) => Math.min(a.left + a.width, b.left + b.width) - Math.max(a.left, b.left) > 1e-6 && Math.min(a.top + a.height, b.top + b.height) - Math.max(a.top, b.top) > 1e-6;

describe('boxes that share the room', () => {
  const room: Box = { left: 10, top: 20, width: 600, height: 400 };
  it('are as large as what they stand for, and fill it without meeting', () => {
    const sizes = [6, 6, 4, 3, 2, 2, 1];
    const boxes = squarify(sizes, room);
    sizes.forEach((size, i) => expect(area(boxes[i])).toBeCloseTo((size / 24) * 600 * 400, 4));
    boxes.forEach((a, i) => boxes.slice(i + 1).forEach((b) => expect(meet(a, b)).toBe(false)));
    boxes.forEach(({ left, top, width, height }) => expect(left >= 10 - 1e-6 && top >= 20 - 1e-6 && left + width <= 610 + 1e-6 && top + height <= 420 + 1e-6).toBe(true));
    // As squares, or nearly.
    boxes.forEach(({ width, height }) => expect(Math.max(width / height, height / width)).toBeLessThan(3));
    expect(boxes[0]).toMatchObject({ left: 10, top: 20 });
  });
  it('are in the order of the sizes, in whatever order these come', () => {
    const boxes = squarify([1, 0, 9], room);
    expect(boxes.map((box) => Math.round(area(box)))).toEqual([24_000, 0, 216_000]);
  });
  it('need something to share', () => {
    expect(squarify([], room)).toEqual([]);
    expect(squarify([0, 0], room).every((box) => area(box) === 0)).toBe(true);
    expect(squarify([1, 2], { ...room, height: 0 }).every((box) => area(box) === 0)).toBe(true);
    expect(squarify([5], room)).toEqual([room]);
  });
  it('stay good with very many and very different sizes', () => {
    const sizes = Array.from({ length: 2000 }, (_, i) => 1e12 / (i + 1) ** 3);
    const boxes = squarify(sizes, room);
    expect(boxes.every((box) => Object.values(box).every(Number.isFinite) && box.width >= 0 && box.height >= 0)).toBe(true);
    expect(boxes.reduce((sum, box) => sum + area(box), 0)).toBeCloseTo(240_000, 0);
  });
});

describe('the picture of a folder', () => {
  it('has what is inside of a folder below its name', () => {
    const tiles = tilesOf(folder('C:\\', folder('C:\\a', file('C:\\a\\1', 50), file('C:\\a\\2', 30)), file('C:\\b', 20)), 500, 400);
    expect(tiles.map(({ node, level, isOpen }) => [node.path, level, isOpen])).toEqual([['C:\\a', 1, true], ['C:\\b', 1, false], ['C:\\a\\1', 2, false], ['C:\\a\\2', 2, false]]);
    const [outer, , inner] = tiles;
    expect(inner.box.top - outer.box.top).toBe(20);
    expect(inner.box.left).toBeGreaterThan(outer.box.left);
  });
  it('has no more boxes than can be drawn', () => {
    const many = Array.from({ length: 30 }, (_, i) => folder(`C:\\${i}`, ...Array.from({ length: 150 }, (_, k) => file(`C:\\${i}\\${k}`, 100))));
    const tiles = tilesOf(folder('C:\\', ...many), 3000, 2000);
    expect(tiles).toHaveLength(1500);
    expect(tiles.filter(({ isOpen }) => isOpen).length).toBe(10);
    expect(tilesOf(folder('C:\\', ...many), 0, 0)).toEqual([]);
  });
});

describe('the tree', () => {
  const tree = folder('C:\\', folder('C:\\a', folder('C:\\a\\b', file('C:\\a\\b\\1', 50)), file('C:\\a\\2', 30)), file('C:\\ab', 20));
  it('knows the way to a folder', () => {
    expect(trailOf(tree, 'c:\\A\\b')?.map(({ path }) => path)).toEqual(['C:\\', 'C:\\a', 'C:\\a\\b']);
    expect(trailOf(tree, 'C:\\')).toEqual([tree]);
    expect([trailOf(tree, 'C:\\a\\x'), trailOf(tree, 'C:\\ab'), trailOf(tree.children[0], 'C:\\')]).toEqual([null, null, null]);
  });
  it('has the right sums after something went', () => {
    const less = replaced(tree, 'C:\\a\\b', null);
    expect([less.size, less.files, less.folders]).toEqual([50, 2, 1]);
    expect([less.children[0].size, less.children[0].folders]).toEqual([30, 0]);
    expect(replaced(tree, 'C:\\a\\b\\1', null).folders).toBe(2);
    expect(replaced(tree, 'C:\\x', null)).toBe(tree);
  });
  it('has the right sums and order after something was counted again', () => {
    const more = replaced(tree, 'C:\\ab', file('C:\\ab', 500));
    expect([more.size, more.files, more.children[0].path]).toEqual([580, 3, 'C:\\ab']);
    const again = replaced(tree, 'C:\\a\\b', folder('C:\\a\\b', folder('C:\\a\\b\\c', file('C:\\a\\b\\c\\1', 10))));
    expect([again.size, again.folders]).toEqual([60, 3]);
  });
  it('tells when a level is missing', () => {
    expect(isComplete(tree)).toBe(true);
    expect(isComplete({ ...tree, children: [{ ...tree.children[0], children: [] }] })).toBe(false);
    expect(isComplete(folder('C:\\', folder('C:\\empty')))).toBe(true);
  });
  it('says shares in words', () => {
    expect([0, 0.0004, 0.034, 0.5, 1].map(formatShare)).toEqual(['0 %', 'under 0.1 %', '3.4 %', '50 %', '100 %']);
  });
});

describe('going through folders', () => {
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });
  const settle = () => act(async () => undefined);
  it('counts again only for what is deeper, or above', async () => {
    const closed = { ...folder('C:\\w\\a\\b', file('C:\\w\\a\\b\\1', 5)), children: [] };
    const answers: Record<string, UsageNode> = {
      'C:\\w': folder('C:\\w', folder('C:\\w\\a', closed), file('C:\\w\\2', 3)),
      'C:\\w\\a': folder('C:\\w\\a', folder('C:\\w\\a\\b', file('C:\\w\\a\\b\\1', 7))),
      'C:\\': folder('C:\\', folder('C:\\w', file('C:\\w\\2', 3))),
    };
    app.diskUsage.mockImplementation(async (_: number, path: string) => answers[path]);
    const { result } = renderHook(() => useDiskUse('C:\\w'));
    expect([result.current.folder, result.current.isCounting]).toEqual([null, true]);
    await settle();
    expect([result.current.folder?.size, app.diskUsage.mock.calls.length]).toEqual([8, 1]);
    act(() => result.current.go('C:\\w\\a'));
    // What is known is there at once.
    expect([result.current.folder?.size, result.current.isCounting]).toEqual([5, true]);
    await settle();
    expect([result.current.folder?.size, result.current.root?.size, result.current.isCounting]).toEqual([7, 10, false]);
    act(() => result.current.go('C:\\w\\a\\b'));
    act(() => result.current.go('C:\\w'));
    await settle();
    expect(app.diskUsage).toHaveBeenCalledTimes(2);
    act(() => result.current.go('C:\\'));
    await settle();
    expect([result.current.folder?.path, app.diskUsage.mock.calls.length]).toEqual(['C:\\', 3]);
    expect(app.stopUsage).not.toHaveBeenCalled();
  });
  it('says what is wrong, and stops when it is left', async () => {
    app.diskUsage.mockRejectedValueOnce('You may not look into it.');
    const { result, unmount } = renderHook(() => useDiskUse('C:\\x'));
    await settle();
    expect([result.current.problem, result.current.isCounting]).toEqual(['You may not look into it.', false]);
    app.diskUsage.mockReturnValue(new Promise(() => undefined));
    act(() => result.current.again());
    expect([result.current.problem, result.current.isCounting]).toEqual(['', true]);
    unmount();
    expect(app.stopUsage).toHaveBeenCalledWith(app.diskUsage.mock.calls[1][0]);
  });
});

describe('the page', () => {
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });
  it('takes out what was deleted, and goes up and down with the keys', async () => {
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
    Element.prototype.scrollIntoView = () => undefined;
    app.diskUsage.mockResolvedValue(folder('C:\\w', folder('C:\\w\\a', file('C:\\w\\a\\1', 90)), file('C:\\w\\2', 10)));
    const does = { onGo: vi.fn(), onTrash: vi.fn(), onDuplicates: vi.fn(), onMenu: vi.fn(), onClose: vi.fn(), onProblem: vi.fn() };
    const view = render(createElement(DiskUse, { path: 'C:\\w', ...does }));
    await act(async () => undefined);
    const list = () => view.getByRole('listbox');
    const names = () => within(list()).getAllByRole('option').map((row) => row.textContent);
    expect(names()).toEqual(['a90 B90 %', '210 B10 %']);
    expect(document.activeElement).toBe(list());
    fireEvent.keyDown(list(), { key: 'End' });
    fireEvent.click(view.getByText('Show in the files'));
    expect(does.onGo).toHaveBeenCalledWith('C:\\w', 'C:\\w\\2');
    fireEvent.click(view.getByText(/^Move to the/));
    expect(does.onTrash).toHaveBeenCalledWith(['C:\\w\\2']);
    // Of a file, its folder is meant.
    fireEvent.click(view.getByText('Find duplicates'));
    expect(does.onDuplicates).toHaveBeenCalledWith('C:\\w');
    // The user said no to this one, and then yes.
    fileEntry.mockResolvedValueOnce({});
    await act(async () => heard.get('job')!({ kind: 'trash', state: 'cancelled' }));
    expect(names()).toHaveLength(2);
    fileEntry.mockRejectedValueOnce('gone');
    await act(async () => heard.get('job')!({ kind: 'trash', state: 'done' }));
    expect(names()).toEqual(['a90 B100 %']);
    fireEvent.keyDown(list(), { key: 'Home' });
    fireEvent.keyDown(list(), { key: 'Enter' });
    expect(names()).toEqual(['190 B100 %']);
    fireEvent.keyDown(list(), { key: 'Backspace' });
    expect(within(list()).getByRole('option').getAttribute('aria-selected')).toBe('true');
    fireEvent.keyDown(list(), { key: 'Escape' });
    expect(does.onClose).toHaveBeenCalledTimes(1);
  });
});
