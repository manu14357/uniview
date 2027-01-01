import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { changeTabs, firstTabs, goodTabs, keptTabs, type TabChange, type Tabs } from '../../desktop/src/state/tabs';
import type { FolderTab } from '../../desktop/src/types';

const entry = (name: string): Entry => ({ name, path: `C:\\${name}`, isFolder: false, size: 1, modified: 1 });
const after = (tabs: Tabs, ...changes: TabChange[]) => changes.reduce(changeTabs, tabs);
/** What each tab shows, with `*` for the one that is used and `!` for pinned ones. */
const shown = ({ all, active }: Tabs) =>
  all.map((tab) => `${tab.kind === 'file' ? tab.entry.name : tab.panes.map(({ path }) => path ?? 'Home').join('|')}${tab.isPinned ? '!' : ''}${tab.id === active ? '*' : ''}`);
const folder = ({ all, active }: Tabs) => all.find(({ id }) => id === active) as FolderTab;
const open = (path: string, isBehind = false): TabChange => ({ do: 'open-folder', path, isBehind });
/** The tabs a (1), b (2), c (3) and d (4), which is used. */
const four = after(firstTabs('a'), open('b'), open('c'), open('d'));

describe('tabs', () => {
  it('begin with one', () => {
    expect(shown(firstTabs(null))).toEqual(['Home*']);
    expect(shown(four)).toEqual(['a', 'b', 'c', 'd*']);
  });
  it('can be opened behind', () => {
    const tabs = after(firstTabs('a'), open('b', true));
    expect(shown(tabs)).toEqual(['a*', 'b']);
    expect(shown(after(tabs, { do: 'close', id: 1 }))).toEqual(['b*']);
  });
  it('show a file once', () => {
    const tabs = after(firstTabs('a'), { do: 'open-file', entry: entry('x.stp'), others: [] }, { do: 'show', id: 1 }, { do: 'open-file', entry: { ...entry('x.stp'), size: 2 }, others: [entry('y.stp')] });
    expect(shown(tabs)).toEqual(['a', 'x.stp*']);
    expect(tabs.all[1]).toMatchObject({ entry: { size: 2 }, others: [{ name: 'y.stp' }] });
    expect(after(tabs, { do: 'open-file', entry: entry('x.stp'), others: [] }).all[1]).toMatchObject({ others: [{ name: 'y.stp' }] });
    expect(shown(after(tabs, { do: 'file', id: 2, entry: entry('y.stp') }))).toEqual(['a', 'y.stp*']);
  });
  it('go round', () => {
    expect(shown(after(four, { do: 'step', by: 1 }))).toEqual(['a*', 'b', 'c', 'd']);
    expect(shown(after(four, { do: 'step', by: -5 }))).toEqual(['a', 'b', 'c*', 'd']);
  });

  it('show the one that was used last when one is closed', () => {
    const tabs = after(four, { do: 'show', id: 2 }, { do: 'show', id: 3 }, { do: 'close', id: 3 });
    expect(tabs.used).toEqual([2, 4, 1]);
    expect(shown(tabs)).toEqual(['a', 'b*', 'd']);
    expect(shown(after(tabs, { do: 'close', id: 1 }))).toEqual(['b*', 'd']);
    expect(after(tabs, { do: 'close', id: 99 })).toBe(tabs);
  });
  it('are never none', () => {
    const tabs = after(firstTabs('a'), { do: 'close', id: 1 });
    expect(shown(tabs)).toEqual(['Home*']);
    expect(after(tabs, { do: 'close', id: tabs.active })).toBe(tabs);
    expect(shown(after(tabs, { do: 'reopen' }))).toEqual(['Home', 'a*']);
  });
  it('can be closed all but one, or to the right, without pinned ones', () => {
    const pinned = after(four, { do: 'pin', id: 3 });
    expect(shown(pinned)).toEqual(['c!', 'a', 'b', 'd*']);
    expect(shown(after(pinned, { do: 'close-others', id: 1 }))).toEqual(['c!', 'a*']);
    expect(shown(after(pinned, { do: 'close-right', id: 1 }))).toEqual(['c!', 'a*']);
    expect(shown(after(pinned, { do: 'close', id: 3 }))).toEqual(['a', 'b', 'd*']);
  });
  it('come back with their history, the last one first, and no more than 20', () => {
    const moved = after(four, { do: 'go', path: 'd2' }, { do: 'close', id: 4 }, { do: 'close', id: 1 }, { do: 'reopen' }, { do: 'reopen' });
    expect(shown(moved)).toEqual(['b', 'c', 'a', 'd2*']);
    expect(folder(moved).panes[0].back).toEqual(['d']);
    expect(after(moved, { do: 'reopen' })).toBe(moved);
    let many = firstTabs('a');
    for (let i = 0; i < 30; i++) many = after(many, open(`${i}`), { do: 'close', id: many.nextId });
    expect(many.closed).toHaveLength(20);
  });
  it('have each number once', () => {
    const tabs = after(four, { do: 'close', id: 4 }, open('e'), { do: 'reopen' }, { do: 'duplicate', id: 1 });
    expect(new Set(tabs.all.map(({ id }) => id)).size).toBe(tabs.all.length);
  });

  it('can be pinned, moved and doubled, with the pinned ones first', () => {
    const two = after(four, { do: 'pin', id: 3 }, { do: 'pin', id: 2 });
    expect(shown(two)).toEqual(['c!', 'b!', 'a', 'd*']);
    expect(shown(after(two, { do: 'pin', id: 3 }))).toEqual(['b!', 'c', 'a', 'd*']);
    expect(shown(after(two, { do: 'move', id: 4, to: 0 }))).toEqual(['c!', 'b!', 'd*', 'a']);
    expect(shown(after(four, { do: 'move', id: 1, to: 2 }))).toEqual(['b', 'c', 'a', 'd*']);
    expect(shown(after(four, { do: 'move', id: 1, to: 99 }))).toEqual(['b', 'c', 'd*', 'a']);
    expect(after(four, { do: 'move', id: 1, to: 0 })).toBe(four);
    expect(shown(after(four, { do: 'duplicate', id: 2 }))).toEqual(['a', 'b', 'b*', 'c', 'd']);
    expect(shown(after(two, { do: 'duplicate', id: 3 }))).toEqual(['c!', 'b!', 'c*', 'a', 'd']);
  });
});

