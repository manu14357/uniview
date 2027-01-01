import type { Entry } from '../entry';
import { kindOf, type Group } from '../kinds';
import { childToward, isSamePlace } from '../pane/crumbs';
import type { UsageNode } from './api';

export const separatorOf = (path: string) => (path.includes('\\') ? '\\' : '/');

/** The one that stands for all that are too small to be listed. */
export const isRest = ({ path }: UsageNode) => path === '';

export const labelOf = (node: UsageNode) => (isRest(node) ? 'Smaller files and folders' : node.name);

export const entryOf = ({ name, path, isFolder, size, modified }: UsageNode): Entry => ({ name, path, isFolder, size: isFolder ? 0 : size, modified });

export const groupOf = (node: UsageNode): Group | 'folder' => (node.isFolder || isRest(node) ? 'folder' : kindOf(node.name).group);

/** From 0 to 1. */
export const shareOf = (node: UsageNode, all: UsageNode) => (all.size > 0 ? node.size / all.size : 0);

/** `34 %`, `0.4 %`, `under 0.1 %` */
export function formatShare(share: number): string {
  const percent = share * 100;
  if (percent > 0 && percent < 0.1) return 'under 0.1 %';
  return `${percent > 0 && percent < 9.95 ? percent.toFixed(1) : Math.round(percent)} %`;
}

/** The folders from the first one down to a path, or `null` when that is not in it. */
export function trailOf(root: UsageNode, path: string): UsageNode[] | null {
  const separator = separatorOf(root.path);
  const trail = [root];
  let now = root;
  while (!isSamePlace(now.path, path)) {
    const next = childToward(now.path, path, separator);
    const child = next === null ? undefined : now.children.find((one) => one.isFolder && isSamePlace(one.path, next));
    if (!child) return null;
    trail.push(child);
    now = child;
  }
  return trail;
}

const isLoaded = ({ isFolder, children, files, folders, unread }: UsageNode) => !isFolder || children.length > 0 || files + folders + unread === 0;

/** Whether there is enough to draw a folder: what is in it, and what is in the folders there. */
export const isComplete = (folder: UsageNode) => isLoaded(folder) && folder.children.every(isLoaded);

/** The same tree with something else at a path, or without it. All folders above it have the right sums again. */
export function replaced(folder: UsageNode, path: string, given: UsageNode | null): UsageNode {
  const separator = separatorOf(path);
  const at = folder.children.findIndex((child) => !isRest(child) && (isSamePlace(child.path, path) || (child.isFolder && childToward(child.path, path, separator) !== null)));
  if (at < 0) return folder;
  const before = folder.children[at];
  const after = isSamePlace(before.path, path) ? given : replaced(before, path, given);
  if (after === before) return folder;
  const children = folder.children.filter((_, i) => i !== at);
  if (after) {
    // The rest stays the last one, however large it is.
    const place = children.findIndex((child) => isRest(child) || child.size < after.size);
    children.splice(place < 0 ? children.length : place, 0, after);
  }
  const sum = (key: 'size' | 'files' | 'folders' | 'unread') => Math.max(folder[key] - before[key] + (after?.[key] ?? 0), 0);
  return { ...folder, children, size: sum('size'), files: sum('files'), folders: Math.max(sum('folders') - (!after && before.isFolder ? 1 : 0), 0), unread: sum('unread') };
}
