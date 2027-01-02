/**
 * Where a part may be now, given the path its assembly stored when it was
 * saved. Assemblies keep full paths from the computer that saved them
 * (`W:\Projects\job\bolt.ipt`), so once a project is copied, downloaded or
 * archived those paths are gone, but the parts are still next to the
 * assembly, often under a new root (`A:\Archive\Projects\job\bolt.ipt`).
 */

import { basename, dirname, join } from 'node:path';

/** The pieces of a stored path, whichever separator it used. */
export function pieces(path: string): string[] {
  return path.split(/[\\/]+/).filter(Boolean);
}

/** How far up from the assembly's folder, and how many stored folders down. */
const UP = 3;
const DOWN = 4;

/**
 * Places to try for a part next to an assembly in `folder`: its name in that
 * folder first, then the last folders of its stored path under that folder
 * and the folders above it (`Parts\bolt.ipt` for a project kept in folders).
 */
export function nearby(
  stored: string,
  folder: string,
): { place: string; base: string; kept: number }[] {
  const all = pieces(stored);
  const name = all.pop();
  if (!name) return [];
  const tried = new Set<string>();
  const places: { place: string; base: string; kept: number }[] = [];
  // A path that starts nowhere leads from the folder itself.
  if (all.length > 0 && !/^([\\/]|[a-z]:)/i.test(stored)) {
    const place = join(folder, ...all, name);
    tried.add(place.toLowerCase());
    places.push({ place, base: folder, kept: all.length });
  }
  for (let kept = 0; kept <= Math.min(DOWN, all.length); kept++) {
    let base = folder;
    for (let up = 0; up <= UP; up++) {
      const place = join(base, ...all.slice(all.length - kept), name);
      if (!tried.has(place.toLowerCase())) {
        tried.add(place.toLowerCase());
        places.push({ place, base, kept });
      }
      const parent = join(base, '..');
      if (parent === base) break;
      base = parent;
    }
  }
  return places;
}

/** An old root and the root it moved to, such as `W:` and `A:\Archive`. */
export type Move = { from: string; to: string };

/**
 * The move a found part shows: the stored folder (less the `kept` folders
 * matched below `base`) went to `base`. Folders both end in are taken off,
 * so `W:\Projects\job` found at `A:\Archive\Projects\job` is learnt as
 * `W:` to `A:\Archive`, which then holds for every other part of the project.
 */
export function moveOf(stored: string, base: string, kept: number): Move | null {
  const old = pieces(stored).slice(0, -1 - kept);
  if (!old.length) return null;
  let to = base;
  while (
    old.length > 1 &&
    old.at(-1)!.toLowerCase() === basename(to).toLowerCase() &&
    dirname(to) !== to
  ) {
    old.pop();
    to = dirname(to);
  }
  return { from: old.join('\\'), to };
}

/** The stored path under a learnt move, if it starts with its old root. */
export function moved(stored: string, move: Move): string | null {
  const old = pieces(move.from);
  const all = pieces(stored);
  if (all.length <= old.length) return null;
  for (let i = 0; i < old.length; i++)
    if (all[i].toLowerCase() !== old[i].toLowerCase()) return null;
  return join(move.to, ...all.slice(old.length));
}
