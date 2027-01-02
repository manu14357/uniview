import type { Entry } from '../entry';
import type { FileTab, FolderTab, PaneState, Tab } from '../types';

export interface Tabs {
  /** Never empty. Pinned ones come first. */
  all: Tab[];
  /** The id of the one that is shown. */
  active: number;
  /** Ids in the order they were shown, the latest first. */
  used: number[];
  /** To open them again, the last one last. */
  closed: Tab[];
  nextId: number;
}

export type TabChange =
  | { do: 'open-folder'; path: string | null; isBehind?: boolean }
  | { do: 'open-file'; entry: Entry; others: Entry[] }
  /** Without `tab` and `pane`, those that are used. A file stays open: the folder gets a tab of its own. */
  | { do: 'go'; path: string | null; tab?: number; pane?: number }
  | { do: 'back' | 'forward' }
  | { do: 'show'; id: number }
  | { do: 'step'; by: number }
  | { do: 'close' | 'close-others' | 'close-right' | 'duplicate' | 'pin'; id: number }
  | { do: 'reopen' }
  /** `to`: its place when it is there. */
  | { do: 'move'; id: number; to: number }
  | { do: 'split'; path?: string | null }
  | { do: 'unsplit' }
  | { do: 'pane'; at: number }
  | { do: 'swap' }
  /** Another file in the tab of a file. */
  | { do: 'file'; id: number; entry: Entry; others?: Entry[] };

export const MOST_CLOSED = 20;
const MOST_BACK = 100;
/** More would not fit into the store when a folder is very full. */
const MOST_KEPT_OTHERS = 100;

const newPane = (path: string | null): PaneState => ({ path, back: [], forward: [] });
const newFolder = (id: number, path: string | null): FolderTab => ({ id, kind: 'folder', panes: [newPane(path)], active: 0, isPinned: false });

export function firstTabs(path: string | null): Tabs {
  return { all: [newFolder(1, path)], active: 1, used: [1], closed: [], nextId: 2 };
}

/** With one more at a place. */
const inserted = (all: Tab[], at: number, tab: Tab) => [...all.slice(0, at), tab, ...all.slice(at)];
export const pinnedFirst = (all: Tab[]) => [...all.filter(({ isPinned }) => isPinned), ...all.filter(({ isPinned }) => !isPinned)];

function show(now: Tabs, id: number): Tabs {
  if (now.active === id || !now.all.some((tab) => tab.id === id)) return now;
  return { ...now, active: id, used: [id, ...now.used.filter((one) => one !== id)] };
}

/** With one more tab. `at`: its place, or the end. */
function withTab(now: Tabs, tab: Tab, at = now.all.length, isBehind = false): Tabs {
  const all = pinnedFirst(inserted(now.all, at, tab));
  const next = { ...now, all, nextId: Math.max(now.nextId, tab.id + 1) };
  // One that was never shown is the last to go back to.
  return isBehind ? { ...next, used: [...now.used, tab.id] } : show(next, tab.id);
}

const replaced = (now: Tabs, tab: Tab): Tabs => ({ ...now, all: now.all.map((one) => (one.id === tab.id ? tab : one)) });

const withPane = (tab: FolderTab, at: number, pane: PaneState): FolderTab => ({ ...tab, panes: tab.panes.map((one, i) => (i === at ? pane : one)) });

/** A tab with only Home in it is not worth opening again. */
export const isBlank = (tab: Tab) => tab.kind === 'folder' && tab.panes.every(({ path, back, forward }) => path === null && !back.length && !forward.length);

function close(now: Tabs, isClosed: (tab: Tab, place: number) => boolean): Tabs {
  const gone = now.all.filter(isClosed);
  if (!gone.length) return now;
  const closed = [...now.closed, ...gone.filter((tab) => !isBlank(tab))].slice(-MOST_CLOSED);
  const all = now.all.filter((tab) => !gone.includes(tab));
  if (!all.length) return { all: [newFolder(now.nextId, null)], active: now.nextId, used: [now.nextId], closed, nextId: now.nextId + 1 };
  const used = now.used.filter((id) => all.some((tab) => tab.id === id));
  const active = all.some(({ id }) => id === now.active) ? now.active : (used[0] ?? all[0].id);
  return { ...now, all, active, used, closed };
}

