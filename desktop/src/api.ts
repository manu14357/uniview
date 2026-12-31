import { Channel, invoke } from '@tauri-apps/api/core';
import type { Entry } from './entry';

export type { Entry };

export interface Folder {
  path: string;
  parent: string | null;
  entries: Entry[];
  isCut: boolean;
}

export type PlaceKind = 'home' | 'desktop' | 'documents' | 'downloads' | 'pictures' | 'disk' | 'removable' | 'network';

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

/** Whether the system offers UniView for the files it shows. On macOS it does so by itself. */
export type Association = 'on' | 'off' | 'bySystem';

export interface Start {
  address: { base: string; key: string };
  files: Entry[];
  separator: string;
  isMac: boolean;
  version: string;
}

export const api = {
  start: () => invoke<Start>('start'),
  showWindow: () => invoke<void>('show_window'),
  places: () => invoke<Place[]>('places'),
  listFolder: (path: string) => invoke<Folder>('list_folder', { path }),
  /** Files below a folder whose names have all the words. A new search ends the one before. */
  search: (path: string, words: string) => invoke<Folder>('search', { path, words }),
  fileEntry: (path: string) => invoke<Entry>('file_entry', { path }),
  findPart: (from: string, stored: string) => invoke<Part | null>('find_part', { from, stored }),
  searchParts: (from: string, wanted: string[]) => invoke<number>('search_parts', { from, wanted }),
  stopPartsSearch: () => invoke<void>('stop_parts_search'),
  knownParts: () => invoke<KnownParts>('known_parts'),
  forgetParts: () => invoke<void>('forget_parts'),
  properties: (path: string) => invoke<PropertyGroup[]>('properties', { path }),
  pickFiles: (extensions: string[]) => invoke<Entry[]>('pick_files', { extensions }),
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

/** Where the page gets the bytes of a file. Another version of the file has another address. */
export function urlOf({ name, path, modified }: Entry): string {
  const query = new URLSearchParams({ path, changed: String(modified), signature: address.key });
  return `${address.base}/${encodeURIComponent(name)}?${query}`;
}

/** Gives the viewer the parts of an assembly, which it knows by the paths that the assembly stores. */
export const partsOf = (assembly: Entry, tell?: (stored: string, part: Part | null) => void) => async (name: string, { path }: { path: string }) => {
  // `valve.iam*…` is inside of `valve.iam`: there is no file to look for.
  if (name.includes('*') || path.includes('*')) return null;
  const part = await api.findPart(assembly.path, path || name).catch(() => null);
  tell?.(path || name, part);
  return part && urlOf(part.entry);
};
