import { moving, serveEngine } from '../shared/engineServe';
import init from './engine/tiff.js';
import type { Area } from './protocol';
import { tiffReader } from './tiffReader';

/** A scan of 32 × 16 pixels, packed as scans usually are (Group 4). */
const FIRST_SCAN = [
  [73, 73, 42, 0, 8, 0, 0, 0, 8, 0],
  [0, 1, 3, 0, 1, 0, 0, 0, 32, 0, 0, 0],
  [1, 1, 3, 0, 1, 0, 0, 0, 16, 0, 0, 0],
  [2, 1, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0],
  [3, 1, 3, 0, 1, 0, 0, 0, 4, 0, 0, 0],
  [6, 1, 3, 0, 1, 0, 0, 0, 0, 0, 0, 0],
  [17, 1, 4, 0, 1, 0, 0, 0, 110, 0, 0, 0],
  [21, 1, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0],
  [23, 1, 4, 0, 1, 0, 0, 0, 5, 0, 0, 0],
  [0, 0, 0, 0],
  [0b00110111, 0b01111111, 0xff, 0xff, 0xff],
].flat();

serveEngine({
  load: (wasmUrl) => init({ module_or_path: wasmUrl }),
  methods: {
    ...tiffReader,
    open(file: number, data: ArrayBuffer | Blob, pixels: number) {
      const opened = tiffReader.open(file, data, pixels);
      return moving(opened, [opened.picture.rgba.buffer]);
    },
    draw(file: number, page: number, area: Area, shrink: number) {
      const picture = tiffReader.draw(file, page, area, shrink);
      return moving(picture, [picture.rgba.buffer]);
    },
  },
  warmUp(run) {
    const file = -1 - run; // the page's numbers start at 1
    tiffReader.open(file, new Uint8Array(FIRST_SCAN).buffer, run % 2 ? 100 : 1000);
    tiffReader.close(file);
  },
});
