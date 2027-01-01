// @vitest-environment jsdom
import { act, cleanup, render, renderHook } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { parseSearch, tagged } from '../../desktop/src/state/filter';
import { TagMenuActions } from '../../desktop/src/tags/tagActions';
import { TagDots } from '../../desktop/src/tags/TagDots';
import { goodTags, idsOf, movedPath, packedTags, pathsWith, TAGS, tagsIn, withMoved, withName, withTag } from '../../desktop/src/tags/tags';
import { TagsContext, useTags } from '../../desktop/src/tags/useTags';

const EMPTY = goodTags(null);
const entry = (path: string): Entry => ({ name: path.split('\\').pop()!, path, isFolder: false, size: 1, modified: 1 });

describe('tags of files', () => {
  it('are found whatever letters the path is written with', () => {
    const store = withTag(withTag(EMPTY, ['C:\\A\\1.stp', 'C:\\b'], 'blue', true), ['c:\\a\\1.STP'], 'red', true);
    expect(idsOf(store, 'C:\\a\\1.stp')).toEqual(['red', 'blue']);
    expect(idsOf(store, 'C:\\other')).toEqual([]);
    expect(pathsWith(store, 'blue')).toEqual(['c:\\a\\1.STP', 'C:\\b']);
    const less = withTag(store, ['C:\\b'], 'blue', false);
    expect([less.marks.size, store.marks.size]).toEqual([1, 2]);
  });
  it('stay the same object when nothing changes', () => {
    const store = withTag(EMPTY, ['C:\\a'], 'red', true);
    expect(withTag(store, ['C:\\a'], 'red', true)).toBe(store);
    expect(withTag(store, ['C:\\a'], 'pink', true)).toBe(store);
    expect(withMoved(store, 'C:\\x', 'C:\\y')).toBe(store);
  });
  it('go along with a file, and with all in a folder', () => {
    expect(movedPath('C:\\a\\b.stp', 'c:\\A', 'D:\\n')).toBe('D:\\n\\b.stp');
    expect(movedPath('C:\\ab', 'C:\\a', 'D:\\n')).toBeNull();
    expect(movedPath('/a/b', '/a/', '/c/')).toBe('/c/b');
    expect(movedPath('C:\\a', 'C:\\', 'D:\\')).toBe('D:\\a');
    let store = withTag(EMPTY, ['C:\\old\\1.stp', 'C:\\old', 'C:\\older'], 'red', true);
    store = withTag(store, ['C:\\new\\1.stp'], 'green', true);
    store = withMoved(store, 'C:\\old', 'C:\\new');
    expect([...store.marks.values()].map(({ path, ids }) => [path, ...ids]).sort()).toEqual([
      ['C:\\new', 'red'],
      ['C:\\new\\1.stp', 'red'],
      ['C:\\older', 'red'],
    ]);
    // Only other letters are a new name, too.
    expect(pathsWith(withMoved(store, 'C:\\older', 'C:\\Older'), 'red')).toContain('C:\\Older');
  });
  it('have names of the user', () => {
    const store = withName(EMPTY, 'red', '  To   "do" ');
    expect(tagsIn(store)[0].name).toBe('To do');
    expect(tagsIn(withName(store, 'red', ' '))).toEqual(TAGS);
  });
  it('come back from the store, and only when they are good', () => {
    const store = withName(withTag(EMPTY, ['C:\\a', 'C:\\b'], 'grey', true), 'grey', 'Old');
    expect(goodTags(JSON.parse(JSON.stringify(packedTags(store))))).toEqual(store);
    expect(goodTags({ names: { red: 4, pink: 'x' }, paths: [['C:\\a', 'pink'], ['C:\\b'], 'x', ['', 'red'], ['C:\\c', 'red pink']] })).toEqual(withTag(EMPTY, ['C:\\c'], 'red', true));
    expect(goodTags('x').marks.size).toBe(0);
  });
  it('are quick for a very full folder', () => {
    const store = withTag(EMPTY, Array.from({ length: 5000 }, (_, i) => `C:\\full\\${i * 20}.stp`), 'red', true);
    const entries = Array.from({ length: 100_000 }, (_, i) => entry(`C:\\full\\${i}.stp`));
    const started = performance.now();
    expect(tagged(entries, ['red'], (path) => idsOf(store, path), TAGS)).toHaveLength(5000);
    expect(performance.now() - started).toBeLessThan(1000);
  });
});

describe('searching for tags', () => {
  it('knows them from words', () => {
    expect(parseSearch('tag:Red bolt')).toEqual({ words: 'bolt', extensions: [], tags: ['red'] });
    expect(parseSearch('tag:"To do" tag:blue ext:stp')).toEqual({ words: '', extensions: ['stp'], tags: ['to do', 'blue'] });
    expect(parseSearch('bolt tag: tag:"')).toEqual({ words: 'bolt', extensions: [] });
    expect(parseSearch('tag:"to d').tags).toEqual(['to d']);
  });
  it('takes names before colours, and a beginning while it is typed', () => {
    const known = [{ id: 'red', name: 'Urgent' }, { id: 'blue', name: 'Red' }, { id: 'green', name: 'Green' }];
    const own: Record<string, string[]> = { a: ['red'], b: ['blue'], c: ['red', 'green'] };
    const find = (...words: string[]) => tagged(['a', 'b', 'c', 'd'].map(entry), words, (path) => own[path] ?? [], known).map(({ path }) => path).join('');
    expect([find('red'), find('urgent'), find('urg'), find('blue'), find('urgent', 'green'), find('pink'), find()]).toEqual(['b', 'ac', 'ac', 'b', 'c', '', 'abcd']);
  });
});

describe('tags in the window', () => {
  beforeEach(() => localStorage.clear());
  afterEach(cleanup);
  it('are set from the menu, for all files at once', () => {
    const { result, unmount } = renderHook(useTags);
    const menu = (paths: string[]) => TagMenuActions(result.current, paths, result.current.set)[0];
    act(() => result.current.set(['C:\\a'], 'red', true));
    expect(menu(['C:\\a', 'C:\\b']).more![0].isOn).toBe(false);
    act(() => menu(['C:\\a', 'C:\\b']).more![0].run());
    expect(menu(['C:\\a', 'C:\\b']).more!.filter(({ isOn }) => isOn).map(({ id }) => id)).toEqual(['tag-red']);
    act(() => menu(['C:\\a']).more![0].run());
    expect(result.current.all('red')).toEqual(['C:\\b']);
    act(() => menu(['C:\\b']).more!.find(({ id }) => id === 'tag-none')!.run());
    expect(result.current.all('red')).toEqual([]);
    expect(menu([]).isOff).toBe(true);
    act(() => result.current.rename('red', 'Urgent'));
    unmount();
    expect(renderHook(useTags).result.current.tags[0].name).toBe('Urgent');
  });
  it('are dots with their names behind a file', () => {
    const of = vi.fn((path: string) => (path === 'C:\\a' ? ['red', 'blue'] : []));
    const view = render(createElement(TagsContext.Provider, { value: { tags: TAGS, of } }, createElement(TagDots, { path: 'C:\\a' }), createElement(TagDots, { path: 'C:\\b' })));
    expect(view.getAllByRole('img').map((dots) => [dots.getAttribute('aria-label'), dots.children.length])).toEqual([['Tags: Red, Blue', 2]]);
  });
});
