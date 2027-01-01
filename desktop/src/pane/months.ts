import type { Entry } from '../entry';
import { kindOf } from '../kinds';
import { arrange, type Section } from '../state/order';
import type { Settings } from '../state/settings';
import type { FolderSize, ViewState } from '../types';

/** Folders are cards above the pictures, whatever the settings say about their order. */
export const FOLDERS = 'folders';

/** What the wall of pictures has room for. */
export const isOnWall = ({ name, isFolder }: Pick<Entry, 'name' | 'isFolder'>) => isFolder || /^(image|video)$/.test(kindOf(name).group);

const month = new Intl.DateTimeFormat('en', { month: 'long', year: 'numeric' });

/** Pictures by the month they were changed in, in the order that they have. */
function byMonth(entries: readonly Entry[]): Section[] {
  const sections = new Map<number, Section>();
  for (const entry of entries) {
    const date = new Date(entry.modified);
    const key = entry.modified ? date.getFullYear() * 12 + date.getMonth() : 0;
    const section = sections.get(key);
    if (section) section.entries.push(entry);
    else sections.set(key, { key: `month-${key}`, label: key ? month.format(date) : 'No date', entries: [entry] });
  }
  return [...sections].sort(([a], [b]) => b - a).map(([, section]) => section);
}

/** The sections of the wall: folders, and below them the pictures and videos. */
export function arrangeWall(entries: Entry[], view: ViewState, settings: Settings, sizes?: ReadonlyMap<string, FolderSize>): Section[] {
  const isByMonth = view.group === 'modified';
  // The viewer does not know videos, and they are wanted here all the same.
  const all = { ...settings, showsOthers: true };
  const folders = arrange(entries.filter(({ isFolder }) => isFolder), { ...view, group: 'none' }, all, sizes)[0].entries;
  const files = arrange(entries.filter((entry) => !entry.isFolder && isOnWall(entry)), isByMonth ? { ...view, group: 'none' } : view, all, sizes);
  let sections = files;
  if (isByMonth) {
    sections = byMonth(files[0].entries);
    if (view.sort === 'modified' && view.isReversed) sections.reverse();
  }
  return [...(folders.length ? [{ key: FOLDERS, label: view.group === 'none' ? '' : 'Folders', entries: folders }] : []), ...sections.filter((section) => section.entries.length)];
}
