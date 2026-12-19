import type { DisplayList, PictureFile } from '../office/painter';

/** A presentation that the engine has read. */
export interface OpenedSlides {
  /** Its number in the engine. */
  id: number;
  /** How many slides it has. */
  slides: number;
  /** Size of every slide in CSS pixels at 100 %. */
  width: number;
  height: number;
  title: string;
  author: string;
}

/** What the worker answers. */
export interface SlidesApi {
  [method: string]: (...args: never[]) => unknown;
  open(data: ArrayBuffer, password?: string): OpenedSlides;
  slide(id: number, index: number): DisplayList;
  picture(id: number, picture: number): PictureFile | null;
  /** What the speaker wrote about a slide. */
  notes(id: number, index: number): string;
  close(id: number): void;
}
