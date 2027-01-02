import { Channel, invoke } from '@tauri-apps/api/core';
import type { Entry } from './entry';
import { unpack } from './state/listing';
import type { Drive, FolderSize, History, JobRequest, Listing, SearchQuery, SpeedResult } from './types';

export type { Entry };

export type PlaceKind = 'home' | 'desktop' | 'sharedDesktop' | 'cloud' | 'documents' | 'downloads' | 'pictures' | 'disk' | 'removable' | 'network';

export interface Place {
  name: string;
  path: string;
  kind: PlaceKind;
}

/** `near`: where the assembly says, or around it. `elsewhere`: on another place of the storage. `guess`: only its name fits. */
export type Way = 'near' | 'elsewhere' | 'guess';

export interface Part {
  entry: Entry;
  way: Way;
}

/** How far the search for parts on all drives is. */
export interface PartsSearch {
  from: string;
  place: string;
  folders: number;
  found: number;
  wanted: number;
  isDone: boolean;
  /** Some drives were not gone through to their end. */
  hasMore: boolean;
}

export interface KnownParts {
  files: number;
  drives: string[];
  isBusy: boolean;
}

export interface PropertyGroup {
  title: string;
  items: { name: string; value: { text: string } | { time: number } }[];
}

/** What a typed address stands for: `name` is the word that was typed for a program. */
export type FoundAddress = { kind: 'place'; entry: Entry } | { kind: 'program'; name: string };

/** Whether the system offers UniView for the files it shows. On macOS it does so by itself. */
export type Association = 'on' | 'off' | 'bySystem';

export interface Start {
  address: { base: string; key: string };
  files: Entry[];
  /** What another window handed over. */
  tab: string | null;
  isMain: boolean;
  /** Made for later: `whenLookedAt` of everywhere/look.ts tells when that is. */
  isHidden: boolean;
  separator: string;
  isMac: boolean;
  version: string;
}

