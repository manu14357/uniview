import { TextMeasurer } from '../office/text/measure';
import { moving } from '../shared/engineServe';
import { Slides } from './engine/slides.js';
import type { OpenedSlides, SlidesApi } from './protocol';
import { WARM_UP_DECK } from './warmUpDeck';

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

/** Read and draw the built-in file once. */
export function warmUp(): void {
  const bytes = Uint8Array.from(atob(WARM_UP_DECK), (letter) => letter.charCodeAt(0));
  const { id } = slides().open(bytes, undefined) as OpenedSlides;
  slides().slide(id, 0);
  slides().close(id);
}
