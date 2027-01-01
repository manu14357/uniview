import { invoke } from '@tauri-apps/api/core';
import type { Entry } from '../entry';
import type { SearchQuery } from '../types';

/** What the index has, as src-tauri/src/names gives it. The event `find-state` brings a new one. */
export interface FindState {
  names: number;
  folders: number;
  /** All disks were read to their end at least once. */
  isReady: boolean;
  isWalking: boolean;
  /** When the names were the same as on the disks: in milliseconds since 1970, or 0. */
  updated: number;
  /** What it takes in memory. */
  bytes: number;
  isOn: boolean;
}

export interface Found {
  id: number;
  /** The best first. Those without a time were not looked at yet: the disk was too slow. */
  entries: Entry[];
  /** How many fit in all. */
  found: number;
  /** There are more than were counted. */
  isCut: boolean;
  /** A newer search ended this one. */
  isStopped: boolean;
  ms: number;
  /** How many names there are. */
  all: number;
  isReady: boolean;
  isWalking: boolean;
}

export const findApi = {
  /** Finds files by their names on all disks of this computer. It ends the search before it. */
  find: (id: number, query: SearchQuery, most: number) => invoke<Found>('find_everywhere', { id, query, most }),
  state: () => invoke<FindState>('find_state'),
  /** Off, nothing of the index stays on this computer. */
  set: (isOn: boolean) => invoke<FindState>('find_set', { isOn }),
  /** Reads all disks again. */
  again: () => invoke<void>('find_again'),
};
