import { TextMeasurer } from '../office/text/measure';
import { moving } from '../shared/engineServe';
import { Slides } from './engine/slides.js';
import type { SlidesApi } from './protocol';

let engine: Slides | null = null;

/** The engine, with the fonts of this computer. Only after the WebAssembly was loaded. */
const slides = () => (engine ??= new Slides(new TextMeasurer()));

export const slidesMethods: SlidesApi = {
  open: (data, password) => slides().open(new Uint8Array(data), password) as ReturnType<SlidesApi['open']>,
  slide(id, index) {
    const list = slides().slide(id, index) as ReturnType<SlidesApi['slide']>;
    return moving(list, [list.words.buffer]);
  },
  picture(id, picture) {
    const file = slides().picture(id, picture) as ReturnType<SlidesApi['picture']>;
    return file && moving(file, [file.bytes.buffer]);
  },
  notes: (id, index) => slides().notes(id, index),
  close: (id) => slides().close(id),
};
