import type { Entry } from './entry';
import { folderAbove, isRemote } from './remote/address';

/** The folder that a file is in. Only the root of a drive ends with a separator. */
export function folderOf({ path, name }: Entry): string {
  if (isRemote(path)) return folderAbove(path);
  const folder = path.slice(0, -name.length);
  return /^([a-z]:)?[\\/]$/i.test(folder) ? folder : folder.replace(/[\\/]$/, '');
}

/** The same folder, however its path is written. */
export function isSamePlace(a: string | null, b: string | null): boolean {
  const plain = (path: string | null) => path?.replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
  return plain(a) === plain(b);
}

/** Whether one of two folders is somewhere in the other. */
export function isOnTheWay(a: string, b: string): boolean {
  const [short, long] = [a, b].map((path) => `${path.replace(/[\\/]+$/, '').toLowerCase()}/`.replace(/\\/g, '/')).sort((one, other) => one.length - other.length);
  return long.startsWith(short);
}
