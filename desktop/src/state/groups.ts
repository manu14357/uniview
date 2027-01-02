import { goodTabs, isBlank, MOST_CLOSED, pinnedFirst, type Tabs } from './tabs';
import type { Tab } from '../types';

/** Tabs that are kept under a name. Only their places: what was before them, and the files beside one, are not. */
export interface TabGroup {
  id: number;
  name: string;
  tabs: Pick<Tabs, 'all' | 'active'>;
}

export const MOST_GROUPS = 50;
export const LONGEST_NAME = 60;

export const goodName = (name: string) => name.replace(/\s+/g, ' ').trim().slice(0, LONGEST_NAME).trim();
const isSameName = (a: string, b: string) => goodName(a).toLowerCase() === goodName(b).toLowerCase();

export const named = (groups: readonly TabGroup[], name: string) => groups.find((group) => isSameName(group.name, name));

/** Why a name is no good for another group, or for `own`; empty when it is. Saving under a name that is there is good. */
export function problemOfGroup(groups: readonly TabGroup[], name: string, own?: TabGroup): string {
  if (!goodName(name)) return 'Type a name.';
  const other = named(groups, name);
  if (own) return other && other.id !== own.id ? `There is a group “${other.name}” already. Choose another name.` : '';
  return !other && groups.length >= MOST_GROUPS ? `There are ${MOST_GROUPS} groups already. Delete one that you do not need.` : '';
}

function placesOf({ all, active }: TabGroup['tabs']): TabGroup['tabs'] {
  const bare = all.map((tab): Tab => (tab.kind === 'file' ? { ...tab, others: [] } : { ...tab, panes: tab.panes.map(({ path }) => ({ path, back: [], forward: [] })) }));
  return { all: bare, active };
}

/** Groups from the store, whatever is in it. */
export function goodGroups(kept: unknown): TabGroup[] {
  const good: TabGroup[] = [];
  for (const one of Array.isArray(kept) ? (kept as unknown[]) : []) {
    if (typeof one !== 'object' || one === null || !('name' in one) || typeof one.name !== 'string' || !('tabs' in one)) continue;
    const tabs = goodTabs(one.tabs);
    const name = goodName(one.name);
    if (!tabs || !name || named(good, name) || good.length >= MOST_GROUPS) continue;
    const id = 'id' in one && Number.isSafeInteger(one.id) && !good.some((other) => other.id === one.id) ? (one.id as number) : nextId(good);
    good.push({ id, name, tabs: placesOf(tabs) });
  }
  return good;
}

const nextId = (groups: readonly TabGroup[]) => Math.max(0, ...groups.map(({ id }) => id)) + 1;

/** With these tabs under a name. A group that has the name already gets them in place of its own. */
export function withSaved(groups: readonly TabGroup[], name: string, tabs: Tabs): readonly TabGroup[] {
  const same = named(groups, name);
  if (same) return withTabs(groups, same.id, tabs);
  if (problemOfGroup(groups, name)) return groups;
  return [...groups, { id: nextId(groups), name: goodName(name), tabs: placesOf(tabs) }];
}

export const withTabs = (groups: readonly TabGroup[], id: number, tabs: TabGroup['tabs']): readonly TabGroup[] => groups.map((group) => (group.id === id ? { ...group, tabs: placesOf(tabs) } : group));

export function withGroupName(groups: readonly TabGroup[], id: number, name: string): readonly TabGroup[] {
  const own = groups.find((group) => group.id === id);
  if (!own || problemOfGroup(groups, name, own)) return groups;
  return groups.map((group) => (group === own ? { ...own, name: goodName(name) } : group));
}

export const withoutGroup = (groups: readonly TabGroup[], id: number): readonly TabGroup[] => groups.filter((group) => group.id !== id);

/** One that was deleted, at its place again. */
export function withBack(groups: readonly TabGroup[], group: TabGroup, at: number): readonly TabGroup[] {
  if (named(groups, group.name) || groups.length >= MOST_GROUPS) return groups;
  const id = groups.some((other) => other.id === group.id) ? nextId(groups) : group.id;
  return [...groups.slice(0, at), { ...group, id }, ...groups.slice(at)];
}

/** The tabs of a group under numbers that no tab of the window had. */
function numbered({ tabs }: TabGroup, from: number): { all: Tab[]; active: number } {
  const all = tabs.all.map((tab, i) => ({ ...tab, id: from + i }));
  return { all, active: from + Math.max(0, tabs.all.findIndex(({ id }) => id === tabs.active)) };
}

/** The group in place of all tabs. These can be opened again one by one, too, as closed ones. */
export function openGroup(now: Tabs, group: TabGroup): Tabs {
  const { all, active } = numbered(group, now.nextId);
  return { all, active, used: [active], closed: [...now.closed, ...now.all.filter((tab) => !isBlank(tab))].slice(-MOST_CLOSED), nextId: now.nextId + all.length };
}

/** The tabs of the group behind those that are open. */
export function addGroup(now: Tabs, group: TabGroup): Tabs {
  const { all, active } = numbered(group, now.nextId);
  return { ...now, all: pinnedFirst([...now.all, ...all]), active, used: [active, ...now.used], nextId: now.nextId + all.length };
}

/** The tabs as they were `before` a group took their place. Their numbers are still free. */
export const broughtBack = (now: Tabs, before: Tabs): Tabs => ({ ...before, nextId: Math.max(now.nextId, before.nextId) });

/** Whether there is anything in these tabs that somebody could miss. */
export const hasPlaces = ({ all }: Pick<Tabs, 'all'>) => all.some((tab) => !isBlank(tab));
