import type { ReactNode } from 'react';
import type { Entry } from './entry';
import type { Settings } from './state/settings';
import type { Action, Drive, History, Job, Listing, PaneState, Point, SpeedResult, ViewState } from './types';

/** What the parts of the window are given. Each is described where it is used. */

export type ChangeSettings = (change: Partial<Settings>) => void;

/** One side of a folder tab: src/pane/FolderPane.tsx. */
export interface FolderPaneProps {
  /** Tells it apart from all other panes. */
  id: string;
  path: string;
  separator: string;
  theme: 'light' | 'dark';
  settings: Settings;
  onSettings: ChangeSettings;
  view: ViewState;
  onView: (change: Partial<ViewState>) => void;
  history: Pick<PaneState, 'back' | 'forward'>;
  onBack: () => void;
  onForward: () => void;
  onGo: (path: string) => void;
  /** What was typed for the address and ended with Enter: a place, or a program to start in the folder. */
  onAddress: (text: string) => void;
  onOpen: (entries: Entry[], siblings: Entry[], where?: 'tab' | 'pane') => void;
  /** Used last, and the one that keys go to. */
  isActive: boolean;
  onActive: () => void;
  isPinned: boolean;
  onPin: () => void;
  /** To select when they are there: after something was made, pasted or renamed. */
  wanted: readonly string[];
  /** What is selected, and what is in the folder, for the commands and the preview. */
  onSelection: (selected: Entry[], listing: Listing | null) => void;
  /** Counts up when the folder is to be read again. */
  turn: number;
  /** The one whose name is being changed. */
  renaming: string | null;
  onRename: (entry: Entry, name: string) => void;
  onRenameEnd: () => void;
  /** Cut files look paler. */
  cut: ReadonlySet<string>;
  /** For what is selected, or for the folder when nothing is. */
  actions: readonly Action[];
  onMenu: (at: Point, entry: Entry | null) => void;
  onProblem: (cause: unknown) => void;
  /** Files of this window or of another program are above it: where they would go. */
  dropTarget: string | null;
}

/** What the commands of the window ask a pane to do: `FolderPane` is a `forwardRef` with this. */
export interface FolderPaneHandle {
  /** What is selected right now: `onSelection` tells it a moment later. */
  seen: () => { selected: Entry[]; listing: Listing | null };
  focus: () => void;
  /** All, none, those that are not selected now, or those of the same kind as the selected ones. */
  select: (which: 'all' | 'none' | 'others' | 'same-kind') => void;
  /** Goes to the field for the search, or for the address. */
  search: () => void;
  typeAddress: () => void;
  /** Counts what is in the selected folders, or in all of them. */
  measure: () => void;
}

/** src/around/Sidebar.tsx */
export interface SidebarProps {
  places: { name: string; path: string; kind: string }[];
  drives: Drive[];
  pinned: string[];
  recent: Entry[];
  /** The folder of the pane that is used; `null` for Home. */
  path: string | null;
  isHome: boolean;
  settings: Settings;
  onSettings: ChangeSettings;
  dropTarget: string | null;
  onHome: () => void;
  onGo: (path: string, where?: 'tab') => void;
  onPinned: (pinned: string[]) => void;
  onRecent: (entry: Entry) => void;
  onOpenFiles: () => void;
  onShowSettings: () => void;
  onMenu: (at: Point, path: string) => void;
  /** Below the places: the colour tags that are in use. */
  more?: ReactNode;
  /** The servers, and how to add one. */
  servers?: { list: ReactNode; onAdd: () => void };
  /** The saved groups of tabs, if there are some. */
  groups?: ReactNode;
}

/** src/around/Home.tsx */
export interface HomeProps {
  places: SidebarProps['places'];
  drives: Drive[];
  pinned: string[];
  recent: Entry[];
  theme: 'light' | 'dark';
  settings: Settings;
  onGo: (path: string, where?: 'tab') => void;
  onOpen: (entry: Entry) => void;
  onOpenFiles: () => void;
  onOpenFolder: () => void;
  onForgetRecent: () => void;
  onMenu: (at: Point, entry: Entry | null) => void;
  dropTarget: string | null;
  onProblem: (cause: unknown) => void;
  /** The saved groups of tabs, if there are some. */
  groups?: ReactNode;
}

/** src/around/Menu.tsx: closes itself after a choice, a click elsewhere or Escape. */
export interface MenuProps {
  at: Point;
  actions: readonly Action[];
  onClose: () => void;
}

/** src/around/Palette.tsx: all commands, and places to go to, found by a few letters. */
export interface PaletteProps {
  actions: readonly Action[];
  places: { name: string; path: string }[];
  onGo: (path: string) => void;
  onClose: () => void;
}

/** src/around/JobsPanel.tsx: what is copied, moved and deleted, in the corner of the window. */
export interface JobsPanelProps {
  jobs: readonly Job[];
  onControl: (id: number, what: 'pause' | 'resume' | 'cancel') => void;
  onAnswer: (id: number, choice: 'replace' | 'skip' | 'both' | 'cancel', isForAll: boolean) => void;
  /** Takes a finished one out of the list. */
  onForget: (id: number) => void;
  onShow: (job: Job) => void;
}

/** src/around/QuickLook.tsx: the selected file large, over the window, with all that the viewer can do. */
export interface QuickLookProps {
  entry: Entry;
  siblings: Entry[];
  theme: 'light' | 'dark';
  onStep: (entry: Entry) => void;
  onOpen: (entry: Entry) => void;
  onClose: () => void;
}

/** src/around/dialogs.tsx */
export interface AskProps {
  title: string;
  text: ReactNode;
  /** Names of what it is about; the first few are shown. */
  names?: string[];
  confirm: string;
  isDanger?: boolean;
  /** A box to tick, such as “Do not ask again”. */
  option?: string;
  onDone: (isConfirmed: boolean, isTicked: boolean) => void;
}
export interface NameProps {
  title: string;
  label: string;
  /** Selected up to its ending. */
  first: string;
  confirm: string;
  /** Names that are taken. */
  taken: readonly string[];
  onDone: (name: string | null) => void;
}
export interface RenameManyProps {
  entries: Entry[];
  /** All names in the folder. */
  taken: readonly string[];
  onDone: (names: { path: string; name: string }[] | null) => void;
}

/** src/settings/SettingsPage.tsx */
export interface SettingsPageProps {
  settings: Settings;
  onSettings: ChangeSettings;
  isMac: boolean;
  version: string;
  /** All commands that can have a shortcut. */
  commands: readonly { id: string; label: string; keys: string; usual: string }[];
  hasRecent: boolean;
  onForgetRecent: () => void;
  onForgetViews: () => void;
  onCheck: () => Promise<boolean>;
  onPickFolder: () => Promise<string | null>;
  onProblem: (text: string) => void;
  onClose: () => void;
}

export type { History, SpeedResult };
