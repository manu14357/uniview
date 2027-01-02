import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { arrange, sortedBy, sortedThenBy, thenOf } from '../../desktop/src/state/order';
import { DEFAULTS, type Settings } from '../../desktop/src/state/settings';
import type { FolderSize, ViewState } from '../../desktop/src/types';

const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1, modified: 1, ...more });
const VIEW: ViewState = { view: 'details', sort: 'name', isReversed: false, group: 'none', gridSize: 'medium' };
const measured = (name: string, size: number, isDone = true): [string, FolderSize] => [`C:\\work\\${name}`, { path: `C:\\work\\${name}`, size, files: 1, folders: 0, isDone }];

describe('the order of a folder', () => {
  // In the order of their names, as Rust gives them.
  const all = [
    entry('a.pdf', { size: 9, created: 5 }),
    entry('Bolts', { isFolder: true, size: 0, modified: 3 }),
    entry('notes.xyz', { modified: 4 }),
    entry('Part 9.ipt', { modified: 9, created: 8 }),
    entry('part 10.ipt', { size: 5 }),
    entry('Zoo', { isFolder: true, size: 0, modified: 7 }),
  ];
  const names = (view: Partial<ViewState> = {}, settings: Partial<Settings> = {}, sizes?: Map<string, FolderSize>) => {
    const sections = arrange(all, { ...VIEW, ...view }, { ...DEFAULTS, ...settings }, sizes);
    expect(sections).toHaveLength(1);
    expect(sections[0].label).toBe('');
    return sections[0].entries.map(({ name }) => name);
  };

  it('has folders first, or among the files', () => {
    expect(names()).toEqual(['Bolts', 'Zoo', 'a.pdf', 'notes.xyz', 'Part 9.ipt', 'part 10.ipt']);
    expect(names({ isReversed: true })).toEqual(['Zoo', 'Bolts', 'part 10.ipt', 'Part 9.ipt', 'notes.xyz', 'a.pdf']);
    expect(names({}, { foldersFirst: false })).toEqual(all.map(({ name }) => name));
  });
  it('leaves out what the viewer cannot show, but no folders', () => {
    expect(names({}, { showsOthers: false })).toEqual(['Bolts', 'Zoo', 'a.pdf', 'Part 9.ipt', 'part 10.ipt']);
  });
  it('has the newest and the largest first', () => {
    expect(names({ sort: 'modified' })).toEqual(['Zoo', 'Bolts', 'Part 9.ipt', 'notes.xyz', 'a.pdf', 'part 10.ipt']);
    expect(names({ sort: 'modified', isReversed: true })).toEqual(['Bolts', 'Zoo', 'a.pdf', 'part 10.ipt', 'notes.xyz', 'Part 9.ipt']);
    expect(names({ sort: 'size' })).toEqual(['Bolts', 'Zoo', 'a.pdf', 'part 10.ipt', 'notes.xyz', 'Part 9.ipt']);
  });
  it('has what is not known last in both directions', () => {
    expect(names({ sort: 'created' })).toEqual(['Bolts', 'Zoo', 'Part 9.ipt', 'a.pdf', 'notes.xyz', 'part 10.ipt']);
    expect(names({ sort: 'created', isReversed: true })).toEqual(['Bolts', 'Zoo', 'a.pdf', 'Part 9.ipt', 'notes.xyz', 'part 10.ipt']);
  });
  it('sorts by kind, and by name within one', () => {
    expect(names({ sort: 'kind' })).toEqual(['Bolts', 'Zoo', 'Part 9.ipt', 'part 10.ipt', 'a.pdf', 'notes.xyz']);
    expect(names({ sort: 'kind', isReversed: true })).toEqual(['Bolts', 'Zoo', 'notes.xyz', 'a.pdf', 'Part 9.ipt', 'part 10.ipt']);
  });
  it('sorts by a second column where the first one is the same', () => {
    const then = (sort: ViewState['sort'], isReversed = false) => ({ then: { sort, isReversed } });
    const files = (view: Partial<ViewState>) => names(view).slice(2);
    expect(files({ sort: 'kind', ...then('size') })).toEqual(['part 10.ipt', 'Part 9.ipt', 'a.pdf', 'notes.xyz']);
    expect(files({ sort: 'kind', ...then('size', true) })).toEqual(['Part 9.ipt', 'part 10.ipt', 'a.pdf', 'notes.xyz']);
    expect(files({ sort: 'kind', isReversed: true, ...then('size') })).toEqual(['notes.xyz', 'a.pdf', 'part 10.ipt', 'Part 9.ipt']);
    expect(files({ sort: 'kind', ...then('name', true) })).toEqual(['part 10.ipt', 'Part 9.ipt', 'a.pdf', 'notes.xyz']);
    expect(files({ sort: 'size', ...then('modified') })).toEqual(['a.pdf', 'part 10.ipt', 'Part 9.ipt', 'notes.xyz']);
    // What is not known is the same for all, and comes last.
    expect(files({ sort: 'created', ...then('size', true) })).toEqual(['Part 9.ipt', 'a.pdf', 'notes.xyz', 'part 10.ipt']);
  });
  it('takes times of the same minute for the same, and equal names of several folders', () => {
    const at = (name: string, modified: number, size: number, folder = '') => entry(name, { path: `C:\\${folder}\\${name}`, modified, size });
    const order = (entries: Entry[], view: Partial<ViewState>) => arrange(entries, { ...VIEW, ...view }, DEFAULTS)[0].entries.map(({ path }) => path.slice(3));
    const times = [at('a', 600_001, 1), at('b', 600_900, 5), at('c', 660_000, 2)];
    expect(order(times, { sort: 'modified' })).toEqual(['\\c', '\\b', '\\a']);
    expect(order(times, { sort: 'modified', then: { sort: 'size', isReversed: true } })).toEqual(['\\c', '\\a', '\\b']);
    const found = [at('Part.stp', 1, 1, 'x'), at('part.stp', 1, 9, 'y'), at('part.stp', 1, 5, 'z'), at('zoo.stp', 1, 7)];
    expect(order(found, { then: { sort: 'size', isReversed: false } })).toEqual(['y\\part.stp', 'z\\part.stp', 'x\\Part.stp', '\\zoo.stp']);
  });
  it('takes only a good second column', () => {
    const of = (then: unknown, sort: ViewState['sort'] = 'kind') => thenOf({ sort, then: then as ViewState['then'] });
    expect(of({ sort: 'size', isReversed: true })).toEqual({ sort: 'size', isReversed: true });
    expect([of(undefined), of(null), of('size'), of({}), of({ sort: 'colour' }), of({ sort: 'kind' }), of({ sort: 'name' })]).toEqual(Array(7).fill(null));
    expect(of({ sort: 'name', isReversed: true })).toEqual({ sort: 'name', isReversed: true });
    expect(names({ sort: 'kind', then: { sort: 'colour' } as never })).toEqual(names({ sort: 'kind' }));
  });
  it('follows the clicks on the headings', () => {
    const now = (view: Partial<ViewState>) => ({ ...VIEW, ...view });
    let view = now(sortedBy(VIEW, 'kind'));
    expect([view.sort, thenOf(view)]).toEqual(['kind', null]);
    view = now({ ...view, ...sortedThenBy(view, 'size') });
    expect(thenOf(view)).toEqual({ sort: 'size', isReversed: false });
    view = now({ ...view, ...sortedThenBy(view, 'size') });
    expect(thenOf(view)).toEqual({ sort: 'size', isReversed: true });
    // The first one turns around, and the second one stays.
    view = now({ ...view, ...sortedBy(view, 'kind') });
    expect([view.isReversed, thenOf(view)?.sort]).toEqual([true, 'size']);
    view = now({ ...view, ...sortedBy(view, 'modified') });
    expect([view.sort, view.isReversed, thenOf(view)]).toEqual(['modified', false, null]);
  });
  it('sorts folders by what was counted to the end', () => {
    expect(names({ sort: 'size' }, {}, new Map([measured('Bolts', 3), measured('Zoo', 7)])).slice(0, 2)).toEqual(['Zoo', 'Bolts']);
    expect(names({ sort: 'size' }, {}, new Map([measured('Bolts', 3), measured('Zoo', 7, false)])).slice(0, 2)).toEqual(['Bolts', 'Zoo']);
    expect(names({ sort: 'size' }, { foldersFirst: false }, new Map([measured('Zoo', 7)]))).toEqual(['a.pdf', 'Zoo', 'part 10.ipt', 'notes.xyz', 'Part 9.ipt', 'Bolts']);
  });
  it('does not change the list it is given', () => {
    const before = [...all];
    names({ isReversed: true });
    names({ sort: 'size' });
    expect(all).toEqual(before);
  });

  it('is quick with 100,000 files', () => {
    const many = Array.from({ length: 100_000 }, (_, i) => entry(`part ${i}.stp`, { modified: (i * 7919) % 1_000_003 }));
    // The first time the engine only learns the code.
    arrange(many.slice(0, 2000), { ...VIEW, sort: 'modified' }, DEFAULTS);
    const started = performance.now();
    const [{ entries }] = arrange(many, { ...VIEW, sort: 'modified' }, DEFAULTS);
    expect(performance.now() - started).toBeLessThan(500);
    expect(entries).toHaveLength(100_000);
    expect(entries.every(({ modified }, i) => i === 0 || entries[i - 1].modified >= modified)).toBe(true);
    const again = performance.now();
    expect(arrange(many, { ...VIEW, sort: 'kind', then: { sort: 'modified', isReversed: false } }, DEFAULTS)[0].entries).toEqual(entries);
    expect(performance.now() - again).toBeLessThan(1000);
  });
});

