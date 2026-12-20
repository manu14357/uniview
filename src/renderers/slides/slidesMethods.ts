import { TextMeasurer } from '../office/text/measure';
import { moving } from '../shared/engineServe';
import { Slides } from './engine/slides.js';
import type { OpenedSlides, SlidesApi } from './protocol';
import { WARM_UP_DECK } from './warmUpDeck';

let engine: Slides | null = null;

/** The engine, with the fonts of this computer. Only after the WebAssembly was loaded. */
const slides = () => (engine ??= new Slides(new TextMeasurer()));

/** The engine's numbers of the open files, by the numbers that the page gave them. */
const numbers = new Map<number, number>();

function numberOf(id: number): number {
  const number = numbers.get(id);
  if (number === undefined) throw new Error('[closed] The presentation was closed.');
  return number;
}

function close(id: number) {
  const number = numbers.get(id);
  if (number !== undefined) slides().close(number);
  numbers.delete(id);
}

export const slidesMethods: SlidesApi = {
  open(id, data, password) {
    const { id: number, ...opened } = slides().open(new Uint8Array(data), password) as OpenedSlides & { id: number };
    close(id);
    numbers.set(id, number);
    return opened;
  },
  slide(id, index) {
    const list = slides().slide(numberOf(id), index) as ReturnType<SlidesApi['slide']>;
    return moving(list, [list.words.buffer]);
  },
  picture(id, picture) {
    const file = slides().picture(numberOf(id), picture) as ReturnType<SlidesApi['picture']>;
    return file && moving(file, [file.bytes.buffer]);
  },
  notes: (id, index) => slides().notes(numberOf(id), index),
  close,
};

/** Read and draw the built-in file once. */
export function warmUp(): void {
  const bytes = Uint8Array.from(atob(WARM_UP_DECK), (letter) => letter.charCodeAt(0));
  const { id } = slides().open(bytes, undefined) as { id: number };
  slides().slide(id, 0);
  slides().close(id);
}