function go(now: Tabs, path: string | null, id = now.active, at?: number): Tabs {
  const tab = now.all.find((one) => one.id === id);
  if (!tab) return now;
  if (tab.kind === 'file') return withTab(now, newFolder(now.nextId, path));
  const place = at ?? tab.active;
  const pane = tab.panes[place];
  if (!pane || pane.path === path) return now;
  return replaced(now, withPane(tab, place, { path, back: [...pane.back, pane.path].slice(-MOST_BACK), forward: [] }));
}

/** One step in the history of a pane. Both lists have the nearest step last. */
function stepped(now: Tabs, isBack: boolean): Tabs {
  const tab = now.all.find(({ id }) => id === now.active);
  if (tab?.kind !== 'folder') return now;
  const pane = tab.panes[tab.active];
  const from = isBack ? pane.back : pane.forward;
  if (!from.length) return now;
  const path = from[from.length - 1];
  const rest = from.slice(0, -1);
  const other = [...(isBack ? pane.forward : pane.back), pane.path].slice(-MOST_BACK);
  return replaced(now, withPane(tab, tab.active, isBack ? { path, back: rest, forward: other } : { path, back: other, forward: rest }));
}

/** What the tabs are after something is done. The same object when nothing changes. */
export function changeTabs(now: Tabs, change: TabChange): Tabs {
  const placeOf = (id: number) => now.all.findIndex((tab) => tab.id === id);
  const active = now.all.find(({ id }) => id === now.active);
  switch (change.do) {
    case 'open-folder':
      return withTab(now, newFolder(now.nextId, change.path), undefined, change.isBehind);
    case 'open-file': {
      const { entry, others } = change;
      const open = now.all.find((tab): tab is FileTab => tab.kind === 'file' && tab.entry.path === entry.path);
      // Without others, those it was opened from before are still the next ones.
      if (open) return show(replaced(now, { ...open, entry, others: others.length ? others : open.others }), open.id);
      return withTab(now, { id: now.nextId, kind: 'file', entry, others, isPinned: false });
    }
    case 'go':
      return go(now, change.path, change.tab, change.pane);
    case 'back':
    case 'forward':
      return stepped(now, change.do === 'back');
    case 'show':
      return show(now, change.id);
    case 'step': {
      const count = now.all.length;
      const next = (((placeOf(now.active) + change.by) % count) + count) % count;
      return show(now, now.all[next].id);
    }
    case 'close':
      // Home alone is what would be there afterwards, too.
      if (now.all.length === 1 && isBlank(now.all[0])) return now;
      return close(now, ({ id }) => id === change.id);
    case 'close-others':
      if (placeOf(change.id) < 0) return now;
      return show(close(now, ({ id, isPinned }) => id !== change.id && !isPinned), change.id);
    case 'close-right': {
      const place = placeOf(change.id);
      if (place < 0) return now;
      const next = close(now, ({ isPinned }, i) => i > place && !isPinned);
      return next.active === now.active ? next : show(next, change.id);
    }
    case 'duplicate': {
      const place = placeOf(change.id);
      return place < 0 ? now : withTab(now, { ...now.all[place], id: now.nextId, isPinned: false }, place + 1);
    }
    case 'pin': {
      const tab = now.all[placeOf(change.id)];
      if (!tab) return now;
      const next = replaced(now, { ...tab, isPinned: !tab.isPinned });
      return { ...next, all: pinnedFirst(next.all) };
    }
    case 'reopen': {
      const last = now.closed.at(-1);
      // Under a new number: another tab may have its old one by now.
      return last ? withTab({ ...now, closed: now.closed.slice(0, -1) }, { ...last, id: now.nextId }) : now;
    }
    case 'move': {
      const place = placeOf(change.id);
      if (place < 0) return now;
      const others = now.all.filter(({ id }) => id !== change.id);
      const all = pinnedFirst(inserted(others, Math.max(change.to, 0), now.all[place]));
      return all.every((tab, i) => tab === now.all[i]) ? now : { ...now, all };
    }
    case 'split': {
      if (active?.kind !== 'folder') return now;
      const other = 1 - active.active;
      if (active.panes.length > 1) return change.path === undefined ? now : changeTabs(go(now, change.path, active.id, other), { do: 'pane', at: other });
      const path = change.path === undefined ? active.panes[0].path : change.path;
      return replaced(now, { ...active, panes: [active.panes[0], newPane(path)], active: 1 });
    }
    case 'unsplit':
      if (active?.kind !== 'folder' || active.panes.length < 2) return now;
      return replaced(now, { ...active, panes: [active.panes[active.active]], active: 0 });
    case 'pane':
      if (active?.kind !== 'folder' || active.active === change.at || !active.panes[change.at]) return now;
      return replaced(now, { ...active, active: change.at });
    case 'swap':
      if (active?.kind !== 'folder' || active.panes.length < 2) return now;
      return replaced(now, { ...active, panes: [...active.panes].reverse(), active: 1 - active.active });
    case 'file': {
      const tab = now.all[placeOf(change.id)];
      return tab?.kind === 'file' ? replaced(now, { ...tab, entry: change.entry, others: change.others ?? tab.others }) : now;
    }
  }
}

