// @vitest-environment jsdom
import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { DEFAULTS } from '../../desktop/src/state/settings';
import { useFolder } from '../../desktop/src/state/useFolder';
import { useHistory } from '../../desktop/src/state/useHistory';
import { useJobs } from '../../desktop/src/state/useJobs';
import { useSearch } from '../../desktop/src/state/useSearch';
import { useSizes } from '../../desktop/src/state/useSizes';
import type { FolderSize, Job, Listing, SearchQuery } from '../../desktop/src/types';

/** What the hooks ask the app for, and what they hear from it. Its own packages are not installed for these tests. */
const app = vi.hoisted(() => ({
  listFolder: vi.fn(),
  watch: vi.fn(),
  searchFolder: vi.fn(),
  moreFound: vi.fn(),
  stopSearch: vi.fn(),
  measureFolders: vi.fn(),
  stopMeasuring: vi.fn(),
  history: vi.fn(),
  startJob: vi.fn(),
  controlJob: vi.fn(),
  answerJob: vi.fn(),
}));
const heard = vi.hoisted(() => new Map<string, Set<(payload: unknown) => void>>());
vi.mock('../../desktop/src/api', () => ({ api: app }));
vi.mock('../../desktop/src/state/useHeard', async () => {
  const { useEffect, useRef } = await import('react');
  return {
    useHeard: (name: string, tell: (payload: unknown) => void) => {
      const latest = useRef(tell);
      useEffect(() => {
        latest.current = tell;
      });
      useEffect(() => {
        const listener = (payload: unknown) => latest.current(payload);
        if (!heard.has(name)) heard.set(name, new Set());
        heard.get(name)!.add(listener);
        return () => void heard.get(name)!.delete(listener);
      }, [name]);
    },
  };
});
const tell = (name: string, payload: unknown) => act(async () => heard.get(name)?.forEach((listener) => listener(payload)));
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

