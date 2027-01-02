import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { addGroup, broughtBack, goodGroups, hasPlaces, MOST_GROUPS, openGroup, problemOfGroup, withBack, withGroupName, withoutGroup, withSaved, withTabs, type TabGroup } from '../../desktop/src/state/groups';
import { changeTabs, firstTabs, goodTabs, type TabChange, type Tabs } from '../../desktop/src/state/tabs';

const entry = (name: string): Entry => ({ name, path: `C:\\${name}`, isFolder: false, size: 1, modified: 1 });
const after = (tabs: Tabs, ...changes: TabChange[]) => changes.reduce(changeTabs, tabs);
/** What each tab shows, with `*` for the one that is used and `!` for pinned ones. */
const shown = ({ all, active }: Pick<Tabs, 'all' | 'active'>) =>
  all.map((tab) => `${tab.kind === 'file' ? tab.entry.name : tab.panes.map(({ path }) => path ?? 'Home').join('|')}${tab.isPinned ? '!' : ''}${tab.id === active ? '*' : ''}`);
const names = (groups: readonly TabGroup[]) => groups.map(({ name }) => name);

/** A pinned folder, two panes (used), and a file. */
const work = after(
  firstTabs('a'),
  { do: 'pin', id: 1 },
  { do: 'open-folder', path: 'b' },
  { do: 'go', path: 'b2' },
  { do: 'split', path: 'c' },
  { do: 'open-file', entry: entry('x.stp'), others: [entry('x.stp'), entry('y.stp')] },
  { do: 'show', id: 2 },
);
const [group] = withSaved([], ' My  work ', work);

describe('saving', () => {
  it('keeps the places with their panes, pins and the used one, and nothing else', () => {
    expect(group.name).toBe('My work');
    expect(shown(group.tabs)).toEqual(['a!', 'b2|c*', 'x.stp']);
    expect(group.tabs.all[1]).toMatchObject({ active: 1, panes: [{ back: [], forward: [] }, {}] });
    expect(group.tabs.all[2]).toMatchObject({ others: [] });
    // The tabs of the window stay as they were.
    expect(work.all[1]).toMatchObject({ panes: [{ back: ['b'] }, {}] });
  });
  it('under a name that is there takes the place of its tabs', () => {
    const groups = withSaved(withSaved([group], 'Other', firstTabs('z')), 'my WORK', firstTabs('q'));
    expect(names(groups)).toEqual(['My work', 'Other']);
    expect(shown(groups[0].tabs)).toEqual(['q*']);
    expect(withTabs(groups, groups[0].id, group.tabs)[0].tabs).toEqual(group.tabs);
  });
  it('ends at so many', () => {
    let groups: readonly TabGroup[] = [];
    for (let i = 0; i <= MOST_GROUPS; i++) groups = withSaved(groups, `Group ${i}`, work);
    expect(groups).toHaveLength(MOST_GROUPS);
    expect(problemOfGroup(groups, 'One more')).toContain('50 groups');
    expect(problemOfGroup(groups, 'group 3')).toBe('');
    expect(new Set(groups.map(({ id }) => id)).size).toBe(MOST_GROUPS);
  });
});

describe('changing', () => {
  const groups = withSaved([group], 'Other', firstTabs('z'));
  it('gives names that no other group has', () => {
    expect(names(withGroupName(groups, group.id, 'Parts: 1/2'))).toEqual(['Parts: 1/2', 'Other']);
    expect(names(withGroupName(groups, group.id, 'my work'))).toEqual(['my work', 'Other']);
    expect(withGroupName(groups, group.id, 'OTHER')).toBe(groups);
    expect(withGroupName(groups, group.id, '  ')).toBe(groups);
    expect(problemOfGroup(groups, 'other', group)).toContain('“Other”');
  });
  it('deletes one and brings it back to its place', () => {
    const rest = withoutGroup(groups, group.id);
    expect(names(rest)).toEqual(['Other']);
    expect(withBack(rest, group, 0)).toEqual(groups);
    expect(withBack(groups, group, 0)).toBe(groups);
    // Its number may have been given to another one since.
    const later = withBack([{ ...groups[1], id: group.id }], group, 1);
    expect(later.map(({ id }) => id)).toEqual([group.id, group.id + 1]);
  });
});

describe('opening', () => {
  const before = after(firstTabs('p'), { do: 'open-folder', path: 'q' });
  const open = openGroup(before, group);

  it('takes the place of the tabs, with new numbers', () => {
    expect(shown(open)).toEqual(['a!', 'b2|c*', 'x.stp']);
    expect(open.all.some(({ id }) => before.all.some((tab) => tab.id === id))).toBe(false);
    expect(shown(after(open, { do: 'open-folder', path: 'n' }))).toEqual(['a!', 'b2|c', 'x.stp', 'n*']);
    expect(shown(after(open, { do: 'close', id: open.active }))).toEqual(['a!*', 'x.stp']);
  });
  it('can be undone, and the tabs are among the closed ones too', () => {
    expect(shown(broughtBack(open, before))).toEqual(['p', 'q*']);
    expect(broughtBack(open, before).nextId).toBe(open.nextId);
    expect(shown(after(open, { do: 'reopen' }))).toEqual(['a!', 'b2|c', 'x.stp', 'q*']);
    expect([hasPlaces(before), hasPlaces(firstTabs(null))]).toEqual([true, false]);
  });
  it('can add to the tabs', () => {
    const more = addGroup(addGroup(before, group), group);
    expect(shown(more)).toEqual(['a!', 'a!', 'p', 'q', 'b2|c', 'x.stp', 'b2|c*', 'x.stp']);
    expect(new Set(more.all.map(({ id }) => id)).size).toBe(8);
  });
  it('is understood by another window', () => {
    const there = goodTabs(JSON.parse(JSON.stringify(group.tabs)));
    expect(there && shown(there)).toEqual(['a!', 'b2|c*', 'x.stp']);
  });
});

describe('the store', () => {
  it('gives back what was saved', () => {
    const groups = withSaved([group], 'Other', firstTabs(null));
    expect(goodGroups(JSON.parse(JSON.stringify(groups)))).toEqual(groups);
  });
  it('leaves out what is no good', () => {
    const tabs = group.tabs;
    expect(goodGroups(null)).toEqual([]);
    expect(goodGroups({ name: 'a', tabs })).toEqual([]);
    const groups = goodGroups([null, 1, { name: 'a' }, { name: 2, tabs }, { name: ' ', tabs }, { name: 'b', tabs: { all: [] } }, { id: 7, name: 'c', tabs }, { id: 7, name: 'd', tabs }, { name: 'C', tabs }, { id: 'x', name: 'e', tabs }]);
    expect(groups.map(({ id, name }) => [id, name])).toEqual([[7, 'c'], [8, 'd'], [9, 'e']]);
    expect(goodGroups(Array.from({ length: 80 }, (_, i) => ({ id: i, name: `g${i}`, tabs })))).toHaveLength(MOST_GROUPS);
  });
});
