import type { Entry } from './entry';

/** The folder that a file is in. Only the root of a drive ends with a separator. */
export function folderOf({ path, name }: Entry): string {
  const folder = path.slice(0, -name.length);
  return /^([a-z]:)?[\\/]$/i.test(folder) ? folder : folder.replace(/[\\/]$/, '');
}
