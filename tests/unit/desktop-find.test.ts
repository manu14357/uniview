// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import type { FindState, Found } from '../../desktop/src/find/api';
import { FindEverywhere } from '../../desktop/src/find/FindEverywhere';
import { useFind, useFindState } from '../../desktop/src/find/useFind';
import { isAsking, marked, sumOf } from '../../desktop/src/find/words';
import { parseSearch } from '../../desktop/src/state/filter';

/** What the page asks the app for, and what it hears from it. Its own packages are not installed for these tests. */
const index = vi.hoisted(() => ({ find: vi.fn(), state: vi.fn(), set: vi.fn(), again: vi.fn() }));
const app = vi.hoisted(() => ({ fileEntry: vi.fn() }));
const heard = vi.hoisted(() => new Map<string, (payload: unknown) => void>());
vi.mock('../../desktop/src/find/api', () => ({ findApi: index }));
vi.mock('../../desktop/src/api', () => ({ api: app }));
vi.mock('../../desktop/src/Tile', () => ({ Badge: () => null }));
vi.mock('../../desktop/src/state/useHeard', () => ({ useHeard: (name: string, tell: (payload: unknown) => void) => void heard.set(name, tell) }));

const STATE: FindState = { names: 1_204_553, folders: 90_000, isReady: true, isWalking: false, updated: 1, bytes: 1, isOn: true };
const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1000, modified: 1, ...more });
const answer = (entries: Entry[], more: Partial<Found> = {}): Found => ({ id: 1, entries, found: entries.length, isCut: false, isStopped: false, ms: 4.1, all: 1_204_553, isReady: true, isWalking: false, ...more });
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  for (const call of [...Object.values(index), ...Object.values(app)]) call.mockReset().mockResolvedValue(undefined);
  index.state.mockResolvedValue(STATE);
  heard.clear();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('the words around a search', () => {
  it('marks what was found', () => {
    const found = (name: string, words: string) => marked(name, words).map(({ text, isFound }) => (isFound ? `[${text}]` : text)).join('');
    expect(found('Old Plan, planned.dwg', 'plan OLD')).toBe('[Old] [Plan], [plan]ned.dwg');
    expect(found('aaa.txt', 'aa a')).toBe('[aaa].txt');
    expect(found('bolt.prt', 'b*t')).toBe('[b]ol[t].pr[t]');
    expect(found('bolt.prt', '')).toBe('bolt.prt');
    expect(found('İ plan', 'plan')).toBe('İ plan');
  });
  it('says how many there are', () => {
    expect(sumOf(answer([entry('a')], { found: 312 }), STATE)).toBe('312 of 1,204,553 names in 4.1 ms · the best 1 are shown');
    expect(sumOf(answer([entry('a')]), STATE)).toBe('1 of 1,204,553 names in 4.1 ms');
    expect(sumOf(answer([entry('a')], { isCut: true }), STATE)).toBe('More than 1 of 1,204,553 names in 4.1 ms');
    expect(sumOf(null, STATE)).toBe('1,204,553 names');
    expect(sumOf(null, { ...STATE, names: 12, isReady: false })).toBe('12 names so far · Still reading the names of your files');
    expect(sumOf(null, { ...STATE, isOn: false })).toBe('');
    expect(sumOf(null, null)).toBe('');
  });
  it('knows when there is nothing to look for', () => {
    expect(['', '  ', 'size:>'].map((text) => isAsking(parseSearch(text)))).toEqual([false, false, false]);
    expect(['a', 'ext:stp', 'size:>1mb', 'kind:folder'].map((text) => isAsking(parseSearch(text)))).toEqual([true, true, true, true]);
  });
});

describe('the hooks', () => {
  it('keep what was heard over what was asked for', async () => {
    let give: (state: FindState) => void = () => undefined;
    index.state.mockImplementation(() => new Promise<FindState>((resolve) => (give = resolve)));
    const { result } = renderHook(() => useFindState());
    expect(result.current).toBeNull();
    act(() => heard.get('find-state')!({ ...STATE, names: 5 }));
    await act(async () => give(STATE));
    expect(result.current?.names).toBe(5);
  });
  it('ask once after the last key, and keep the old answer until the new one', async () => {
    index.find.mockResolvedValue(answer([entry('pump.stp')]));
    const { result, rerender } = renderHook(({ text }) => useFind(text), { initialProps: { text: '' } });
    await wait(0);
    rerender({ text: 'pu' });
    await wait(10);
    rerender({ text: 'pum ext:stp' });
    expect(result.current.isSearching).toBe(true);
    await wait(30);
    expect(index.find).toHaveBeenCalledTimes(1);
    expect(index.find.mock.calls[0].slice(1)).toEqual([{ words: 'pum', extensions: ['stp'] }, 200]);
    expect([result.current.isSearching, result.current.found?.entries.length]).toEqual([false, 1]);
    index.find.mockRejectedValue('It did not work.');
    rerender({ text: 'pump' });
    expect(result.current.found?.entries).toHaveLength(1);
    await wait(30);
    expect([result.current.problem, result.current.found]).toEqual(['It did not work.', null]);
    rerender({ text: '' });
    expect([result.current.problem, result.current.isSearching]).toEqual(['', false]);
  });
  it('look again when files came', async () => {
    index.find.mockResolvedValue(answer([]));
    renderHook(() => useFind('pump'));
    await wait(40);
    const before = index.find.mock.calls.length;
    act(() => heard.get('find-state')!({ ...STATE, names: 1_204_554 }));
    await wait(40);
    expect(index.find).toHaveBeenCalledTimes(before + 1);
  });
});

