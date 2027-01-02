import { nameOf } from '../around/places';
import type { Entry } from '../entry';
import { formatSize, plural } from '../state/formats';
import { movedPath } from '../tags/tags';

/** More than these are a folder of their own. */
export const MOST_IN_BASKET = 2000;
/** What `data-drop` of the basket is, and so what comes back as the target of a drop. */
export const BASKET_DROP = 'basket:';

const keyOf = (path: string) => path.toLowerCase();

/** Only what the list shows. */
const slim = ({ name, path, isFolder, size, modified }: Entry): Entry => ({ name, path, isFolder, size, modified });

/** With more in it, each only once. When it is full, the rest stays out. */
export function addTo(now: readonly Entry[], more: readonly Entry[]): readonly Entry[] {
  const there = new Set(now.map(({ path }) => keyOf(path)));
  const fresh: Entry[] = [];
  for (const entry of more) {
    if (now.length + fresh.length >= MOST_IN_BASKET) break;
    const key = keyOf(entry.path);
    if (there.has(key)) continue;
    there.add(key);
    fresh.push(slim(entry));
  }
  return fresh.length ? [...now, ...fresh] : now;
}

export function takeFrom(now: readonly Entry[], paths: readonly string[]): readonly Entry[] {
  const gone = new Set(paths.map(keyOf));
  const rest = now.filter(({ path }) => !gone.has(keyOf(path)));
  return rest.length === now.length ? now : rest;
}

/** After a file, or a folder above it, got another name or place. */
export function movedIn(now: readonly Entry[], from: string, to: string): readonly Entry[] {
  let isChanged = false;
  const next = now.map((entry) => {
    const path = movedPath(entry.path, from, to);
    if (path === null) return entry;
    isChanged = true;
    return { ...entry, path, name: nameOf(path) };
  });
  return isChanged ? next : now;
}

/** The entries from the store, whatever is in it. */
export function goodBasket(kept: unknown): readonly Entry[] {
  if (!Array.isArray(kept)) return [];
  const isGood = (entry: Partial<Entry> | null): entry is Entry => typeof entry?.name === 'string' && typeof entry.path === 'string' && entry.path !== '' && typeof entry.isFolder === 'boolean' && Number.isFinite(entry.size) && Number.isFinite(entry.modified);
  return addTo([], kept.filter(isGood));
}

/** `3 folders, 12 files · 340 MB`. What is in the folders is not counted. */
export function aboutBasket(entries: readonly Entry[]): string {
  const folders = entries.filter(({ isFolder }) => isFolder).length;
  const files = entries.length - folders;
  const size = entries.reduce((sum, entry) => sum + (entry.isFolder ? 0 : entry.size), 0);
  const count = [folders && plural(folders, 'folder'), files && plural(files, 'file')].filter(Boolean).join(', ');
  return files ? `${count} · ${formatSize(size)}` : count || 'Empty';
}