export const api = {
  start: () => invoke<Start>('start'),
  showWindow: () => invoke<void>('show_window'),
  places: () => invoke<Place[]>('places'),
  /** Folders and files by their names. */
  listFolder: async (path: string, showsHidden = false): Promise<Listing> => {
    const started = performance.now();
    return unpack(await invoke<ArrayBuffer>('list_folder', { path, showsHidden }), started);
  },
  /** Tells by the event `changed` with `{ pane }` when something in the folder changes. `null` ends that. */
  watch: (pane: string, path: string | null) => invoke<void>('watch', { pane, path }),
  /** Files and folders below a folder. Each search has a number of its own; `stopSearch` ends it with what it has. */
  searchFolder: async (id: number, path: string, query: SearchQuery, showsHidden: boolean, most: number): Promise<Listing> => {
    const started = performance.now();
    return unpack(await invoke<ArrayBuffer>('search_folder', { id, path, query, showsHidden, most }), started);
  },
  /** All that a search found in the end. The event `search-more` with `{ id }` tells when that is more or something else than its answer. `started`: when it was asked for. */
  moreFound: async (id: number, started: number): Promise<Listing> => unpack(await invoke<ArrayBuffer>('more_found', { id }), started),
  stopSearch: (id: number) => invoke<void>('stop_search', { id }),
  /** Counts what is in folders, and tells by the event `folder-size` with a `FolderSize` how far it is. */
  measureFolders: (id: number, paths: string[]) => invoke<FolderSize[]>('measure_folders', { id, paths }),
  stopMeasuring: (id: number) => invoke<void>('stop_measuring', { id }),
  drives: () => invoke<Drive[]>('drives'),
  /** Whether all of these can be taken back after they were deleted, and whether one is on a network drive. */
  safety: (paths: string[]) => invoke<{ hasBin: boolean; isNetwork: boolean }>('safety', { paths }),
  /** Begins some work, and gives its number. The event `job` with a `Job` tells how far it is. */
  startJob: (request: JobRequest) => invoke<number>('start_job', { request }),
  controlJob: (id: number, what: 'pause' | 'resume' | 'cancel') => invoke<void>('control_job', { id, what }),
  /** Answers the question of a job, or all its questions from now on. */
  answerJob: (id: number, choice: 'replace' | 'skip' | 'both' | 'cancel', isForAll: boolean) => invoke<void>('answer_job', { id, choice, isForAll }),
  /** These give the path of what was made. */
  newFolder: (folder: string, name: string) => invoke<string>('new_folder', { folder, name }),
  newFile: (folder: string, name: string) => invoke<string>('new_file', { folder, name }),
  rename: (path: string, name: string) => invoke<string>('rename', { path, name }),
  /** All of them, or none if one cannot be renamed. */
  renameMany: (names: { path: string; name: string }[]) => invoke<string[]>('rename_many', { names }),
  /** These give what to select. The event `history` with a `History` tells what comes next. */
  undo: () => invoke<string[]>('undo'),
  redo: () => invoke<string[]>('redo'),
  history: () => invoke<History>('history'),
  /** Puts files on the clipboard, for this app and all others. */
  copyFiles: (paths: string[], isCut: boolean) => invoke<void>('copy_files', { paths, isCut }),
  copiedFiles: () => invoke<{ paths: string[]; isCut: boolean } | null>('copied_files'),
  /** What is on the clipboard: cheap, and nothing is read. */
  clipboardKind: () => invoke<'files' | 'picture' | 'text' | null>('clipboard_kind'),
  /** Makes a file from the picture or the text on the clipboard, and gives its path. */
  pasteAsFile: (folder: string) => invoke<string>('paste_as_file', { folder }),
  /** What is meant by a typed address. Starts nothing. */
  lookUp: (folder: string, text: string, withPrograms: boolean) => invoke<FoundAddress>('look_up', { folder, text, withPrograms }),
  /** Starts the typed program in a folder. Gives what the user should know, if there is something. */
  runIn: (folder: string, text: string) => invoke<string | null>('run_in', { folder, text }),
  openTerminal: (folder: string) => invoke<void>('open_terminal', { folder }),
  /** The window of the system with the properties of a file. */
  systemProperties: (path: string) => invoke<void>('system_properties', { path }),
  /** The menu that Windows has for these files, or for the empty space of a folder. Gives what this app does itself. */
  systemMenu: (paths: string[], x: number, y: number, isBackground: boolean) => invoke<'rename' | 'delete' | null>('system_menu', { paths, x, y, isBackground }),
  /** The window of the system to send files by mail, to a phone and so on. */
  shareSheet: (paths: string[]) => invoke<void>('share_sheet', { paths }),
  /** Lets the user choose a program for a file. */
  openWith: (path: string) => invoke<void>('open_with', { path }),
  /** Times this computer with files of its own in a temporary folder. The event `speed` with a `SpeedResult` gives each result. */
  testSpeed: () => invoke<SpeedResult[]>('test_speed'),
  fileEntry: (path: string) => invoke<Entry>('file_entry', { path }),
  findPart: (from: string, stored: string) => invoke<Part | null>('find_part', { from, stored }),
  searchParts: (from: string, wanted: string[]) => invoke<number>('search_parts', { from, wanted }),
  stopPartsSearch: () => invoke<void>('stop_parts_search'),
  knownParts: () => invoke<KnownParts>('known_parts'),
  forgetParts: () => invoke<void>('forget_parts'),
  properties: (path: string) => invoke<PropertyGroup[]>('properties', { path }),
  pickFiles: (extensions: string[]) => invoke<Entry[]>('pick_files', { extensions }),
  /** Another window, which begins with this tab. */
  newWindow: (tab: string | null) => invoke<void>('new_window', { tab }),
  pickFolder: () => invoke<string | null>('pick_folder'),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  openElsewhere: (path: string) => invoke<void>('open_elsewhere', { path }),
  /** Goes on with a drag as one of the system. Tells whether the files were dropped on something. */
  dragOut: (paths: string[], image: number[]) => invoke<boolean>('drag_out', { paths, image }),
  /** An assembly and its parts as one file. */
  pack: (path: string, parts: string[]) => invoke<Entry>('pack', { path, parts }),
  association: () => invoke<Association>('association'),
  setAssociation: (isOn: boolean) => invoke<Association>('set_association', { isOn }),
  defaultApps: () => invoke<void>('default_apps'),
  /** The number of a newer version of the app, if there is one. */
  newerVersion: () => invoke<string | null>('newer_version'),
  installUpdate: (tell: (progress: { done: number; all: number | null }) => void) => {
    const progress = new Channel<{ done: number; all: number | null }>();
    progress.onmessage = tell;
    return invoke<void>('install_update', { progress });
  },
};

let address: Start['address'] = { base: '', key: '' };
export const setAddress = (given: Start['address']) => (address = given);

/**
 * Where the page gets the bytes of a file. Another version of the file has another address. With `isOnlyHere` there are
 * none of a file that is only in the cloud: for what nobody asked for, such as its picture in a list.
 */
export function urlOf({ name, path, modified }: Entry, isOnlyHere = false): string {
  const query = new URLSearchParams({ path, changed: String(modified), signature: isOnlyHere ? `${address.key}-here` : address.key });
  return `${address.base}/${encodeURIComponent(name)}?${query}`;
}

/** Gives the viewer the parts of an assembly, which it knows by the paths that the assembly stores. */
export const partsOf = (assembly: Entry, tell?: (stored: string, part: Part | null) => void, isOnlyHere = false) => async (name: string, { path }: { path: string }) => {
  // `valve.iam*…` is inside of `valve.iam`: there is no file to look for.
  if (name.includes('*') || path.includes('*')) return null;
  const part = await api.findPart(assembly.path, path || name).catch(() => null);
  tell?.(path || name, part);
  return part && urlOf(part.entry, isOnlyHere);
};
