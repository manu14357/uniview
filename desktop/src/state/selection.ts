import type { Entry } from '../entry';
import { kindOf } from '../kinds';

export interface Selection {
  paths: ReadonlySet<string>;
  /** Where a range begins. */
  anchor: string | null;
  /** The one that the arrow keys go on from. */
  at: string | null;
}

export const NOTHING: Selection = { paths: new Set(), anchor: null, at: null };

const only = (path: string): Selection => ({ paths: new Set([path]), anchor: path, at: path });

/** A click (`only`), one with Ctrl (`toggle`) or one with Shift (`range`) on an entry. */
export function select(now: Selection, path: string, how: 'only' | 'toggle' | 'range', order: readonly Entry[]): Selection {
  if (how === 'toggle') {
    const paths = new Set(now.paths);
    if (!paths.delete(path)) paths.add(path);
    return { paths, anchor: path, at: path };
  }
  if (how === 'only' || now.anchor === null) return only(path);
  const from = order.findIndex((entry) => entry.path === now.anchor);
  const to = order.findIndex((entry) => entry.path === path);
  if (from < 0 || to < 0) return only(path);
  const range = order.slice(Math.min(from, to), Math.max(from, to) + 1);
  return { paths: new Set(range.map((entry) => entry.path)), anchor: now.anchor, at: path };
}

export function selectAll(order: readonly Entry[]): Selection {
  const first = order[0]?.path ?? null;
  return { paths: new Set(order.map(({ path }) => path)), anchor: first, at: first };
}

/** Those that are not selected now, and not the others. */
export function selectOthers(now: Selection, order: readonly Entry[]): Selection {
  return { ...now, paths: new Set(order.filter(({ path }) => !now.paths.has(path)).map(({ path }) => path)) };
}

const kindName = ({ name, isFolder }: Entry) => (isFolder ? '/' : kindOf(name).label);

export function selectSameKind(now: Selection, order: readonly Entry[]): Selection {
  const kinds = new Set(order.filter(({ path }) => now.paths.has(path)).map(kindName));
  return { ...now, paths: new Set(order.filter((entry) => kinds.has(kindName(entry))).map(({ path }) => path)) };
}

/** What a box drawn with the pointer touches. `before`: what was selected when it was begun. */
export function selectBox(before: Selection, paths: readonly string[], isAdding: boolean): Selection {
  const kept = isAdding ? before : NOTHING;
  return { paths: new Set([...kept.paths, ...paths]), anchor: paths[0] ?? kept.anchor, at: paths.at(-1) ?? kept.at };
}

/** Without what is gone from the folder. The same object if all of it is there. */
export function stillThere(now: Selection, order: readonly Entry[]): Selection {
  if (!now.paths.size && now.anchor === null && now.at === null) return now;
  const paths = new Set<string>();
  let hasAnchor = false;
  let hasAt = false;
  for (const { path } of order) {
    if (now.paths.has(path)) paths.add(path);
    if (path === now.anchor) hasAnchor = true;
    if (path === now.at) hasAt = true;
  }
  const anchor = hasAnchor ? now.anchor : null;
  const at = hasAt ? now.at : null;
  return paths.size === now.paths.size && anchor === now.anchor && at === now.at ? now : { paths, anchor, at };
}
