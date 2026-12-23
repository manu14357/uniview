/** A picture as browsers show it. */
export interface Picture {
  data: Uint8Array;
  type: 'image/png' | 'image/jpeg' | 'image/bmp';
  width: number;
  height: number;
}

const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const JPEG = [0xff, 0xd8, 0xff];
const BMP_HEADER = 14;
const LARGEST_SIDE = 16384;

export const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);

export function startsWith(data: Uint8Array, start: ArrayLike<number>, at = 0): boolean {
  for (let i = 0; i < start.length; i++) if (data[at + i] !== start[i]) return false;
  return true;
}

function picture(data: Uint8Array, type: Picture['type'], width: number, height: number): Picture | null {
  const fits = (side: number) => side >= 1 && side <= LARGEST_SIDE;
  return fits(width) && fits(height) ? { data, type, width, height } : null;
}

function png(data: Uint8Array): Picture | null {
  if (data.length < 33) return null;
  const view = viewOf(data);
  return picture(data, 'image/png', view.getUint32(16), view.getUint32(20));
}

function jpeg(data: Uint8Array): Picture | null {
  const view = viewOf(data);
  for (let at = 2; at + 9 <= data.length && data[at] === 0xff; ) {
    const marker = data[at + 1];
    const isSize = marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc;
    if (isSize) return picture(data, 'image/jpeg', view.getUint16(at + 7), view.getUint16(at + 5));
    if (marker === 0xda) return null;
    at += 2 + view.getUint16(at + 2);
  }
  return null;
}

/** A Windows bitmap as programs keep it in memory, without the header of a file. */
export function bitmap(data: Uint8Array): Picture | null {
  if (data.length < 40) return null;
  const view = viewOf(data);
  const header = view.getUint32(0, true);
  const [width, height] = [view.getInt32(4, true), Math.abs(view.getInt32(8, true))];
  const [planes, bits, packing] = [view.getUint16(12, true), view.getUint16(14, true), view.getUint32(16, true)];
  if (![40, 108, 124].includes(header) || planes !== 1 || ![1, 4, 8, 16, 24, 32].includes(bits) || packing > 3) return null;
  const masks = packing === 3 && header === 40 ? 12 : 0;
  const colors = view.getUint32(32, true) || (bits <= 8 ? 1 << bits : 0);
  if (colors > 256) return null;
  const file = new Uint8Array(BMP_HEADER + data.length);
  const start = viewOf(file);
  file.set([0x42, 0x4d]);
  start.setUint32(2, file.length, true);
  start.setUint32(10, BMP_HEADER + header + masks + 4 * colors, true);
  file.set(data, BMP_HEADER);
  return picture(file, 'image/bmp', width, height);
}

export function pictureOf(data: Uint8Array): Picture | null {
  if (startsWith(data, PNG)) return png(data);
  if (startsWith(data, JPEG)) return jpeg(data);
  return bitmap(data);
}

/** The first picture that starts in the first `most` bytes, after what a program writes in front of it. */
export function pictureIn(data: Uint8Array, most = 4096): Picture | null {
  const end = Math.min(most, data.length - 40);
  for (let at = 0; at < end; at++) {
    const byte = data[at];
    if (byte !== PNG[0] && byte !== JPEG[0] && byte !== 40) continue;
    const found = pictureOf(data.subarray(at));
    if (found) return found;
  }
  return null;
}

/** So much two parts of one colour may differ after packing as a JPEG, of 255. */
const SAME = 8;

function canvasOf(width: number, height: number) {
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(width, height);
  return Object.assign(document.createElement('canvas'), { width, height });
}

export interface SavedImage {
  image: ImageBitmap;
  /** The part of it that shows something: programs leave much empty around a model. */
  content: { x: number; y: number; width: number; height: number };
  /** The colour around the model as in CSS, if it is a single one that can be told. */
  background?: string;
}

/** Kept around the content, for the soft edge of its lines. */
const EDGE = 2;

/** What there is to see on a picture; `null` if it is all of one colour: programs often save a white one. */
export function contentOf(image: ImageBitmap): SavedImage | null {
  const { width, height } = image;
  const all = { image, content: { x: 0, y: 0, width, height } };
  const context = canvasOf(width, height).getContext('2d', { willReadFrequently: true }) as
    | CanvasRenderingContext2D
    | OffscreenCanvasRenderingContext2D
    | null;
  if (!context) return all;
  context.drawImage(image, 0, 0);
  const { data } = context.getImageData(0, 0, width, height);
  const [red, green, blue, alpha] = data;
  const isEmpty = (x: number, y: number) => {
    const at = (y * width + x) * 4;
    return (
      Math.abs(data[at] - red) <= SAME &&
      Math.abs(data[at + 1] - green) <= SAME &&
      Math.abs(data[at + 2] - blue) <= SAME &&
      Math.abs(data[at + 3] - alpha) <= SAME
    );
  };
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    let x = 0;
    while (x < width && isEmpty(x, y)) x++;
    if (x === width) continue;
    left = Math.min(left, x);
    top = Math.min(top, y);
    bottom = y;
    for (x = width - 1; x > right && isEmpty(x, y); x--);
    right = Math.max(right, x);
  }
  if (bottom < 0) return null;
  // Corners that differ are of a background with shades, which belongs to the picture.
  const [endX, endY] = [width - 1, height - 1];
  if (!isEmpty(endX, 0) || !isEmpty(0, endY) || !isEmpty(endX, endY)) return all;
  const [x, y] = [Math.max(left - EDGE, 0), Math.max(top - EDGE, 0)];
  return {
    image,
    content: { x, y, width: Math.min(right + 1 + EDGE, width) - x, height: Math.min(bottom + 1 + EDGE, height) - y },
    background: alpha === 255 ? `rgb(${red} ${green} ${blue})` : undefined,
  };
}