describe('the history of a tab', () => {
  it('goes back and forward', () => {
    const tabs = after(firstTabs(null), { do: 'go', path: 'a' }, { do: 'go', path: 'b' }, { do: 'back' });
    expect(folder(tabs).panes[0]).toEqual({ path: 'a', back: [null], forward: ['b'] });
    expect(folder(after(tabs, { do: 'forward' })).panes[0]).toEqual({ path: 'b', back: [null, 'a'], forward: [] });
    expect(folder(after(tabs, { do: 'go', path: 'c' })).panes[0]).toEqual({ path: 'c', back: [null, 'a'], forward: [] });
    const home = after(tabs, { do: 'back' });
    expect(shown(home)).toEqual(['Home*']);
    expect(after(home, { do: 'back' })).toBe(home);
  });
  it('has no step for the same folder, and at most 100', () => {
    const tabs = firstTabs('a');
    expect(after(tabs, { do: 'go', path: 'a' })).toBe(tabs);
    const far = after(tabs, ...Array.from({ length: 150 }, (_, i): TabChange => ({ do: 'go', path: `${i}` })));
    expect(folder(far).panes[0].back).toHaveLength(100);
    expect(folder(far).panes[0].back.at(-1)).toBe('148');
  });
  it('can go on in another tab, and leaves a file open', () => {
    expect(shown(after(four, { do: 'go', path: 'x', tab: 2 }))).toEqual(['a', 'x', 'c', 'd*']);
    const file = after(firstTabs('a'), { do: 'open-file', entry: entry('x.stp'), others: [] });
    expect(shown(after(file, { do: 'go', path: 'b' }))).toEqual(['a', 'x.stp', 'b*']);
    expect(after(file, { do: 'back' })).toBe(file);
  });
});

