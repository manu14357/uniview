import type { Entry } from '../entry';
import { lookOf } from '../look/what';

type Named = Pick<Entry, 'name' | 'isFolder'>;

export const IS_MAC = typeof navigator !== 'undefined' && navigator.userAgent.includes('Mac');

/** Each of these has an icon of its own. Of `.ico` there is a picture. */
const OWN = /.\.(exe|lnk|url|msc|cpl|scr|appref-ms)$/i;
/** On a Mac programs are folders. */
const OWN_ON_MAC = /.\.(app|prefpane)$/i;
const SHORTCUT = /.(\.(?:lnk|url|appref-ms))$/i;

/** Where the icon of the system comes from: the file itself, or its kind. `null` for what UniView has a sign of its own for. */
export function iconOf(entry: Named, isMac = IS_MAC): 'own' | 'kind' | null {
  if (isMac ? entry.isFolder && OWN_ON_MAC.test(entry.name) : !entry.isFolder && OWN.test(entry.name)) return 'own';
  return lookOf(entry) === 'facts' ? 'kind' : null;
}

export const isShortcut = ({ name, isFolder }: Named) => !isFolder && SHORTCUT.test(name);

/** The ending that is never shown, as in the rest of the system: with it a shortcut would look like another file. */
export const unseenEnding = (entry: Named) => (isShortcut(entry) ? SHORTCUT.exec(entry.name)![1] : '');

/** The name as it is shown. */
export const plainName = (entry: Named) => entry.name.slice(0, entry.name.length - unseenEnding(entry).length);

/** What UniView can do nothing with is paler. Programs and shortcuts are there to be opened. */
export const isPale = (entry: Named) => lookOf(entry) === 'facts' && iconOf(entry) !== 'own';