/** What goes into the store: without the closed ones, and with only the nearest of many other files. */
export function keptTabs(tabs: Tabs): Tabs {
  const all = tabs.all.map((tab) => {
    if (tab.kind === 'folder' || tab.others.length <= MOST_KEPT_OTHERS) return tab;
    const from = Math.max(tab.others.findIndex(({ path }) => path === tab.entry.path) - MOST_KEPT_OTHERS / 2, 0);
    return { ...tab, others: tab.others.slice(from, from + MOST_KEPT_OTHERS) };
  });
  return { ...tabs, all, closed: [] };
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const isPath = (value: unknown): value is string | null => value === null || (typeof value === 'string' && value !== '');
const isEntry = (value: unknown): value is Entry =>
  isRecord(value) && typeof value.name === 'string' && typeof value.path === 'string' && typeof value.isFolder === 'boolean' && typeof value.size === 'number' && typeof value.modified === 'number';
const listOf = <T>(value: unknown, isGood: (one: unknown) => one is T): T[] => (Array.isArray(value) ? value.filter(isGood) : []);

function goodPane(kept: unknown): PaneState | null {
  if (!isRecord(kept) || !isPath(kept.path)) return null;
  return { path: kept.path, back: listOf(kept.back, isPath).slice(-MOST_BACK), forward: listOf(kept.forward, isPath).slice(-MOST_BACK) };
}

function goodTab(kept: unknown, id: number): Tab | null {
  if (!isRecord(kept)) return null;
  const isPinned = kept.isPinned === true;
  if (kept.kind === 'file') return isEntry(kept.entry) ? { id, kind: 'file', entry: kept.entry, others: listOf(kept.others, isEntry), isPinned } : null;
  if (kept.kind !== 'folder' || !Array.isArray(kept.panes)) return null;
  const panes = kept.panes.slice(0, 2).map(goodPane).filter((pane) => pane !== null);
  return panes.length ? { id, kind: 'folder', panes, active: kept.active === 1 && panes.length > 1 ? 1 : 0, isPinned } : null;
}

/** Tabs from the store, whatever is in it: without those that are no good, and `null` when none is left. */
export function goodTabs(kept: unknown): Tabs | null {
  if (!isRecord(kept) || !Array.isArray(kept.all)) return null;
  const all: Tab[] = [];
  // They are counted anew, so that no two have the same number.
  const ids = new Map<unknown, number>();
  for (const one of kept.all as unknown[]) {
    const tab = goodTab(one, all.length + 1);
    if (!tab) continue;
    all.push(tab);
    if (isRecord(one)) ids.set(one.id, tab.id);
  }
  if (!all.length) return null;
  const active = ids.get(kept.active) ?? 1;
  const before = (Array.isArray(kept.used) ? kept.used : []).map((id) => ids.get(id)).filter((id) => id !== undefined && id !== active);
  return { all: pinnedFirst(all), active, used: [active, ...new Set(before as number[])], closed: [], nextId: all.length + 1 };
}
