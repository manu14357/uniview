import { api } from '../api';
import type { Entry } from '../entry';
import { canShow, isArchive } from '../kinds';
import { iconApi } from './api';

/** More than these are not meant to be opened all at once. */
const MOST_FOLLOWED = 20;

/** Other kinds of shortcuts are only for the system. */
const leadsOn = ({ name, isFolder }: Entry) => !isFolder && /.\.lnk$/i.test(name);

export const hasShortcut = (entries: readonly Entry[]) => entries.length <= MOST_FOLLOWED && entries.some(leadsOn);

const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

async function follow(entry: Entry, opensInViewer: boolean): Promise<Entry> {
  const target = leadsOn(entry) ? await iconApi.target(entry.path).catch(() => null) : null;
  if (!target) return entry;
  const { path, isFolder } = target;
  const name = nameOf(path);
  if (isFolder || isArchive(name)) return { name, path, isFolder, size: 0, modified: 0 };
  // The shortcut can tell a program more than the path of a file.
  if (!opensInViewer || !canShow(name)) return entry;
  return api.fileEntry(path).catch(() => entry);
}

/** What is to be opened: in place of shortcuts the folders and files they lead to, if UniView shows those. */
export const followed = (entries: readonly Entry[], opensInViewer: boolean) => Promise.all(entries.map((entry) => follow(entry, opensInViewer)));
