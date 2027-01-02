import { isRemote, stepsTo } from '../remote/address';

export interface Step {
  name: string;
  path: string;
}

/** The folders that lead to a path, the path itself as the last one. */
export function stepsOf(path: string, separator: string): Step[] {
  if (isRemote(path)) return stepsTo(path);
  const isShare = path.startsWith('\\\\');
  const pieces = path.split(separator).filter(Boolean);
  const start = isShare ? '\\\\' : path.startsWith('/') ? '/' : '';
  const all = pieces.map((name, i) => ({ name, path: start + pieces.slice(0, i + 1).join(separator) + (i === 0 && !start ? separator : '') }));
  // A share is a server and a name: the server alone is no folder.
  if (isShare && all.length > 1) return [{ name: `\\\\${pieces[0]}\\${pieces[1]}`, path: all[1].path }, ...all.slice(2)];
  return start === '/' ? [{ name: '/', path: '/' }, ...all] : all;
}

/**
 * Which steps are left out when there is not room for all: the ones from the first number up to the second.
 * The last one always stays, then the first one, and then those nearest to the last.
 */
export function leftOut(widths: readonly number[], room: number, mark: number): [from: number, to: number] {
  const all = widths.reduce((sum, width) => sum + width, 0);
  if (all <= room || widths.length < 3) return [0, 0];
  let free = room - widths[widths.length - 1] - mark;
  const from = widths[0] <= free ? 1 : 0;
  if (from) free -= widths[0];
  let to = widths.length - 1;
  while (to > from && widths[to - 1] <= free) free -= widths[--to];
  return [from, to];
}

const isWhole = (path: string) => /^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+[\\/]|\/(?!\/))/i.test(path);

/** What is typed, as the folder that is complete and the beginning of a name in it. `null` while there is no such folder. */
export function typedPieces(typed: string, separator: string): { folder: string; begun: string } | null {
  // A server is not asked for each letter.
  if (isRemote(typed.trim())) return null;
  const text = typed.replace(/^\s*"?/, '');
  const path = separator === '\\' ? text.replace(/\//g, '\\') : text;
  if (!isWhole(path)) return null;
  const cut = path.lastIndexOf(separator) + 1;
  const folder = path.slice(0, cut);
  // Only the root of a drive ends with a separator.
  const isRoot = folder === separator || /^[a-z]:\\$/i.test(folder);
  return { folder: isRoot ? folder : folder.slice(0, -1), begun: path.slice(cut) };
}

/** A path as it is meant: without the quotes that it is copied with. */
export const cleaned = (typed: string) => typed.trim().replace(/^"|"$/g, '');

const plain = (path: string) => path.replace(/(.)[\\/]+$/, '$1').toLowerCase();

/** Whether two paths are of the same place, however their letters and their ends are written. */
export const isSamePlace = (a: string, b: string) => plain(a) === plain(b);

/** The entry of `folder` that leads to `path`, which is somewhere below it, or `null`. */
export function childToward(folder: string, path: string, separator: string): string | null {
  if (isRemote(folder)) separator = '/';
  const start = folder.endsWith(separator) ? folder : folder + separator;
  if (!path.toLowerCase().startsWith(start.toLowerCase())) return null;
  const end = path.indexOf(separator, start.length);
  const child = end < 0 ? path : path.slice(0, end);
  return child.length > start.length ? child : null;
}
