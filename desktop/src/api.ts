import { invoke } from '@tauri-apps/api/core';

/** A file or folder, as src-tauri/src/folders.rs gives it. */
export interface Entry {
  name: string;
  path: string;
  isFolder: boolean;
  size: number;
  /** In milliseconds since 1970. */
  modified: number;
}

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
  findPart: (from: string, stored: string) => invoke<Entry | null>('find_part', { from, stored }),
  pickFiles: (extensions: string[]) => invoke<Entry[]>('pick_files', { extensions }),
  pickFolder: () => invoke<string | null>('pick_folder'),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  openElsewhere: (path: string) => invoke<void>('open_elsewhere', { path }),
  association: () => invoke<Association>('association'),
  setAssociation: (isOn: boolean) => invoke<Association>('set_association', { isOn }),
  defaultApps: () => invoke<void>('default_apps'),
};

let address: Start['address'] = { base: '', key: '' };
export const setAddress = (given: Start['address']) => (address = given);

/** Where the page gets the bytes of a file. Another version of the file has another address. */
export function urlOf({ name, path, modified }: Entry): string {
  const query = new URLSearchParams({ path, changed: String(modified), signature: address.key });
  return `${address.base}/${encodeURIComponent(name)}?${query}`;
}

/** The folder that a file is in. Only the root of a drive ends with a separator. */
export function folderOf({ path, name }: Entry): string {
  const folder = path.slice(0, -name.length);
  return /^([a-z]:)?[\\/]$/i.test(folder) ? folder : folder.replace(/[\\/]$/, '');
}

/** Gives the viewer the parts of an assembly, which it knows by the paths that the assembly stores. */
export const partsOf = (assembly: Entry) => async (name: string, { path }: { path: string }) => {
  // `valve.iam*…` is inside of `valve.iam`: there is no file to look for.
  if (name.includes('*') || path.includes('*')) return null;
  const part = await api.findPart(assembly.path, path || name).catch(() => null);
  return part && urlOf(part);
};
