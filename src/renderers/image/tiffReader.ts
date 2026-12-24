import { close, describe, draw, open, openOnDemand } from './engine/tiff.js';
import { shrinkFor, type Area, type TiffApi, type TiffInfo, type TiffPicture } from './protocol';

/** The page's number of a file, and the engine's. */
const files = new Map<number, number>();

function drawArea(opened: number, page: number, area: Area, shrink: number): TiffPicture {
  const { x, y, width, height } = area;
  const [drawnWidth, drawnHeight, bytes, damaged] = draw(opened, page, x, y, width, height, shrink) as [
    number,
    number,
    Uint8Array<ArrayBuffer>,
    boolean,
  ];
  return { area, shrink, width: drawnWidth, height: drawnHeight, rgba: new Uint8ClampedArray(bytes.buffer), damaged };
}

/** Opens a file on the disk, of which the engine reads what it needs. A worker can wait for that. */
function openBlob(blob: Blob): number {
  const reader = new FileReaderSync();
  return openOnDemand(blob.size, (at: number, size: number) => new Uint8Array(reader.readAsArrayBuffer(blob.slice(at, at + size))));
}

/** The engine's functions as the page calls them, through the worker. */
export const tiffReader: TiffApi = {
  open(file, data, pixels) {
    const opened = data instanceof Blob ? openBlob(data) : open(new Uint8Array(data));
    try {
      const info = JSON.parse(describe(opened)) as TiffInfo;
      const { width, height } = info.pages[0];
      const picture = drawArea(opened, 0, { x: 0, y: 0, width, height }, shrinkFor(info.pages[0], pixels));
      tiffReader.close(file); // opened again
      files.set(file, opened);
      return { info, picture };
    } catch (error) {
      close(opened);
      throw error;
    }
  },
  draw(file, page, area, shrink) {
    const opened = files.get(file);
    if (opened === undefined) throw new Error('[closed] This image was closed.');
    return drawArea(opened, page, area, shrink);
  },
  close(file) {
    const opened = files.get(file);
    if (opened !== undefined) close(opened);
    files.delete(file);
  },
};