describe('headings in a folder', () => {
  const sections = (all: Entry[], view: Partial<ViewState>, sizes?: Map<string, FolderSize>) => arrange(all, { ...VIEW, ...view }, DEFAULTS, sizes).map(({ label, entries }) => [label, entries.map(({ name }) => name)]);

  it('are none for an empty folder', () => {
    expect(sections([], { group: 'kind' })).toEqual([]);
    expect(sections([], {})).toEqual([['', []]]);
  });

  it('go by kind, models first', () => {
    const all = [entry('a.pdf'), entry('b.step'), entry('c.ipt'), entry('d.xyz'), entry('e.stp'), entry('Sub', { isFolder: true })];
    expect(sections(all, { group: 'kind' })).toEqual([
      ['Folders', ['Sub']],
      ['Inventor part', ['c.ipt']],
      ['STEP model', ['b.step', 'e.stp']],
      ['PDF document', ['a.pdf']],
      ['XYZ file', ['d.xyz']],
    ]);
  });

  it('go by size, the largest first when that is the order', () => {
    const all = [entry('a', { size: 0 }), entry('b', { size: 15_999 }), entry('c', { size: 16_000 }), entry('d', { size: 2e6 }), entry('e', { size: 2e8 }), entry('f', { size: 1e9 }), entry('Sub', { isFolder: true, size: 0 })];
    const labels = (view: Partial<ViewState>, sizes?: Map<string, FolderSize>) => sections(all, { group: 'size', ...view }, sizes).map(([label]) => String(label).split(' ')[0]);
    expect(labels({})).toEqual(['Folders', 'Empty', 'Tiny', 'Small', 'Medium', 'Large', 'Huge']);
    expect(labels({ sort: 'size' })).toEqual(['Folders', 'Huge', 'Large', 'Medium', 'Small', 'Tiny', 'Empty']);
    expect(sections(all, { group: 'size' }, new Map([measured('Sub', 2e9)])).at(-1)![1]).toEqual(['Sub', 'f']);
  });

  it('go by the first letter', () => {
    const all = [entry('_x'), entry('12.stp'), entry('7.stp'), entry('Äpfel'), entry('apple'), entry('Bolt'), entry('болт')];
    expect(sections(all, { group: 'name' })).toEqual([
      ['#', ['_x']],
      ['0–9', ['12.stp', '7.stp']],
      ['A', ['Äpfel', 'apple']],
      ['B', ['Bolt']],
      ['Б', ['болт']],
    ]);
    expect(sections(all, { group: 'name', isReversed: true }).map(([label]) => label)).toEqual(['Б', 'B', 'A', '0–9', '#']);
  });

  describe('by time', () => {
    beforeEach(() => vi.useFakeTimers({ now: new Date(2026, 4, 21, 15), toFake: ['Date'] })); // a Thursday
    afterEach(() => vi.useRealTimers());
    const at = (name: string, ...when: [number, number, number]) => entry(name, { modified: new Date(...when).getTime() });
    it('go from today to long ago', () => {
      const all = [at('a', 2026, 4, 21), at('b', 2026, 4, 20), at('c', 2026, 4, 18), at('d', 2026, 4, 17), at('e', 2026, 4, 11), at('f', 2026, 4, 10), at('g', 2026, 3, 30), at('h', 2026, 2, 31), at('i', 2025, 11, 31), entry('j', { modified: 0 })];
      const labels = [
        ['Today', ['a']],
        ['Yesterday', ['b']],
        ['Earlier this week', ['c']],
        ['Last week', ['d', 'e']],
        ['Earlier this month', ['f']],
        ['Last month', ['g']],
        ['Earlier this year', ['h']],
        ['Older', ['i', 'j']],
      ];
      expect(sections(all, { group: 'modified', sort: 'name' })).toEqual(labels);
      expect(sections(all, { group: 'modified', sort: 'modified', isReversed: true }).map(([label]) => label)).toEqual(labels.map(([label]) => label).reverse());
    });
  });
});
