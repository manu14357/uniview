import { TextMeasurer } from '../office/text/measure';
import { moving } from '../shared/engineServe';
import { Word } from './engine/word.js';
import type { OpenedWord, WordApi, WordPages } from './protocol';
import { warmUpFile } from './warmUp';

let engine: Word | null = null;

/** The engine, with the fonts of this computer. Only after the WebAssembly was loaded. */
const word = () => (engine ??= new Word(new TextMeasurer()));

/** The pages of documents that fit on a few are there with the first one. */
const FIRST_MS = 4;

function layOut(id: number, known: number, milliseconds: number): WordPages {
  const end = performance.now() + milliseconds;
  let complete = false;
  while (!complete && performance.now() < end) complete = !word().nextPage(id);
  // Pages that were there before may have changed now that all are known.
  const first = complete ? 0 : known;
  return { first, sizes: word().pages(id, first), complete };
}

export const wordMethods: WordApi = {
  open(id, data, password) {
    const opened = word().open(id, new Uint8Array(data), password) as Omit<OpenedWord, 'pages'>;
    return { ...opened, pages: layOut(id, 0, FIRST_MS) };
  },
  layout: layOut,
  draw(id, index) {
    // A file that was opened again has only its first pages.
    while (!word().pages(id, index).length && word().nextPage(id));
    const list = word().draw(id, index) as ReturnType<WordApi['draw']>;
    return moving(list, [list.words.buffer]);
  },
  picture(id, picture) {
    const file = word().picture(id, picture) as ReturnType<WordApi['picture']>;
    return file && moving(file, [file.bytes.buffer]);
  },
  close: (id) => word().close(id),
};

/** Open, lay out and draw a small document, so that the first real one is fast. */
export function warmUpWord() {
  const id = 0; // files that are shown count from 1
  wordMethods.open(id, warmUpFile().buffer as ArrayBuffer);
  const { sizes } = wordMethods.layout(id, 0, Infinity);
  for (let page = 0; page < sizes.length / 3; page++) wordMethods.draw(id, page);
  wordMethods.close(id);
}
