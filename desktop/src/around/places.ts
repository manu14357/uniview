import type { MouseEvent } from 'react';
import type { Entry } from '../entry';
import { isRemote, lastName } from '../remote/address';
import type { Drive } from '../types';

/** The last piece of a path; of a root all that it has. */
export const nameOf = (path: string): string => (isRemote(path) ? lastName(path) : (path.split(/[\\/]/).filter(Boolean).pop() ?? path));

/** A folder of which only the path is known. */
export const folderEntry = (path: string, name = nameOf(path)): Entry => ({ name, path, isFolder: true, size: 0, modified: 0 });

/** From 0 to 1, or `null` for a drive that does not tell. */
export const freeShare = ({ total, free }: Drive): number | null => (total > 0 ? Math.min(Math.max(free / total, 0), 1) : null);

export type Room = 'enough' | 'little' | 'none';
export function roomOf(drive: Drive): Room {
  const share = freeShare(drive);
  return share === null || share >= 0.1 ? 'enough' : share >= 0.05 ? 'little' : 'none';
}

export const isOnNetwork = (path: string, drives: readonly Drive[]): boolean =>
  isRemote(path) || /^(\\\\|\/\/)/.test(path) || drives.some((drive) => drive.kind === 'network' && path.toLowerCase().startsWith(drive.path.toLowerCase()));

/** A click goes to a place; with Ctrl, or with the middle button, it opens in a new tab. */
export const openers = (path: string, onGo: (path: string, where?: 'tab') => void) => ({
  onClick: (event: MouseEvent) => onGo(path, event.ctrlKey || event.metaKey ? 'tab' : undefined),
  onAuxClick: (event: MouseEvent) => {
    if (event.button === 1) onGo(path, 'tab');
  },
  // The middle button starts to scroll otherwise.
  onMouseDown: (event: MouseEvent) => {
    if (event.button === 1) event.preventDefault();
  },
});
