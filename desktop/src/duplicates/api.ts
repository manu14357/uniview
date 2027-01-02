import { invoke } from '@tauri-apps/api/core';

/** One of several files with the same content, as src-tauri/src/duplicates.rs gives it. */
export interface Twin {
  path: string;
  name: string;
  modified: number;
  created: number;
  /** The same file is in other places too, and keeps its room without this name of it. */
  hasOtherNames: boolean;
}

export interface Twins {
  /** Of each of them, in bytes. */
  size: number;
  files: Twin[];
}

export interface Duplicates {
  /** The ones that take the most room first. */
  groups: Twins[];
  /** How many files were compared. */
  files: number;
  /** Left out: only in the cloud, not to be read, and changed in the meantime. */
  online: number;
  unread: number;
  changed: number;
  isCut: boolean;
  ms: number;
}

/** The event `duplicates`: how far it is. */
export interface DuplicatesProgress {
  id: number;
  step: 'looking' | 'comparing' | 'reading' | 'checking';
  files: number;
  /** 0 while it is not known. */
  allFiles: number;
  bytes: number;
  allBytes: number;
  current: string;
}

/** A file that stays, and its copies that are to go. */
export interface KeepSet {
  keep: string;
  copies: string[];
}

export const duplicatesApi = {
  /** Files of at least so many bytes with the same content, below some folders. Each call has a number of its own. */
  find: (id: number, paths: string[], least: number, showsHidden: boolean) => invoke<Duplicates>('find_duplicates', { id, paths, least, showsHidden }),
  /** Ends a search or a check. */
  stop: (id: number) => invoke<void>('stop_duplicates', { id }),
  /** Compares copies byte by byte with the file that stays. Only those in `same` may go. */
  check: (id: number, sets: KeepSet[]) => invoke<{ same: string[]; other: string[] }>('check_duplicates', { id, sets }),
  goneFiles: (paths: string[]) => invoke<string[]>('gone_files', { paths }),
};
