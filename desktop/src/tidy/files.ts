import { invoke } from '@tauri-apps/api/core';
import { api } from '../api';
import type { Entry } from '../entry';
import { unpack } from '../state/listing';
import { folderKey, planTidy, targetsOf, type AskedStep, type TidyInput, type TidyStep } from './plan';

/** More at once nobody can look through. */
export const MOST_FILES = 20_000;
/** So many folders are asked for their names before. The app itself never takes a name that is there, in any folder. */
const MOST_FOLDERS = 300;

export interface TidyFiles {
  /** Without hidden ones, which belong to the system or to a program. */
  entries: Entry[];
  /** The names in the folder itself, also of hidden files. */
  names: string[];
  isCut: boolean;
}

/** Starts it, and gives the number of the job. */
export const startTidy = (folder: string, steps: AskedStep[], verify: boolean) => invoke<number>('tidy', { folder, steps, verify });

/** What is in a folder now, and below it if that is wanted. */
export async function readFiles(folder: string, goesBelow: boolean): Promise<TidyFiles> {
  const [own, below] = await Promise.all([
    api.listFolder(folder, true),
    goesBelow ? invoke<ArrayBuffer>('files_below', { folder, most: MOST_FILES }).then((bytes) => unpack(bytes, performance.now())) : null,
  ]);
  const { entries, isCut } = below ?? own;
  return { entries: entries.filter(({ isHidden }) => !isHidden).slice(0, MOST_FILES), names: own.entries.map(({ name }) => name), isCut: isCut || entries.length > MOST_FILES };
}

/** The steps with the names that are really free, which takes a look into the folders that files go to. */
export async function previewOf(input: Omit<TidyInput, 'names'>, { names }: TidyFiles): Promise<TidyStep[]> {
  const known = new Map<string, readonly string[] | null>([[folderKey(input.folder), names]]);
  const targets = targetsOf(planTidy({ ...input, names: known })).filter((path) => !known.has(folderKey(path)));
  await Promise.all(
    targets.slice(0, MOST_FOLDERS).map(async (path) => {
      const found = await api.listFolder(path, true).then(
        ({ entries }) => entries.map(({ name }) => name),
        () => null,
      );
      known.set(folderKey(path), found);
    }),
  );
  return planTidy({ ...input, names: known });
}
