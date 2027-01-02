import type { ReactNode } from 'react';
import type { Entry } from './entry';

// ── What is in a folder ────────────────────────────────────────────────────

export type View = 'details' | 'grid' | 'list' | 'columns' | 'photos';
export type SortKey = 'name' | 'modified' | 'created' | 'kind' | 'size';
export type GroupKey = 'none' | 'kind' | 'modified' | 'size' | 'name';
export type GridSize = 'small' | 'medium' | 'large' | 'huge';

/** How a folder is shown. Kept for each folder if the user wants that. */
export interface ViewState {
  view: View;
  sort: SortKey;
  isReversed: boolean;
  /** What counts where the first one is the same. Without it, the names do. */
  then?: { sort: SortKey; isReversed: boolean };
  group: GroupKey;
  gridSize: GridSize;
}

export interface Listing {
  path: string;
  parent: string | null;
  /** In the order of their names, folders and files together. */
  entries: Entry[];
  /** There are more than these. */
  isCut: boolean;
  /** Inside of an archive nothing can be changed. */
  isArchive: boolean;
  /** Of a search: more of them are still looked for, and the event `search-more` tells when they are there. */
  isPartial?: boolean;
  /** How long reading took, and until it was ready for the page, in milliseconds. */
  readMs: number;
  totalMs: number;
}

export interface SearchQuery {
  /** Words that are all in the name; `*` and `?` stand for any letters. */
  words: string;
  /** Endings without a dot. Empty for all. */
  extensions: string[];
  isFoldersOnly?: boolean;
  minSize?: number;
  maxSize?: number;
  /** Changed since, and until, in milliseconds since 1970. */
  since?: number;
  until?: number;
}

/** What is in a folder and all below it. */
export interface FolderSize {
  path: string;
  size: number;
  files: number;
  folders: number;
  /** False while it is still counted. */
  isDone: boolean;
}

// ── Places ─────────────────────────────────────────────────────────────────

export type DriveKind = 'disk' | 'removable' | 'network' | 'phone';
export interface Drive {
  name: string;
  path: string;
  kind: DriveKind;
  total: number;
  free: number;
  /** What is deleted here can be taken back from the Recycle Bin. */
  hasBin: boolean;
}

// ── Work on files ──────────────────────────────────────────────────────────

export type JobKind = 'copy' | 'move' | 'trash' | 'delete' | 'extract' | 'pack' | 'tidy';
export type Conflict = 'ask' | 'replace' | 'skip' | 'both';

export interface JobRequest {
  kind: JobKind;
  sources: string[];
  /** The folder to copy, move or extract to; for `pack` the archive to make. */
  target?: string;
  conflict: Conflict;
  /** Reads each copy again and compares it. */
  verify: boolean;
}

/** Two files of the same name. */
export interface JobQuestion {
  from: { path: string; size: number; modified: number };
  to: { path: string; size: number; modified: number };
}

export interface Job {
  id: number;
  kind: JobKind;
  state: 'counting' | 'running' | 'paused' | 'asking' | 'done' | 'failed' | 'cancelled';
  /** The folder that the files go to, or come from. */
  place: string;
  /** What is worked on right now. */
  current: string;
  files: number;
  allFiles: number;
  bytes: number;
  allBytes: number;
  /** Bytes in a second, of late. */
  speed: number;
  /** Since it was started, without the time it was paused. */
  ms: number;
  question: JobQuestion | null;
  /** What could not be done. */
  problems: { path: string; reason: string }[];
  /** What was made, to select it. */
  made: string[];
  skipped: number;
  /** There is no way back from it. */
  isFinal?: boolean;
}

/** What can be undone and redone, in words such as `Rename “a.stp”`. */
export interface History {
  undo: string | null;
  redo: string | null;
}

// ── Tabs ───────────────────────────────────────────────────────────────────

/** One side of a tab. `null` is the page Home. */
export interface PaneState {
  path: string | null;
  back: (string | null)[];
  forward: (string | null)[];
}

export interface FolderTab {
  id: number;
  kind: 'folder';
  panes: PaneState[];
  /** Which of its panes is used. */
  active: number;
  isPinned: boolean;
}

export interface FileTab {
  id: number;
  kind: 'file';
  entry: Entry;
  /** The files it was opened from, to go to the next one. */
  others: Entry[];
  isPinned: boolean;
}

export type Tab = FolderTab | FileTab;

// ── Commands ───────────────────────────────────────────────────────────────

/** Something the user can do, in a menu, in a toolbar and in the list of all commands. */
export interface Action {
  id: string;
  label: string;
  icon?: ReactNode;
  /** As it is shown, such as `Ctrl+C`. */
  keys?: string;
  isOff?: boolean;
  /** For a switch: whether it is on. */
  isOn?: boolean;
  isDanger?: boolean;
  /** A line above it in menus. */
  startsGroup?: boolean;
  more?: Action[];
  run: () => void;
}

export interface Point {
  x: number;
  y: number;
}

// ── Speed ──────────────────────────────────────────────────────────────────

export interface SpeedResult {
  name: string;
  /** How many files it was done with. */
  files: number;
  ms: number;
}
