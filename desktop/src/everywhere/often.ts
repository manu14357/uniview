import type { Entry } from '../entry';

/** What was opened with the search, and for which letters. */
export interface Used {
  name: string;
  path: string;
  isFolder: boolean;
  isProgram: boolean;
  /** How often it was opened after these letters. */
  letters: Record<string, number>;
  /** In milliseconds since 1970. */
  last: number;
}

const MOST_KEPT = 300;
const MOST_LETTERS = 20;

const plain = (text: string) => text.trim().toLowerCase().replace(/\s+/g, ' ');

/** Notes that something was opened. The one used last comes first. */
export function withUse(used: readonly Used[], { name, path, isFolder }: Entry, isProgram: boolean, text: string, now: number): Used[] {
  const before = used.find((one) => one.path === path);
  const key = plain(text);
  const { [key]: count = 0, ...others } = before?.letters ?? {};
  // Those typed last come first, and the oldest ones go.
  const letters = Object.fromEntries([[key, count + 1], ...Object.entries(others)].slice(0, MOST_LETTERS));
  return [{ name, path, isFolder, isProgram, letters, last: now }, ...used.filter((one) => one.path !== path)].slice(0, MOST_KEPT);
}

/** How well it fits to what is typed. Each letter counts while it is typed, and also after those that were enough before. */
function fitOf({ name, letters }: Used, key: string): number {
  const words = key.split(' ').filter(Boolean);
  const isNamed = words.every((word) => name.toLowerCase().includes(word));
  return Object.entries(letters).reduce((sum, [typed, count]) => {
    if (typed === key) return sum + 3 * count;
    if (typed.startsWith(key)) return sum + count;
    return typed && key.startsWith(typed) && isNamed ? sum + count : sum;
  }, 0);
}

/** What was opened most often for these letters, the best first. Without letters, what is opened most often at all. */
export function usedFor(used: readonly Used[], text: string, most: number): Used[] {
  const key = plain(text);
  return used
    .map((one) => ({ one, fit: fitOf(one, key) }))
    .filter(({ fit }) => fit > 0)
    .sort((a, b) => b.fit - a.fit || b.one.last - a.one.last)
    .slice(0, most)
    .map(({ one }) => one);
}

const isUsed = (one: unknown): one is Used => {
  const { name, path, letters, last } = (one ?? {}) as Partial<Used>;
  return typeof name === 'string' && typeof path === 'string' && typeof last === 'number' && typeof letters === 'object' && letters !== null && Object.values(letters).every((count) => typeof count === 'number');
};

const NAME = 'finder-used';

export function readUsed(): Used[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(NAME) ?? '[]');
    return Array.isArray(kept) ? kept.filter(isUsed) : [];
  } catch {
    return [];
  }
}

export const keepUsed = (used: readonly Used[]) => localStorage.setItem(NAME, JSON.stringify(used));
