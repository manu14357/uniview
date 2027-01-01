import { invoke } from '@tauri-apps/api/core';

/** A file or folder and the room that it takes, as src-tauri/src/usage.rs gives it. */
export interface UsageNode {
  name: string;
  /** Empty for the one that stands for all smaller ones together. */
  path: string;
  /** With all that is inside, however deep. */
  size: number;
  files: number;
  folders: number;
  /** Folders inside that could not be read: they are not in the sums. */
  unread: number;
  modified: number;
  isFolder: boolean;
  /** The largest first. Empty also where it was not asked for so many levels. */
  children: UsageNode[];
}

/** The event `usage`: how far the counting is. */
export interface UsageProgress {
  id: number;
  files: number;
  size: number;
  current: string;
}

export const usageApi = {
  /** Counts a folder, and gives what is in it for so many levels. Each call has a number of its own. */
  diskUsage: (id: number, path: string, depth: number) => invoke<UsageNode>('disk_usage', { id, path, depth }),
  stopUsage: (id: number) => invoke<void>('stop_usage', { id }),
};
