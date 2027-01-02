import { api } from '../api';
import type { Entry } from '../entry';
import { canShow, isArchive } from '../kinds';
import { isRemote } from '../remote/address';
import { iconApi } from './api';
import { IS_MAC } from './kind';

/** More than these are not meant to be opened all at once. */
const MOST_FOLLOWED = 20;

/** Other kinds of shortcuts are only for the system. */
const leadsOn = ({ name, isFolder }: Entry) => !isFolder && /.\.lnk$/i.test(name);

/** On a Mac programs and some documents are folders with an ending. Only the system knows which ones. */
export const mayBePackage = ({ name, path, isFolder }: Entry, isMac = IS_MAC) => isMac && isFolder && /.\.[^.\s]+$/.test(name) && !isRemote(path);

/** Whether `followed` has to be asked what is to be opened. */
export const hasToBeFollowed = (entries: readonly Entry[], isMac = IS_MAC) => entries.length <= MOST_FOLLOWED && entries.some((entry) => leadsOn(entry) || mayBePackage(entry, isMac));

const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

async function follow(entry: Entry, opensInViewer: boolean, isMac: boolean): Promise<Entry> {
  if (mayBePackage(entry, isMac)) return (await iconApi.isPackage(entry.path).catch(() => false)) ? { ...entry, isFolder: false } : entry;
  const target = leadsOn(entry) ? await iconApi.target(entry.path).catch(() => null) : null;
  if (!target) return entry;
  const { path, isFolder } = target;
  const name = nameOf(path);
  if (isFolder || isArchive(name)) return { name, path, isFolder, size: 0, modified: 0 };
  // The shortcut can tell a program more than the path of a file.
  if (!opensInViewer || !canShow(name)) return entry;
  return api.fileEntry(path).catch(() => entry);
}

/**
 * What is to be opened: in place of shortcuts the folders and files they lead to, if UniView shows those. A folder that
 * is one thing for a Mac comes back as a file, which the system opens.
 */
export const followed = (entries: readonly Entry[], opensInViewer: boolean, isMac = IS_MAC) => Promise.all(entries.map((entry) => follow(entry, opensInViewer, isMac)));