describe('two panes', () => {
  const two = after(firstTabs('a'), { do: 'split' });
  it('begin with the same folder, or another one', () => {
    expect(shown(two)).toEqual(['a|a*']);
    expect(folder(two).active).toBe(1);
    expect(shown(after(firstTabs('a'), { do: 'split', path: null }))).toEqual(['a|Home*']);
    expect(after(two, { do: 'split' })).toBe(two);
  });
  it('open a folder in the other pane', () => {
    const tabs = after(two, { do: 'split', path: 'b' });
    expect(shown(tabs)).toEqual(['b|a*']);
    expect(folder(tabs).active).toBe(0);
  });
  it('each go their own way', () => {
    const tabs = after(two, { do: 'go', path: 'b' }, { do: 'pane', at: 0 }, { do: 'go', path: 'c' }, { do: 'go', path: 'd', pane: 1 });
    expect(shown(tabs)).toEqual(['c|d*']);
    expect(shown(after(tabs, { do: 'back' }))).toEqual(['a|d*']);
    expect(after(tabs, { do: 'pane', at: 2 })).toBe(tabs);
  });
  it('can change their places, and become one again', () => {
    const tabs = after(two, { do: 'go', path: 'b' });
    const turned = after(tabs, { do: 'swap' });
    expect(shown(turned)).toEqual(['b|a*']);
    expect(folder(turned).active).toBe(0);
    expect(shown(after(turned, { do: 'unsplit' }))).toEqual(['b*']);
    expect(shown(after(tabs, { do: 'unsplit' }))).toEqual(['b*']);
    expect(after(four, { do: 'unsplit' })).toBe(four);
    expect(after(four, { do: 'swap' })).toBe(four);
  });
});

describe('tabs in the store', () => {
  it('come back as they were', () => {
    const others = Array.from({ length: 1000 }, (_, i) => entry(`${i}.stp`));
    const tabs = after(four, { do: 'pin', id: 3 }, { do: 'open-file', entry: others[500], others }, { do: 'show', id: 2 }, { do: 'split', path: 'x' }, { do: 'close', id: 1 });
    const back = goodTabs(JSON.parse(JSON.stringify(keptTabs(tabs))))!;
    expect(shown(back)).toEqual(shown(tabs));
    expect(shown(back)).toEqual(['c!', 'b|x*', 'd', '500.stp']);
    expect(back.closed).toEqual([]);
    const file = back.all[3];
    expect(file.kind === 'file' && file.others.length).toBe(100);
    expect(file.kind === 'file' && file.others).toContainEqual(others[500]);
    expect(shown(after(back, { do: 'close', id: back.active }))).toEqual(['c!', 'd', '500.stp*']);
    expect(after(back, open('new')).all.at(-1)!.id).toBe(5);
  });
  it.each([null, undefined, 7, 'tabs', [], {}, { all: 'a' }, { all: [] }, { all: [null, 7, { kind: 'folder' }, { kind: 'folder', panes: [{ path: 7 }] }, { kind: 'file', entry: { name: 'a' } }] }])('are none for %j', (kept) => expect(goodTabs(kept)).toBeNull());
  it('are only the good ones', () => {
    const tabs = goodTabs({ all: [{ kind: 'game' }, { id: 9, kind: 'folder', panes: [{ path: 'a', back: ['b', 7, null] }], active: 5 }, { id: 9, kind: 'folder', panes: [{ path: null }] }], active: 'x', used: 'y', nextId: -1 })!;
    expect(shown(tabs)).toEqual(['a*', 'Home']);
    expect(folder(tabs)).toMatchObject({ active: 0, isPinned: false, panes: [{ path: 'a', back: ['b', null], forward: [] }] });
    expect(tabs.nextId).toBe(3);
  });
});
