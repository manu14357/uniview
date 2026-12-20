import type { DisplayList, PictureFile } from '../office/painter';

/** A document that the engine has read. */
export interface OpenedWord {
  /** Its number in the engine. */
  id: number;
  title: string;
  author: string;
  /** How many pages the program counted that saved the file, or 0. */
  savedPages: number;
  /** The first page, and more if they came quickly. */
  pages: WordPages;
}

/** Pages that are new or have changed. */
export interface WordPages {
  /** Index of the first one. */
  first: number;
  /** Width, height (CSS pixels at 100 %) and version of each page, one after the other. */
  sizes: Float32Array;
  /** All pages of the document are known. */
  complete: boolean;
}

/** What the worker answers. */
export interface WordApi {
  [method: string]: (...args: never[]) => unknown;
  open(data: ArrayBuffer, password?: string): OpenedWord;
  /** Lay out pages for about this many milliseconds. */
  layout(id: number, known: number, milliseconds: number): WordPages;
  draw(id: number, index: number): DisplayList;
  picture(id: number, picture: number): PictureFile | null;
  close(id: number): void;
}