describe('the field', () => {
  const calls = { onOpen: vi.fn(), onShow: vi.fn(), onMenu: vi.fn(), onClose: vi.fn(), onProblem: vi.fn() };
  const open = async (found: Found | null, text = 'p') => {
    for (const call of Object.values(calls)) call.mockReset();
    index.find.mockResolvedValue(found);
    // jsdom has no dialogs and no sizes.
    HTMLDialogElement.prototype.showModal = function () {
      this.open = true;
    };
    HTMLDialogElement.prototype.close = function () {
      this.open = false;
    };
    vi.stubGlobal('ResizeObserver', class {
      observe() {}
      disconnect() {}
    });
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(480);
    render(createElement(FindEverywhere, calls));
    await wait(0);
    const field = screen.getByRole('combobox');
    fireEvent.change(field, { target: { value: text } });
    return field;
  };
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
  const chosen = () => screen.getAllByRole('option').find((row) => row.getAttribute('aria-selected') === 'true')?.getAttribute('title');

  it('goes through the files with the keys and opens one', async () => {
    const files = [entry('p1.stp'), entry('p2.stp'), entry('p3.stp')];
    const field = await open(answer(files));
    await wait(40);
    expect(chosen()).toBe('C:\\work\\p1.stp');
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect([chosen(), field.getAttribute('aria-activedescendant')]).toEqual(['C:\\work\\p2.stp', 'find-1']);
    fireEvent.keyDown(field, { key: 'ArrowUp' });
    fireEvent.keyDown(field, { key: 'ArrowUp' });
    expect(chosen()).toBe('C:\\work\\p3.stp');
    fireEvent.keyDown(field, { key: 'Enter', altKey: true });
    expect(calls.onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });
    expect(calls.onShow).toHaveBeenCalledWith(files[2]);
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(calls.onOpen).toHaveBeenCalledWith(files[2]);
    expect(calls.onClose).toHaveBeenCalledTimes(2);
  });
  it('waits with Enter for what was typed', async () => {
    const file = entry('pump.stp');
    const field = await open(answer([file]), 'pump');
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(calls.onOpen).not.toHaveBeenCalled();
    await wait(50);
    // It opens right after the answer is drawn.
    await wait(0);
    expect(calls.onOpen).toHaveBeenCalledWith(file);
    expect(calls.onOpen).toHaveBeenCalledTimes(1);
  });
  it('draws only what is on the screen', async () => {
    await open(answer(Array.from({ length: 200 }, (_, i) => entry(`p${i}.stp`))));
    await wait(40);
    expect(screen.getAllByRole('option').length).toBeLessThan(20);
    expect(screen.getByRole('status').textContent).toBe('200 of 1,204,553 names in 4.1 ms');
  });
  it('asks again for a file that was not looked at', async () => {
    const read = entry('p.stp', { size: 2_000_000, modified: 5 });
    app.fileEntry.mockResolvedValue(read);
    const field = await open(answer([entry('p.stp', { size: 0, modified: 0 })]));
    await wait(40);
    expect(screen.getByRole('option').textContent).toContain('2.0 MB');
    fireEvent.keyDown(field, { key: 'Enter' });
    await wait(0);
    expect(calls.onOpen).toHaveBeenCalledWith(read);
  });
  it('has a menu for each file', async () => {
    const file = entry('p.stp');
    await open(answer([file]));
    await wait(40);
    fireEvent.contextMenu(screen.getByRole('option'), { clientX: 30, clientY: 40 });
    expect(calls.onMenu).toHaveBeenCalledWith({ x: 30, y: 40 }, file);
  });
  it('can be turned on where it is off', async () => {
    index.state.mockResolvedValue({ ...STATE, isOn: false });
    await open(answer([]));
    await wait(40);
    expect(index.find).not.toHaveBeenCalled();
    index.set.mockResolvedValue(STATE);
    fireEvent.click(screen.getByText('Turn it on'));
    expect(index.set).toHaveBeenCalledWith(true);
  });
  it('says so while the names are still read', async () => {
    await open(answer([], { isReady: false }));
    await wait(40);
    expect(screen.getByText(/so far\. The names of your files are still being read/)).toBeTruthy();
  });
});