const entry = (path: string, size = 1): Entry => ({ name: path.split('/').pop()!, path, isFolder: false, size, modified: 1 });
const listing = (path: string, ...names: string[]): Listing => ({ path, parent: null, entries: names.map((name) => entry(`${path}/${name}`)), isCut: false, isArchive: false, readMs: 1, totalMs: 1 });
/** Answers that come when the test wants it. */
function later<T>() {
  const waiting: { give: (value: T) => void; fail: (cause: unknown) => void }[] = [];
  return { waiting, ask: () => new Promise<T>((give, fail) => waiting.push({ give, fail })) };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance', 'Date'] });
  for (const call of Object.values(app)) call.mockReset().mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('a folder', () => {
  // Folders stay in memory from one test to the next, so each test has its own.
  const show = (path: string, turn = 0) =>
    renderHook(({ path, turn }) => useFolder('left', path, DEFAULTS, turn), { initialProps: { path, turn } });

  it('is there at once the second time, and is read again beside', async () => {
    app.listFolder.mockImplementation((path: string) => Promise.resolve(listing(path, 'a', 'b')));
    const { result, rerender } = show('/one');
    expect(result.current.listing).toBeNull();
    await wait(0);
    const first = result.current.listing!;
    expect(first.entries).toHaveLength(2);
    rerender({ path: '/two', turn: 0 });
    expect(result.current.listing).toBeNull();
    await wait(0);
    expect(result.current.listing?.path).toBe('/two');
    app.listFolder.mockImplementation((path: string) => Promise.resolve(listing(path, 'a', 'b', 'c')));
    rerender({ path: '/one', turn: 0 });
    expect(result.current.listing).toBe(first);
    await wait(0);
    expect(result.current.listing!.entries).toHaveLength(3);
    expect(result.current.listing!.entries[0]).toBe(first.entries[0]);
  });

  it('takes no answer that comes too late', async () => {
    const { waiting, ask } = later<Listing>();
    app.listFolder.mockImplementation(ask);
    const { result, rerender } = show('/slow');
    await wait(250);
    expect(result.current.isLoading).toBe(true);
    rerender({ path: '/quick', turn: 0 });
    expect(result.current.isLoading).toBe(false);
    await act(async () => waiting[1].give(listing('/quick', 'a')));
    await act(async () => waiting[0].give(listing('/slow', 'b')));
    expect(result.current.listing?.path).toBe('/quick');
  });

  it('says what is wrong, and forgets what it had', async () => {
    app.listFolder.mockResolvedValue(listing('/gone', 'a'));
    const { result, rerender } = show('/gone');
    await wait(0);
    app.listFolder.mockRejectedValue('It is not there any more.');
    rerender({ path: '/gone', turn: 1 });
    await wait(0);
    expect(result.current).toEqual({ listing: null, problem: 'It is not there any more.', isLoading: false });
  });

  it('is read again for changes of its own pane, but not for each of many', async () => {
    app.listFolder.mockImplementation((path: string) => Promise.resolve(listing(path, 'a')));
    show('/busy');
    await wait(0);
    await tell('changed', { pane: 'right' });
    await wait(1000);
    expect(app.listFolder).toHaveBeenCalledTimes(1);
    for (let i = 0; i < 20; i++) await tell('changed', { pane: 'left' });
    await wait(1000);
    expect(app.listFolder).toHaveBeenCalledTimes(2);
  });

  it('is read once more when it changes while it is read', async () => {
    const { waiting, ask } = later<Listing>();
    app.listFolder.mockImplementation(ask);
    show('/changing');
    await tell('changed', { pane: 'left' });
    await wait(1000);
    expect(waiting).toHaveLength(1);
    await act(async () => waiting[0].give(listing('/changing', 'a')));
    await wait(5000);
    expect(waiting).toHaveLength(2);
  });

  it('is read again when the window was away for some time', async () => {
    app.listFolder.mockImplementation((path: string) => Promise.resolve(listing(path, 'a')));
    show('/away');
    await wait(5000);
    act(() => void window.dispatchEvent(new Event('focus')));
    expect(app.listFolder).toHaveBeenCalledTimes(1);
    await wait(6000);
    act(() => void window.dispatchEvent(new Event('focus')));
    expect(app.listFolder).toHaveBeenCalledTimes(2);
    await wait(0);
  });

  it('is watched as long as it is shown', async () => {
    app.listFolder.mockImplementation((path: string) => Promise.resolve(listing(path)));
    const { rerender, unmount } = show('/w1');
    await wait(0);
    rerender({ path: '/w2', turn: 0 });
    await wait(0);
    unmount();
    await wait(0);
    expect(app.watch.mock.calls).toEqual([['left', '/w1'], ['left', '/w2'], ['left', null]]);
  });
});

describe('a search', () => {
  const words = (text: string): SearchQuery => ({ words: text, extensions: [] });
  const search = (query: SearchQuery | null) => renderHook(({ query }) => useSearch('/work', query, DEFAULTS), { initialProps: { query } });

  it('waits for the last key, and for two letters', async () => {
    app.searchFolder.mockResolvedValue(listing('/work', 'bolt'));
    const { result, rerender } = search(words('b'));
    await wait(500);
    expect(result.current).toEqual({ found: null, isSearching: false, problem: '' });
    rerender({ query: words('bo') });
    expect(result.current.isSearching).toBe(true);
    await wait(100);
    rerender({ query: words('bol') });
    // The same question in another object.
    rerender({ query: words('bol') });
    await wait(150);
    expect(app.searchFolder).not.toHaveBeenCalled();
    await wait(100);
    expect(app.searchFolder.mock.calls.map(([, path, query]) => [path, query])).toEqual([['/work', words('bol')]]);
    expect(result.current).toMatchObject({ found: { path: '/work' }, isSearching: false });
  });
  it('needs no letters with another condition', async () => {
    app.searchFolder.mockResolvedValue(listing('/work', 'bolt'));
    search({ words: '', extensions: ['stp'] });
    await wait(200);
    expect(app.searchFolder).toHaveBeenCalledTimes(1);
  });
  it('ends the one before, and keeps what that one found until there is more', async () => {
    const { waiting, ask } = later<Listing>();
    app.searchFolder.mockImplementation(ask);
    const { result, rerender } = search(words('bo'));
    await wait(200);
    await act(async () => waiting[0].give(listing('/work', 'bolt', 'box')));
    rerender({ query: words('bol') });
    expect(app.stopSearch).not.toHaveBeenCalled();
    await wait(200);
    expect(result.current).toMatchObject({ found: { entries: [{ name: 'bolt' }, { name: 'box' }] }, isSearching: true });
    rerender({ query: null });
    expect(app.stopSearch.mock.calls).toEqual([[app.searchFolder.mock.calls[1][0]]]);
    await act(async () => waiting[1].give(listing('/work', 'bolt')));
    expect(result.current.found).toBeNull();
  });
  it('puts right what was found at once, in the same time', async () => {
    app.searchFolder.mockResolvedValue({ ...listing('/work', 'bolt'), totalMs: 2 });
    const { result } = search(words('bo'));
    await wait(200);
    const [id] = app.searchFolder.mock.calls[0];
    const first = result.current.found!;
    app.moreFound.mockResolvedValue({ ...listing('/work', 'bolt', 'box'), totalMs: 90 });
    await tell('search-more', { id: id + 1 });
    expect(app.moreFound).not.toHaveBeenCalled();
    await tell('search-more', { id });
    expect(result.current).toMatchObject({ found: { entries: [{ name: 'bolt' }, { name: 'box' }], totalMs: 2 }, isSearching: false });
    expect(result.current.found!.entries[0]).toBe(first.entries[0]);
  });
  it('goes on while there is more to come, and ends that when it is left', async () => {
    app.searchFolder.mockResolvedValue({ ...listing('/work', 'bolt'), isPartial: true });
    const { result, rerender } = search(words('bo'));
    await wait(200);
    expect(result.current).toMatchObject({ found: { entries: [{ name: 'bolt' }] }, isSearching: true });
    rerender({ query: words('bol') });
    expect(app.stopSearch).toHaveBeenCalledTimes(1);
    // A folder that answers at once is asked sooner.
    await wait(60);
    expect(app.searchFolder).toHaveBeenCalledTimes(2);
    app.moreFound.mockResolvedValue({ ...listing('/work', 'bolt', 'bolt 2'), totalMs: 90 });
    await tell('search-more', { id: app.searchFolder.mock.calls[1][0] });
    expect(result.current).toMatchObject({ found: { entries: [{}, {}], totalMs: 90 }, isSearching: false });
  });
  it('takes the second answer also when it comes first', async () => {
    const { waiting, ask } = later<Listing>();
    app.searchFolder.mockImplementation(ask);
    app.moreFound.mockResolvedValue(listing('/work', 'bolt', 'box'));
    const { result } = search(words('bo'));
    await wait(200);
    await tell('search-more', { id: app.searchFolder.mock.calls[0][0] });
    await act(async () => waiting[0].give({ ...listing('/work', 'bolt'), isPartial: true }));
    expect(result.current).toMatchObject({ found: { entries: [{}, {}] }, isSearching: false });
  });
  it('says what is wrong', async () => {
    app.searchFolder.mockRejectedValue('The drive is away.');
    const { result } = search(words('bolt'));
    await wait(200);
    expect(result.current).toEqual({ found: null, isSearching: false, problem: 'The drive is away.' });
  });
});

describe('what is in folders', () => {
  const size = (path: string, bytes: number, isDone: boolean): FolderSize => ({ path, size: bytes, files: 1, folders: 0, isDone });
  it('counts up, and then is whole', async () => {
    const { waiting, ask } = later<FolderSize[]>();
    app.measureFolders.mockImplementation(ask);
    const { result } = renderHook(() => useSizes());
    act(() => result.current.measure(['/a', '/b']));
    act(() => result.current.measure(['/a']));
    expect(app.measureFolders).toHaveBeenCalledTimes(1);
    await tell('folder-size', size('/a', 5, false));
    await tell('folder-size', size('/other', 5, false));
    await wait(100);
    expect([...result.current.sizes.values()]).toEqual([size('/a', 5, false)]);
    await act(async () => waiting[0].give([size('/a', 9, true), size('/b', 2, true)]));
    expect([...result.current.sizes.values()]).toEqual([size('/a', 9, true), size('/b', 2, true)]);
  });
  it('is forgotten when it is stopped half way', async () => {
    app.measureFolders.mockImplementation(() => new Promise(() => undefined));
    const { result } = renderHook(() => useSizes());
    act(() => result.current.measure(['/a']));
    await tell('folder-size', size('/a', 5, false));
    await wait(100);
    act(() => result.current.stop());
    expect(result.current.sizes.size).toBe(0);
    expect(app.stopMeasuring.mock.calls).toEqual([[app.measureFolders.mock.calls[0][0]]]);
  });
});

describe('jobs', () => {
  const job = (id: number, state: Job['state'], more: Partial<Job> = {}): Job => ({ id, kind: 'copy', state, place: '/work', current: '', files: 0, allFiles: 1, bytes: 0, allBytes: 1, speed: 0, ms: 0, question: null, problems: [], made: [], skipped: 0, ...more });
  it('are kept in order, and go by themselves when all went well', async () => {
    const onDone = vi.fn();
    const { result } = renderHook(() => useJobs(onDone));
    const ids = () => result.current.jobs.map(({ id, state }) => `${id} ${state}`);
    await tell('job', job(2, 'running'));
    await tell('job', job(1, 'running'));
    await tell('job', job(2, 'done'));
    await tell('job', job(2, 'done'));
    expect(ids()).toEqual(['1 running', '2 done']);
    expect(onDone).toHaveBeenCalledTimes(1);
    await tell('job', job(1, 'done', { problems: [{ path: '/a', reason: 'It is open.' }] }));
    await wait(4000);
    expect(ids()).toEqual(['1 done']);
    act(() => result.current.forget(1));
    expect(ids()).toEqual([]);
    expect(onDone.mock.calls.map(([{ id }]) => id)).toEqual([2, 1]);
  });
});

it('knows what can be undone, and the newest of it', async () => {
  const { waiting, ask } = later<unknown>();
  app.history.mockImplementation(ask);
  const { result } = renderHook(() => useHistory());
  expect(result.current).toEqual({ undo: null, redo: null });
  await tell('history', { undo: 'Rename “a.stp”', redo: null });
  await act(async () => waiting[0].give({ undo: null, redo: null }));
  expect(result.current.undo).toBe('Rename “a.stp”');
});
